//! The switch to the next track happens on the audio thread, so it must not touch the heap.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use cuebo_engine::{Command, Core, EndAction, LoadedTrack, Media};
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
