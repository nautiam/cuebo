//! The switch to the next track happens on the audio thread, so it must not touch the heap.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cuebo_engine::block_stream::{BlockSource, BlockStream, Streams, Window};
use cuebo_engine::outputs::Meter;
use cuebo_engine::{
    follow, ltc_out, Anchor, ChannelSource, Command, Core, EndAction, FollowConfig, FollowMode,
    LoadedTrack, LtcCommand, LtcFeed, LtcNext, LtcTrack, Media, Music, SlotMix, TimeMap,
    MAX_CHANNELS, MAX_WRAPS,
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
        media: Some(Music::Memory(Arc::new(Media {
            sample_rate: 48_000,
            left: vec![0.25; len].into_boxed_slice(),
            right: vec![0.25; len].into_boxed_slice(),
        }))),
        frames: len as i64,
        pre_roll,
        rate: FrameRate::F30,
        offset_frames: 0,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    })
}

#[test]
fn running_on_into_music_that_comes_and_taking_it_does_not_allocate() {
    let mut core = Core::new(48_000, 3);
    let meter = Arc::new(Meter::new(3));
    core.set_meter(meter.clone());
    let a = track("a", 10_000, 0);
    let silent_b = Arc::new(LoadedTrack {
        id: "b".into(),
        media: None,
        frames: 10_000,
        pre_roll: 0,
        rate: FrameRate::F30,
        offset_frames: 0,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    });
    let b = track("b", 10_000, 0);
    let mut out = vec![0.0; 512 * 3];
    core.apply(Command::Load {
        seq: 1,
        track: Some(a),
    });
    let before = heap_calls();
    let replaced = core.apply(Command::Next {
        track: Some(silent_b),
        end: EndAction::PlayNext,
        coming: true,
    });
    core.apply(Command::Play { seq: 2 });
    for _ in 0..24 {
        core.render(&mut out);
    }
    let released = core.take_released();
    let left = core.apply(Command::Attach { loads: 2, track: b });
    let switched = heap_calls() - before;
    // Read only to see the music come in after it: the read itself allocates.
    meter.take();
    let before = heap_calls();
    for _ in 0..8 {
        core.render(&mut out);
    }
    assert_eq!((switched, heap_calls() - before), (0, 0));
    assert_eq!(core.snapshot().advances, 1);
    assert!(meter.take()[0] > 0.0, "the music never came in");
    drop((replaced, released, left));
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
            coming: false,
        });
        core.apply(Command::Play { seq: 2 });
        let map = TimeMap::default();
        let mut switches = 0;
        for round in 0..40u64 {
            core.render(&mut out);
            // A ends inside a buffer: the switch has its own anchor.
            for wrap in core.wraps().filter(|wrap| wrap.next_track) {
                switches += 1;
                map.publish_in_loop(
                    Anchor {
                        position: wrap.position,
                        at_nanos: round * 1_000_000_000 + wrap.frames as u64 * 20_833,
                        playing: true,
                        generation: wrap.generation,
                        loads: 2,
                    },
                    None,
                );
            }
        }
        let released = core.take_released();
        assert_eq!(heap_calls() - before, 0, "{end:?}");
        assert_eq!(switches, usize::from(end == EndAction::PlayNext), "{end:?}");
        assert!(released.is_some(), "{end:?}");
        assert_eq!(core.snapshot().advances, 1, "{end:?}");
        assert!(meter.take()[0] > 0.0, "{end:?}");
        drop((replaced, released));
    }
}

/// The disk has only the first `upto` frames.
struct Partial {
    media: Media,
    upto: u64,
}

impl BlockSource for Partial {
    fn frames(&self) -> u64 {
        self.media.frames()
    }

    fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize> {
        if first >= self.upto {
            return Err(io::Error::other("not on the disk"));
        }
        self.media.read(first, out, scratch)
    }
}

#[test]
fn reading_a_stream_does_not_allocate_even_past_a_missing_block() {
    let source = Arc::new(Partial {
        media: Media {
            sample_rate: 48_000,
            left: vec![0.25; 48_000].into_boxed_slice(),
            right: vec![0.25; 48_000].into_boxed_slice(),
        },
        upto: 24_000,
    });
    let window = Window {
        block_frames: 4_096,
        ahead: 48_000,
        ahead_while_building: 48_000,
        behind: 0,
    };
    let streams = Arc::new(Streams::default());
    let stream = Arc::new(BlockStream::start(source, window, streams.clone()).unwrap());
    let started = Instant::now();
    // Blocks 0 to 5, up to frame 24_575, are all the disk gives.
    while !stream.read(24_575, &mut [0.0], &mut [0.0]) {
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut core = Core::new(48_000, 3);
    core.apply(Command::Load {
        seq: 1,
        track: Some(Arc::new(LoadedTrack {
            id: "long".into(),
            media: Some(Music::Stream(stream.clone())),
            frames: 48_000,
            pre_roll: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            aux: [None, None],
            mix: [cuebo_engine::SlotMix::default(); 3],
        })),
    });
    core.apply(Command::Play { seq: 2 });
    let mut out = vec![0.0; 512 * 3];
    let before = heap_calls();
    for _ in 0..80 {
        core.render(&mut out);
    }
    assert_eq!(heap_calls() - before, 0);
    assert!(out.iter().all(|&v| v == 0.0), "past the disk: silence");
    assert!(streams.underruns() > 0);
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
fn a_new_clock_on_the_ltc_device_frees_nothing_on_its_callback() {
    let old = Arc::new(TimeMap::default());
    let (mut control, mut renderer) = ltc_out(old.clone(), 44_100, 2);
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[1] = ChannelSource::Ltc;
    let feed = LtcFeed {
        engine_rate: 48_000,
        track: Some(LtcTrack {
            rate: FrameRate::F25,
            origin: 90_000,
            end: 48_000 * 60,
        }),
        loads: 1,
        next: None,
    };
    let new = Arc::new(TimeMap::default());
    let mut out = vec![0.0; 441 * 2];
    let mut sounded = 0;
    // Made before counting: the engine builds them on its own thread.
    let mut clock = Some(LtcCommand::Clock(new.clone()));
    let before = heap_calls();
    for n in 0..1_000i64 {
        match n {
            0 => assert!(control.send(LtcCommand::Routing(routes))),
            1 => assert!(control.send(LtcCommand::Feed(feed))),
            500 => {
                assert!(control.send(clock.take().unwrap()));
                assert!(control.send(LtcCommand::Feed(LtcFeed {
                    engine_rate: 44_100,
                    ..feed
                })));
            }
            _ => {}
        }
        let at = n as u64 * 10_000_000;
        let (map, position) = if n < 500 {
            (&old, n * 480)
        } else {
            (&new, 44_100 * 5 + (n - 500) * 441)
        };
        map.publish(Anchor {
            position,
            at_nanos: at + 12_000_000,
            playing: true,
            generation: 1,
            loads: 1,
        });
        renderer.render(&mut out, at + 27_000_000);
        if n > 600 {
            sounded += out.iter().filter(|&&v| v != 0.0).count();
        }
    }
    assert_eq!(heap_calls() - before, 0);
    assert!(sounded > 0, "silent on the new clock");
    assert_eq!(
        Arc::strong_count(&old),
        1,
        "the old map still held by the callback"
    );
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

fn memory(value: f32, len: usize) -> Music {
    Music::Memory(Arc::new(Media {
        sample_rate: 48_000,
        left: vec![value; len].into_boxed_slice(),
        right: vec![value; len].into_boxed_slice(),
    }))
}

fn with_slots(id: &str, len: usize, pre_roll: i64, aux: [Option<Music>; 2]) -> Arc<LoadedTrack> {
    let slot = |offset_samples| SlotMix {
        offset_samples,
        gain_db: -6.0,
        muted: false,
    };
    Arc::new(LoadedTrack {
        id: id.into(),
        media: Some(memory(0.25, len)),
        frames: len as i64,
        pre_roll,
        rate: FrameRate::F30,
        offset_frames: 0,
        aux,
        mix: [SlotMix::default(), slot(1_000), slot(-500)],
    })
}

#[test]
fn three_sources_and_their_mix_do_not_allocate() {
    let media = Media {
        sample_rate: 48_000,
        left: vec![0.5; 48_000].into_boxed_slice(),
        right: vec![0.5; 48_000].into_boxed_slice(),
    };
    let window = Window {
        block_frames: 4_096,
        ahead: 48_000,
        ahead_while_building: 48_000,
        behind: 0,
    };
    let source = Arc::new(Partial {
        media,
        upto: 48_000,
    });
    let stream = Arc::new(BlockStream::start(source, window, Arc::default()).unwrap());
    let started = Instant::now();
    while !stream.read(47_999, &mut [0.0], &mut [0.0]) {
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    }
    for end in [EndAction::PlayNext, EndAction::Advance] {
        let mut core = Core::new(48_000, 3);
        let a = with_slots(
            "a",
            10_000,
            0,
            [
                Some(Music::Stream(stream.clone())),
                Some(memory(0.1, 20_000)),
            ],
        );
        let b = with_slots("b", 10_000, 4_800, [Some(memory(0.2, 20_000)), None]);
        let bare = with_slots("c", 10_000, 0, [None, None]);
        let filled = with_slots(
            "c",
            10_000,
            0,
            [
                Some(Music::Stream(stream.clone())),
                Some(memory(0.4, 20_000)),
            ],
        );
        let again = with_slots(
            "a",
            10_000,
            0,
            [
                Some(Music::Stream(stream.clone())),
                Some(memory(0.3, 20_000)),
            ],
        );
        let moved = [
            SlotMix::default(),
            SlotMix {
                offset_samples: 3_000,
                gain_db: 0.0,
                muted: false,
            },
            SlotMix {
                offset_samples: -500,
                gain_db: -60.0,
                muted: true,
            },
        ];
        let mut out = vec![0.0; 512 * 3];
        core.apply(Command::Load {
            seq: 1,
            track: Some(a),
        });
        let before = heap_calls();
        core.apply(Command::Loop {
            loads: 1,
            span: Some((500, 3_000)),
        });
        core.apply(Command::Play { seq: 2 });
        for _ in 0..10 {
            core.render(&mut out);
        }
        core.apply(Command::SlotMix {
            loads: 1,
            mix: moved,
        });
        let attached = core.apply(Command::Attach {
            loads: 1,
            track: again,
        });
        // The fade after a pause reads the slots too.
        core.apply(Command::Pause { seq: 3 });
        for _ in 0..4 {
            core.render(&mut out);
        }
        core.apply(Command::Play { seq: 4 });
        core.apply(Command::Loop {
            loads: 1,
            span: None,
        });
        let replaced = core.apply(Command::Next {
            track: Some(b),
            end,
            coming: false,
        });
        for _ in 0..40 {
            core.render(&mut out);
        }
        let advances = core.snapshot().advances;
        // Slots attached to a track that had none wait for their first block.
        let unloaded = core.apply(Command::Load {
            seq: 5,
            track: Some(bare),
        });
        core.apply(Command::Play { seq: 6 });
        core.render(&mut out);
        let emptied = core.apply(Command::Attach {
            loads: 3,
            track: filled,
        });
        for _ in 0..10 {
            core.render(&mut out);
        }
        let released = core.take_released();
        assert_eq!(heap_calls() - before, 0, "{end:?}");
        assert_eq!(advances, 1, "{end:?}");
        drop((attached, replaced, unloaded, emptied, released));
    }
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
                    0,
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
fn taps_and_the_output_delay_do_not_allocate() {
    let mut core = Core::new(48_000, 2);
    let mut taps = Vec::new();
    let mut followers = Vec::new();
    for _ in 0..4 {
        let (tap, follower) = follow(FollowConfig {
            source_rate: 48_000,
            own_rate: 48_000,
            max_block: 512,
            ring_frames: 1 << 12,
            delay_nanos: 0,
            mode: FollowMode::Slip,
        });
        taps.push(Some(Box::new(tap)));
        followers.push(follower);
    }
    let mut back = Vec::with_capacity(8);
    let mut out = vec![0.0; 512 * 2];
    let mut heard = 0u64;
    core.apply(Command::Load {
        seq: 1,
        track: Some(track("a", 400_000, 0)),
    });
    let before = heap_calls();
    // As the renderer does: what a command hands back is taken before the next one.
    let mut apply = |core: &mut Core, command| {
        core.apply(command);
        back.extend(core.take_released_taps());
    };
    apply(
        &mut core,
        Command::Tap {
            slot: 0,
            tap: taps[0].take(),
        },
    );
    apply(
        &mut core,
        Command::Tap {
            slot: 1,
            tap: taps[1].take(),
        },
    );
    apply(&mut core, Command::OutputDelay { frames: 4_800 });
    apply(&mut core, Command::Play { seq: 2 });
    let mut render = |core: &mut Core, blocks: usize| {
        for _ in 0..blocks {
            core.render_heard(&mut out, heard);
            heard += 512 * 1_000_000_000 / 48_000;
        }
    };
    render(&mut core, 40);
    // Waits while the music sounds.
    apply(&mut core, Command::OutputDelay { frames: 960 });
    render(&mut core, 10);
    assert_eq!(core.snapshot().output_delay, 4_800);
    // Two taps in one callback, the first replacing the slot's own.
    apply(
        &mut core,
        Command::Tap {
            slot: 0,
            tap: taps[2].take(),
        },
    );
    apply(
        &mut core,
        Command::Tap {
            slot: 0,
            tap: taps[3].take(),
        },
    );
    render(&mut core, 10);
    apply(&mut core, Command::Pause { seq: 3 });
    render(&mut core, 30);
    let applied = core.snapshot().output_delay;
    let calls = heap_calls() - before;
    assert_eq!(calls, 0);
    assert_eq!(applied, 960);
    assert_eq!(back.len(), 2);
}

#[test]
fn the_ltc_device_with_a_follower_does_not_allocate() {
    let map = Arc::new(TimeMap::default());
    let (mut control, mut renderer) = ltc_out(map, 48_000, 2);
    let pair = || {
        follow(FollowConfig {
            source_rate: 48_000,
            own_rate: 44_100,
            max_block: 512,
            ring_frames: 1 << 16,
            delay_nanos: 0,
            mode: FollowMode::Async,
        })
    };
    let (mut tap, follower) = pair();
    let mut spares: Vec<_> = (0..4).map(|_| Some(Box::new(pair().1))).collect();
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    (routes[0], routes[1]) = (ChannelSource::Left, ChannelSource::Mono);
    assert!(control.send(LtcCommand::Routing(routes)));
    assert!(control.send(LtcCommand::Follower(Some(Box::new(follower)))));
    let block = vec![0.25f32; 480];
    let mut out = vec![0.0; 441 * 2];
    let mut before = 0;
    for n in 0..400u64 {
        let at = n * 10_000_000;
        tap.write(&block, &block, n as i64 * 480, at + 30_000_000, 0);
        if n == 200 {
            before = heap_calls();
        }
        match n {
            250 => assert!(control.send(LtcCommand::Music(false))),
            270 => assert!(control.send(LtcCommand::Music(true))),
            300..=302 => {
                assert!(control.send(LtcCommand::Follower(spares[n as usize - 300].take())))
            }
            _ => {}
        }
        renderer.render(&mut out, at + 12_000_000);
    }
    let calls = heap_calls() - before;
    assert_eq!(calls, 0);
    // Four out fill the queue they come back by: a fifth is not sent.
    assert!(!control.send(LtcCommand::Follower(spares[3].take())));
    let back: Vec<_> = std::iter::from_fn(|| control.take_returned()).collect();
    assert_eq!(back.len(), 3);
    assert!(control.send(LtcCommand::Follower(Some(Box::new(pair().1)))));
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
