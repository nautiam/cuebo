//! The switch to the next track happens on the audio thread, so it must not touch the heap.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use cuebo_engine::{
    ltc_out, Anchor, ChannelSource, Command, Core, EndAction, LoadedTrack, LtcCommand, LtcFeed,
    LtcNext, LtcTrack, Media, TimeMap, MAX_CHANNELS,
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
    core.apply(Command::Loop(Some((1_600, 4_800))));
    core.apply(Command::Play { seq: 2 });
    for _ in 0..40 {
        core.render(&mut out);
    }
    assert_eq!(heap_calls() - before, 0);
    assert!(core.snapshot().generation >= 2 + 5, "{:?}", core.snapshot());
}

#[test]
fn the_ltc_of_another_device_does_not_allocate() {
    let map = Arc::new(TimeMap::default());
    let (mut control, mut renderer) = ltc_out(map.clone(), 44_100, 2);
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
}
