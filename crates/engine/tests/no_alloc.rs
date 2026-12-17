//! The switch to the next track happens on the audio thread, so it must not touch the heap.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use cuebo_engine::outputs::Meter;
use cuebo_engine::{
    follow, ltc_out, Anchor, ChannelSource, Command, Core, EndAction, FollowConfig, FollowMode,
    LoadedTrack, LtcCommand, LtcFeed, LtcNext, LtcTrack, Media, TimeMap, MAX_CHANNELS, MAX_WRAPS,
};
use timecode::FrameRate;

struct Counting;

thread_local! {
    static HEAP_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    let _ = HEAP_CALLS.try_with(|calls| calls.set(calls.get() + 1));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn heap_calls() -> usize {
    HEAP_CALLS.with(Cell::get)
}

fn track(id: &str, len: usize, pre_roll: i64) -> Arc<LoadedTrack> {
    Arc::new(LoadedTrack {
        id: id.into(),
        media: Some(Arc::new(Media {
            sample_rate: 48_000,
            left: vec![0.25; len].into_boxed_slice(),
            right: vec![0.25; len].into_boxed_slice(),
        })),
        frames: len as i64,
        pre_roll,
        rate: FrameRate::F30,
        offset_frames: 0,
    })
}

#[test]
fn the_switch_does_not_allocate() {
    for end in [EndAction::PlayNext, EndAction::Advance] {
        let mut core = Core::new(48_000, 3);
        let meter = Arc::new(Meter::new(3));
        core.set_meter(meter.clone());
        let a = track("a", 10_000, 0);
        let b = track("b", 10_000, 4_800);
        let mut out = vec![0.0; 512 * 3];
        core.apply(Command::Load {
            seq: 1,
            track: Some(a),
        });
        let before = heap_calls();
        let replaced = core.apply(Command::Next {
            track: Some(b),
            end,
        });
        core.apply(Command::Play { seq: 2 });
        for _ in 0..40 {
            core.render(&mut out);
        }
        let released = core.take_released();
        assert_eq!(heap_calls() - before, 0, "{end:?}");
        assert!(released.is_some(), "{end:?}");
        assert_eq!(core.snapshot().advances, 1, "{end:?}");
        assert!(meter.take()[0] > 0.0, "{end:?}");
        drop((replaced, released));
    }
}

#[test]
fn the_loop_does_not_allocate() {
    let mut core = Core::new(48_000, 3);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track("a", 48_000, 0)),
    });
    let mut out = vec![0.0; 512 * 3];
    let before = heap_calls();
    core.apply(Command::Loop {
        loads: 1,
        span: Some((1_600, 4_800)),
    });
    core.apply(Command::Play { seq: 2 });
    for _ in 0..40 {
        core.render(&mut out);
    }
    assert_eq!(heap_calls() - before, 0);
    assert!(core.snapshot().generation >= 2 + 5, "{:?}", core.snapshot());
}

#[test]
fn many_jumps_in_a_buffer_and_their_anchors_do_not_allocate() {
    let mut core = Core::new(48_000, 3);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track("a", 480_000, 0)),
    });
    // A frame at 30 fps, and a buffer of forty: more jumps than a render keeps.
    let mut out = vec![0.0; 40 * 1_600 * 3];
    let map = TimeMap::default();
    let before = heap_calls();
    core.apply(Command::Loop {
        loads: 1,
        span: Some((0, 1_600)),
    });
    core.apply(Command::Play { seq: 2 });
    for round in 0..3u64 {
        core.render(&mut out);
        let end = core.snapshot().loop_span.map(|(_, b)| b);
        for wrap in core.wraps() {
            map.publish_in_loop(
                Anchor {
                    position: wrap.position,
                    at_nanos: round * 1_000_000_000 + wrap.frames as u64 * 20_833,
                    playing: true,
                    generation: wrap.generation,
                    loads: 1,
                },
                end,
            );
        }
        let _ = (map.read_at(round * 1_000_000_000), map.in_effect(0));
    }
    assert_eq!(heap_calls() - before, 0);
    assert_eq!(core.wraps().count(), MAX_WRAPS);
}

#[test]
fn the_ltc_of_another_device_does_not_allocate() {
    let map = Arc::new(TimeMap::default());
    let (mut control, mut renderer) = ltc_out(map.clone(), 44_100, 2);
    let meter = Arc::new(Meter::new(2));
    renderer.set_meter(meter.clone());
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[1] = ChannelSource::Ltc;
    let a = LtcTrack {
        rate: FrameRate::F25,
        origin: 90_000,
        end: 48_000 * 20,
    };
    let b = LtcTrack {
        rate: FrameRate::F30,
        origin: 216_000,
        end: 48_000 * 60,
    };
    let feed = LtcFeed {
        engine_rate: 48_000,
        track: Some(a),
        loads: 1,
        next: Some(LtcNext {
            track: b,
            from: 2,
            first: 0,
            plays: true,
        }),
    };
    let mut out = vec![0.0; 441 * 2];
    let mut sounded = 0;
    let before = heap_calls();
    for n in 0..3_000i64 {
        match n {
            0 => assert!(control.send(LtcCommand::Routing(routes))),
            1 => assert!(control.send(LtcCommand::Feed(feed))),
            500 => assert!(control.send(LtcCommand::DelayMs(20))),
            700 => assert!(control.send(LtcCommand::Gain(0.0))),
            800 => assert!(control.send(LtcCommand::Gain(0.5))),
            _ => {}
        }
        let at = n as u64 * 10_000_000;
        // A seek at 10 s, the switch to b at a's end, then b on its own.
        let (position, generation, loads) = match n {
            0..1_000 => (n * 480, 1, 1),
            1_000..1_500 => (48_000 * 15 + (n - 1_000) * 480, 2, 1),
            _ => ((n - 1_500) * 480, 2, 2),
        };
        map.publish(Anchor {
            position,
            at_nanos: at + 12_000_000,
            playing: true,
            generation,
            loads,
        });
        // Its own clock jumps 100 ms at 25 s, as after an xrun.
        let heard = at + 27_000_000 + if n >= 2_500 { 100_000_000 } else { 0 };
        renderer.render(&mut out, heard);
        sounded += out.iter().filter(|&&v| v != 0.0).count();
    }
    assert_eq!(heap_calls() - before, 0);
    assert!(sounded > 0);
    assert!(meter.take()[1] > 0.0);
}

#[test]
fn the_ltc_of_another_device_follows_jumps_without_allocating() {
    let map = Arc::new(TimeMap::default());
    let (mut control, mut renderer) = ltc_out(map.clone(), 44_100, 2);
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[1] = ChannelSource::Ltc;
    let feed = LtcFeed {
        engine_rate: 48_000,
        track: Some(LtcTrack {
            rate: FrameRate::F25,
            origin: 90_000,
            end: 48_000 * 20,
        }),
        loads: 1,
        next: None,
    };
    // 100 ms buffers on the LTC device: several jumps of a 40 ms loop in each.
    let mut out = vec![0.0; 4_410 * 2];
    let (a, b) = (48_000, 48_000 + 1_920);
    let mut generation = 1;
    let before = heap_calls();
    for n in 0..300u64 {
        match n {
            0 => assert!(control.send(LtcCommand::Routing(routes))),
            1 => assert!(control.send(LtcCommand::Feed(feed))),
            _ => {}
        }
        let at = n * 100_000_000;
        for k in 0..3 {
            generation += 1;
            map.publish_in_loop(
                Anchor {
                    position: a,
                    at_nanos: at + k * 40_000_000,
                    playing: true,
                    generation,
                    loads: 1,
                },
                Some(b),
            );
        }
        renderer.render(&mut out, at + 20_000_000);
    }
    assert_eq!(heap_calls() - before, 0);
}

/// Both halves of the follower in virtual time, with callbacks of changing length, one longer
/// than its largest block, a hole in the ring and a jump of the second device's clock.
fn follow_without_the_heap(own_rate: u32, mode: FollowMode) -> usize {
    let (mut tap, mut follower) = follow(FollowConfig {
        source_rate: 48_000,
        own_rate,
        max_block: 512,
        ring_frames: 1 << 15,
        delay_nanos: 0,
        mode,
    });
    let source = vec![0.25f32; 512];
    let (mut left, mut right) = (vec![0.0f32; 700], vec![0.0f32; 700]);
    // 515 leaves a part of 3, too short for a Slip crossfade.
    let sizes = [64, 100, 512, 700, 333, 2, 515];
    let (mut s, mut o, mut own_first) = (0u64, 0usize, 0u64);
    let mut before = 0;
    let mut jump = 0.0;
    loop {
        let source_at = s as f64 * 512.0 / 48_000.0 * 1e9;
        let own_at = own_first as f64 / f64::from(own_rate) * 1e9;
        if source_at.min(own_at) > 20e9 {
            break;
        }
        if source_at <= own_at {
            if s != 1_200 {
                tap.write(
                    &source,
                    &source,
                    (s * 512) as i64,
                    (source_at + 30e6) as u64,
                );
            }
            s += 1;
        } else {
            if o == 1_000 {
                // Settled: from here on nothing may touch the heap.
                before = heap_calls();
            }
            if o == 1_500 {
                // Later than slot 1's latency leaves it no samples to play: only 10 ms.
                jump = 10e6;
            }
            let len = sizes[o % sizes.len()];
            let heard = (own_at + 5e6 + jump) as u64;
            follower.render(&mut left[..len], &mut right[..len], own_first as i64, heard);
            own_first += len as u64;
            o += 1;
        }
    }
    assert!(o > 1_500, "{o}");
    assert!(follower.ratio().is_some());
    heap_calls() - before
}

#[test]
fn the_follower_does_not_allocate() {
    for (rate, mode) in [
        (48_000, FollowMode::Slip),
        (48_000, FollowMode::Async),
        (44_100, FollowMode::Async),
    ] {
        assert_eq!(follow_without_the_heap(rate, mode), 0, "{rate} {mode:?}");
    }
}
