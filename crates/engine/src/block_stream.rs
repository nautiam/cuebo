//! Music read from disk a block at a time around the playhead, for a track too long to hold
//! in memory. The audio side never waits for the loader: a block not there yet is silence.

use std::io;
use std::sync::atomic::{fence, AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::media::Media;
use crate::stream::StreamConfig;

const POLL: Duration = Duration::from_millis(5);
/// A block that would not read is tried again after this; the others load meanwhile.
const RETRY: Duration = Duration::from_secs(1);
/// Failures of a block further apart than this are not taken as in a row.
const FORGET: Duration = Duration::from_secs(5);
const CHANNELS: usize = 2;
/// Blocks kept from loop A on, and from each of the last two seek targets on.
const PIN_BLOCKS: usize = 4;
const UNSET: i64 = i64::MIN;
/// Loop A and two seek targets.
const PINS: usize = 3;

pub trait BlockSource: Send + Sync {
    fn frames(&self) -> u64;
    /// Fills `out` from frame `first` on, two samples a frame; fewer frames at the end.
    fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize>;
}

impl BlockSource for Media {
    fn frames(&self) -> u64 {
        self.left.len().min(self.right.len()) as u64
    }

    fn read(&self, first: u64, out: &mut [f32], _: &mut Vec<u8>) -> io::Result<usize> {
        let first = usize::try_from(first).unwrap_or(usize::MAX);
        let (left, right) = (
            self.left.get(first..).unwrap_or_default(),
            self.right.get(first..).unwrap_or_default(),
        );
        let mut frames = 0;
        for ((frame, l), r) in out
            .as_chunks_mut::<CHANNELS>()
            .0
            .iter_mut()
            .zip(left)
            .zip(right)
        {
            (frame[0], frame[1]) = (*l, *r);
            frames += 1;
        }
        Ok(frames)
    }
}

#[derive(Debug, Default)]
pub struct Streams {
    underruns: AtomicU64,
    building: AtomicU32,
}

impl Streams {
    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    /// While the guard lives, streams read further ahead: a cache being made shares the disk.
    pub fn building(self: &Arc<Self>) -> Building {
        self.building.fetch_add(1, Ordering::Relaxed);
        Building(self.clone())
    }
}

pub struct Building(Arc<Streams>);

impl Drop for Building {
    fn drop(&mut self) {
        self.0.building.fetch_sub(1, Ordering::Relaxed);
    }
}

/// In frames at the engine's rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub block_frames: usize,
    pub ahead: usize,
    pub ahead_while_building: usize,
    pub behind: usize,
}

impl Window {
    pub fn new(config: &StreamConfig, rate: u32) -> Window {
        let frames = |seconds: f64| (seconds.max(0.0) * f64::from(rate)).ceil() as usize;
        Window {
            block_frames: config.block_frames.max(1),
            ahead: frames(config.ahead_seconds),
            ahead_while_building: frames(config.ahead_seconds_while_caching),
            behind: frames(config.behind_seconds),
        }
    }

    /// Every block the widest window and the three pins can touch.
    fn slots(&self) -> usize {
        let window = (self.ahead.max(self.ahead_while_building) + self.behind) / self.block_frames;
        window + 2 + PINS * (PIN_BLOCKS + 1)
    }
}

/// First and last block of each run: on to B, from A, the two seek targets, behind.
type Plan = [Option<(usize, usize)>; PLAN];
const PLAN: usize = 5;
const BEHIND: usize = 4;

struct Slot {
    /// Odd while the loader writes the slot: a read that saw it change is thrown away.
    version: AtomicU32,
    block: AtomicU32,
    data: Box<[AtomicU32]>,
}

struct Inner {
    source: Arc<dyn BlockSource>,
    frames: i64,
    window: Window,
    /// For each block, the slot holding it plus one; 0 when none does.
    table: Box<[AtomicU32]>,
    slots: Box<[Slot]>,
    playhead: AtomicI64,
    loop_a: AtomicI64,
    loop_b: AtomicI64,
    target: AtomicI64,
    /// A seek sent just before the last one may not have been played yet.
    last_target: AtomicI64,
    /// Bumped on each pin or loop change; `seen` is the last the loader planned with.
    pins: AtomicU64,
    seen: AtomicU64,
    stop: AtomicBool,
    streams: Arc<Streams>,
    /// The most times a block failed in a row, and the last error; none once all read again.
    fault: Mutex<Option<(u32, String)>>,
}

/// Dropped off the audio thread. Its loader is told to stop, not waited for: a read on a
/// disk that hangs must not hold the control thread.
pub struct BlockStream {
    inner: Arc<Inner>,
    loader: Thread,
}

impl BlockStream {
    pub fn start(
        source: Arc<dyn BlockSource>,
        window: Window,
        streams: Arc<Streams>,
    ) -> io::Result<BlockStream> {
        let frames = i64::try_from(source.frames()).unwrap_or(i64::MAX);
        let blocks = (frames as u64).div_ceil(window.block_frames as u64);
        if blocks > u64::from(u32::MAX) {
            return Err(io::Error::other("the track has too many blocks to stream"));
        }
        let blocks = blocks as usize;
        let slots = (0..window.slots().min(blocks.max(1)))
            .map(|_| Slot {
                version: AtomicU32::new(0),
                block: AtomicU32::new(u32::MAX),
                data: (0..window.block_frames * CHANNELS)
                    .map(|_| AtomicU32::new(0))
                    .collect(),
            })
            .collect();
        let inner = Arc::new(Inner {
            source,
            frames,
            window,
            table: (0..blocks).map(|_| AtomicU32::new(0)).collect(),
            slots,
            playhead: AtomicI64::new(0),
            loop_a: AtomicI64::new(UNSET),
            loop_b: AtomicI64::new(UNSET),
            target: AtomicI64::new(UNSET),
            last_target: AtomicI64::new(UNSET),
            pins: AtomicU64::new(0),
            seen: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            streams,
            fault: Mutex::new(None),
        });
        let worker = inner.clone();
        let loader = thread::Builder::new()
            .name("cuebo-stream".into())
            .spawn(move || worker.run())?;
        Ok(BlockStream {
            inner,
            loader: loader.thread().clone(),
        })
    }

    pub fn fork(&self) -> io::Result<BlockStream> {
        let inner = &self.inner;
        BlockStream::start(inner.source.clone(), inner.window, inner.streams.clone())
    }

    pub fn frames(&self) -> i64 {
        self.inner.frames
    }

    pub fn source(&self) -> &Arc<dyn BlockSource> {
        &self.inner.source
    }

    pub fn set_playhead(&self, position: i64) {
        self.inner.playhead.store(position, Ordering::Relaxed);
    }

    /// While the playhead is before B, the blocks from A on are read right after those to B.
    pub fn set_loop(&self, span: Option<(i64, i64)>) {
        let (a, b) = span.unwrap_or((UNSET, UNSET));
        self.inner.loop_a.store(a, Ordering::Relaxed);
        self.inner.loop_b.store(b, Ordering::Relaxed);
        self.wake();
    }

    fn wake(&self) {
        self.inner.pins.fetch_add(1, Ordering::Release);
        self.loader.unpark();
    }

    /// Keeps the blocks from `target` on, for a seek about to be sent.
    pub fn pin(&self, target: Option<i64>) {
        let target = target.unwrap_or(UNSET);
        let inner = &self.inner;
        // Never a moment with neither the new target nor the old one kept.
        inner
            .last_target
            .store(inner.target.load(Ordering::Relaxed), Ordering::Relaxed);
        inner.target.store(target, Ordering::Release);
        self.wake();
    }

    /// The block of `position` and the one after are loaded, or there is nothing to play.
    /// After a pin or a loop change, only once the loader has planned with it: a read
    /// already under way could still replace a block that was loaded.
    pub fn holds(&self, position: i64) -> bool {
        let inner = &*self.inner;
        if inner.seen.load(Ordering::Acquire) < inner.pins.load(Ordering::Acquire) {
            return false;
        }
        if position >= inner.frames {
            return true;
        }
        let block = (position.max(0) as usize) / inner.window.block_frames;
        (block..=block + 1)
            .filter_map(|block| inner.table.get(block))
            .all(|entry| entry.load(Ordering::Acquire) != 0)
    }

    pub fn run(&self, position: i64, len: usize) -> usize {
        let block = self.inner.window.block_frames as i64;
        let run = if position < 0 {
            -position
        } else if position >= self.inner.frames {
            len as i64
        } else {
            (block - position % block).min(self.inner.frames - position)
        };
        run.clamp(1, len.max(1) as i64) as usize
    }

    /// At most `run` frames. False, and silence, when the block is not loaded yet.
    pub fn read(&self, position: i64, left: &mut [f32], right: &mut [f32]) -> bool {
        let inner = &*self.inner;
        if position < 0 || position >= inner.frames {
            left.fill(0.0);
            right.fill(0.0);
            return true;
        }
        let block_frames = inner.window.block_frames;
        let (block, within) = (
            position as usize / block_frames,
            position as usize % block_frames,
        );
        let fresh = inner.copy(block, within, left, right);
        if !fresh {
            left.fill(0.0);
            right.fill(0.0);
        }
        fresh
    }

    pub fn note_underrun(&self) {
        self.inner.streams.underruns.fetch_add(1, Ordering::Relaxed);
    }

    pub fn fault(&self) -> Option<(u32, String)> {
        self.inner
            .fault
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn ready(&self, position: i64) -> bool {
        let inner = &*self.inner;
        inner.plan(position).iter().flatten().all(|&(first, last)| {
            (first..=last).all(|block| inner.table[block].load(Ordering::Acquire) != 0)
        })
    }
}

impl Drop for BlockStream {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Release);
        self.loader.unpark();
    }
}

impl Inner {
    fn copy(&self, block: usize, within: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        let Some(entry) = self.table.get(block) else {
            return false;
        };
        let held = entry.load(Ordering::Acquire);
        let Some(slot) = (held as usize)
            .checked_sub(1)
            .and_then(|i| self.slots.get(i))
        else {
            return false;
        };
        let before = slot.version.load(Ordering::Acquire);
        if before % 2 == 1 || slot.block.load(Ordering::Relaxed) != block as u32 {
            return false;
        }
        let frames = left.len().min(right.len());
        let Some(data) = slot
            .data
            .get(within * CHANNELS..(within + frames) * CHANNELS)
        else {
            return false;
        };
        for ((l, r), frame) in left
            .iter_mut()
            .zip(right.iter_mut())
            .zip(data.as_chunks::<2>().0)
        {
            *l = f32::from_bits(frame[0].load(Ordering::Relaxed));
            *r = f32::from_bits(frame[1].load(Ordering::Relaxed));
        }
        fence(Ordering::Acquire);
        slot.version.load(Ordering::Relaxed) == before
    }

    /// In the order the music will reach them.
    fn plan(&self, head: i64) -> Plan {
        let mut plan = [None; PLAN];
        if self.frames <= 0 {
            return plan;
        }
        let window = &self.window;
        let block = window.block_frames as i64;
        let last = self.frames - 1;
        let ahead = if self.streams.building.load(Ordering::Relaxed) > 0 {
            window.ahead_while_building
        } else {
            window.ahead
        };
        let at = head.clamp(0, last);
        let (a, b) = (
            self.loop_a.load(Ordering::Relaxed),
            self.loop_b.load(Ordering::Relaxed),
        );
        let looping = a != UNSET && b != UNSET && a < b && head < b;
        let mut to = head.saturating_add(ahead as i64).clamp(0, last);
        if looping {
            to = to.min(b - 1).max(at);
        }
        let blocks = |from: i64, to: i64| Some(((from / block) as usize, (to / block) as usize));
        let pinned = |from: i64, end: i64| {
            let from = from.clamp(0, last);
            blocks(
                from,
                from.saturating_add(PIN_BLOCKS as i64 * block).min(end),
            )
        };
        plan[0] = blocks(at, to);
        if looping {
            plan[1] = pinned(a, (b - 1).min(last));
        }
        // The target first: what it was set over is in `last_target` by then.
        for (run, target) in [(2, &self.target), (3, &self.last_target)] {
            let target = target.load(Ordering::Acquire);
            if target != UNSET {
                plan[run] = pinned(target, last);
            }
        }
        let behind = head.saturating_sub(window.behind as i64).clamp(0, last);
        plan[BEHIND] = blocks(behind, at);
        plan
    }

    /// The first block of the plan not loaded yet: the next two blocks to play and the first
    /// two of the seek target, then the rest in order; behind the playhead, the nearest first.
    fn wanted(plan: &Plan, table: &[AtomicU32], failed: &[(usize, Instant)]) -> Option<usize> {
        let missing = |block: &usize| {
            table[*block].load(Ordering::Relaxed) == 0
                && !failed.iter().any(|&(failed, _)| failed == *block)
        };
        let first_two = |run: Option<(usize, usize)>| {
            run.into_iter()
                .flat_map(|(first, last)| first..=last.min(first + 1))
        };
        let ahead = plan[..BEHIND].iter().flatten();
        first_two(plan[0])
            .chain(first_two(plan[2]))
            .chain(ahead.flat_map(|&(first, last)| first..=last))
            .chain(
                plan[BEHIND]
                    .into_iter()
                    .flat_map(|(first, last)| (first..=last).rev()),
            )
            .find(missing)
    }

    /// A free slot, or the one holding the block farthest from `at` outside the plan.
    fn victim(held: &[Option<usize>], plan: &Plan, at: usize) -> Option<usize> {
        if let Some(free) = held.iter().position(Option::is_none) {
            return Some(free);
        }
        let planned = |block: usize| {
            plan.iter()
                .flatten()
                .any(|&(first, last)| (first..=last).contains(&block))
        };
        held.iter()
            .enumerate()
            .filter_map(|(slot, block)| {
                block
                    .filter(|&block| !planned(block))
                    .map(|b| (b.abs_diff(at), slot))
            })
            .max()
            .map(|(_, slot)| slot)
    }

    fn run(&self) {
        let block_frames = self.window.block_frames;
        let mut held: Vec<Option<usize>> = vec![None; self.slots.len()];
        let mut samples = vec![0.0f32; block_frames * CHANNELS];
        let mut scratch = Vec::new();
        let mut failed: Vec<(usize, Instant)> = Vec::new();
        // Each block's failures in a row, and when the last one was.
        let mut tries: Vec<(usize, u32, Instant)> = Vec::new();
        while !self.stop.load(Ordering::Acquire) {
            let now = Instant::now();
            failed.retain(|&(_, until)| until > now);
            tries.retain(|&(_, _, at)| now < at + FORGET);
            self.clear_fault(&tries);
            let pins = self.pins.load(Ordering::Acquire);
            let (plan, at) = self.plan_now();
            self.seen.store(pins, Ordering::Release);
            let job = Inner::wanted(&plan, &self.table, &failed)
                .filter(|_| Inner::victim(&held, &plan, at).is_some());
            let Some(block) = job else {
                thread::park_timeout(POLL);
                continue;
            };
            let first = (block * block_frames) as u64;
            let read = match self.source.read(first, &mut samples, &mut scratch) {
                Ok(read) => read,
                Err(error) => {
                    failed.push((block, now + RETRY));
                    self.note_fault(&mut tries, block, now, &error);
                    continue;
                }
            };
            tries.retain(|&(failed, _, _)| failed != block);
            self.clear_fault(&tries);
            samples[read * CHANNELS..].fill(0.0);
            // Chosen only now: a pin sent while the read was under way must keep its blocks.
            let (plan, at) = self.plan_now();
            let Some(slot) = Inner::victim(&held, &plan, at) else {
                continue;
            };
            if let Some(old) = held[slot].take() {
                self.table[old].store(0, Ordering::Relaxed);
            }
            self.write(slot, block, &samples);
            held[slot] = Some(block);
        }
    }

    fn plan_now(&self) -> (Plan, usize) {
        let head = self.playhead.load(Ordering::Relaxed);
        let at = (head.clamp(0, (self.frames - 1).max(0)) as usize) / self.window.block_frames;
        (self.plan(head), at)
    }

    fn note_fault(
        &self,
        tries: &mut Vec<(usize, u32, Instant)>,
        block: usize,
        now: Instant,
        error: &io::Error,
    ) {
        let count = match tries.iter_mut().find(|(failed, _, _)| *failed == block) {
            Some(entry) => {
                (entry.1, entry.2) = (entry.1 + 1, now);
                entry.1
            }
            None => {
                tries.push((block, 1, now));
                1
            }
        };
        let mut fault = self.fault.lock().unwrap_or_else(PoisonError::into_inner);
        let most = fault.as_ref().map_or(0, |(most, _)| *most).max(count);
        *fault = Some((most, error.to_string()));
    }

    fn clear_fault(&self, tries: &[(usize, u32, Instant)]) {
        if tries.is_empty() {
            *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    fn write(&self, index: usize, block: usize, samples: &[f32]) {
        let slot = &self.slots[index];
        let version = slot.version.load(Ordering::Relaxed);
        slot.version
            .store(version.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        slot.block.store(block as u32, Ordering::Relaxed);
        for (cell, sample) in slot.data.iter().zip(samples) {
            cell.store(sample.to_bits(), Ordering::Relaxed);
        }
        slot.version
            .store(version.wrapping_add(2), Ordering::Release);
        self.table[block].store(index as u32 + 1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;
    use std::time::Instant;

    /// Frame `f` holds `f` on the left and `-f` on the right.
    struct Counting {
        frames: u64,
        open: AtomicBool,
        reads: Mutex<Vec<u64>>,
        /// Reads that started while the source was closed.
        blocked: AtomicUsize,
    }

    impl Counting {
        fn new(frames: u64) -> Arc<Counting> {
            Arc::new(Counting {
                frames,
                open: AtomicBool::new(true),
                reads: Mutex::default(),
                blocked: AtomicUsize::new(0),
            })
        }
    }

    impl BlockSource for Counting {
        fn frames(&self) -> u64 {
            self.frames
        }

        fn read(&self, first: u64, out: &mut [f32], _: &mut Vec<u8>) -> io::Result<usize> {
            if !self.open.load(Ordering::Acquire) {
                self.blocked.fetch_add(1, Ordering::AcqRel);
            }
            while !self.open.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1));
            }
            self.reads.lock().unwrap().push(first);
            let frames = ((out.len() / CHANNELS) as u64).min(self.frames.saturating_sub(first));
            for (i, frame) in out
                .as_chunks_mut::<CHANNELS>()
                .0
                .iter_mut()
                .take(frames as usize)
                .enumerate()
            {
                let value = (first + i as u64) as f32;
                frame[0] = value;
                frame[1] = -value;
            }
            Ok(frames as usize)
        }
    }

    const WINDOW: Window = Window {
        block_frames: 100,
        ahead: 250,
        ahead_while_building: 450,
        behind: 120,
    };

    fn stream(source: &Arc<Counting>) -> BlockStream {
        BlockStream::start(source.clone(), WINDOW, Arc::default()).unwrap()
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "waited too long: {what}"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    // Reads `len` frames from `from` the way the core does, a run at a time.
    fn read(stream: &BlockStream, from: i64, len: usize) -> (Vec<f32>, Vec<f32>, bool) {
        let (mut left, mut right) = (vec![9.0; len], vec![9.0; len]);
        let mut all = true;
        let mut done = 0;
        while done < len {
            let at = from + done as i64;
            let run = stream.run(at, len - done);
            all &= stream.read(
                at,
                &mut left[done..done + run],
                &mut right[done..done + run],
            );
            done += run;
        }
        (left, right, all)
    }

    fn expected(from: i64, len: usize, frames: i64) -> Vec<f32> {
        (from..from + len as i64)
            .map(|f| {
                if (0..frames).contains(&f) {
                    f as f32
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn a_stream_reads_the_frames_its_source_holds() {
        let source = Counting::new(1_000);
        let stream = stream(&source);
        wait("the head", || stream.ready(0));
        // Blocks 0 to 2: the window reaches frame 250.
        let (left, right, all) = read(&stream, 0, 300);
        assert!(all);
        assert_eq!(left, expected(0, 300, 1_000));
        assert_eq!(
            right,
            expected(0, 300, 1_000)
                .iter()
                .map(|v| -v)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_window_follows_the_playhead_to_the_end() {
        let source = Counting::new(2_345);
        let stream = stream(&source);
        assert_eq!(stream.inner.slots.len(), WINDOW.slots());
        for head in (0..2_345).step_by(37) {
            stream.set_playhead(head);
            wait("the window", || stream.ready(head));
            let (left, _, all) = read(&stream, head, 200);
            assert!(all, "at {head}");
            assert_eq!(left, expected(head, 200, 2_345), "at {head}");
        }
        assert_eq!(WINDOW.slots(), 7 + 3 * (PIN_BLOCKS + 1));
    }

    #[test]
    fn blocks_ahead_load_first_nearest_first_then_those_behind() {
        let source = Counting::new(2_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        stream.set_playhead(1_050);
        thread::sleep(Duration::from_millis(20));
        source.reads.lock().unwrap().clear();
        source.open.store(true, Ordering::Release);
        wait("the window", || stream.ready(1_050));
        let reads = source.reads.lock().unwrap().clone();
        // The first read may be for the head of the track, asked for before the playhead moved.
        let reads: Vec<u64> = reads.into_iter().filter(|&f| f != 0).collect();
        assert_eq!(reads, vec![1_000, 1_100, 1_200, 1_300, 900]);
    }

    // The frames read once `source` opens, with the playhead at `head`.
    fn read_order(source: &Arc<Counting>, stream: &BlockStream, head: i64) -> Vec<u64> {
        stream.set_playhead(head);
        thread::sleep(Duration::from_millis(20));
        source.reads.lock().unwrap().clear();
        source.open.store(true, Ordering::Release);
        wait("the window", || stream.ready(head));
        let reads = source.reads.lock().unwrap().clone();
        reads.into_iter().filter(|&f| f != 0).collect()
    }

    #[test]
    fn a_loop_reads_ahead_to_b_then_from_a() {
        let source = Counting::new(2_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        stream.set_loop(Some((300, 900)));
        // Ahead stops before B; then four blocks from A; then behind.
        let reads = read_order(&source, &stream, 700);
        assert_eq!(reads, vec![700, 800, 300, 400, 500, 600]);
    }

    #[test]
    fn a_loop_behind_the_playhead_does_not_shape_the_window() {
        let source = Counting::new(2_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        stream.set_loop(Some((300, 900)));
        let reads = read_order(&source, &stream, 1_050);
        assert_eq!(reads, vec![1_000, 1_100, 1_200, 1_300, 900]);
    }

    #[test]
    fn a_pinned_target_loads_and_stays_while_the_playhead_moves() {
        let source = Counting::new(20_000);
        let stream = stream(&source);
        stream.pin(Some(15_050));
        wait("the target", || stream.holds(15_050));
        for head in (0..3_000).step_by(50) {
            stream.set_playhead(head);
            wait("the window", || stream.ready(head));
            assert!(stream.holds(15_050), "at {head}");
        }
        assert_eq!(read(&stream, 15_050, 400).0, expected(15_050, 400, 20_000));
        stream.pin(None);
        stream.set_playhead(10_000);
        wait("the window", || stream.ready(10_000));
    }

    #[test]
    fn a_seek_targets_first_blocks_come_right_after_the_playheads() {
        let source = Counting::new(5_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        stream.pin(Some(1_550));
        stream.set_playhead(700);
        thread::sleep(Duration::from_millis(20));
        source.reads.lock().unwrap().clear();
        source.open.store(true, Ordering::Release);
        wait("the window and the target", || {
            stream.ready(700) && stream.holds(1_850)
        });
        let reads: Vec<u64> = source
            .reads
            .lock()
            .unwrap()
            .iter()
            .copied()
            .filter(|&f| f != 0)
            .collect();
        assert_eq!(
            reads,
            vec![700, 800, 1_500, 1_600, 900, 1_700, 1_800, 1_900, 600, 500]
        );
    }

    #[test]
    fn a_block_pinned_during_a_read_is_not_the_one_it_replaces() {
        let source = Counting::new(20_000);
        let stream = stream(&source);
        for head in (0..2_500).step_by(100) {
            stream.set_playhead(head);
            wait("the window", || stream.ready(head));
        }
        stream.pin(Some(15_450));
        wait("the first target", || stream.holds(15_750));
        stream.pin(None);
        stream.pin(None);
        // The loader takes the next read with the farthest block, 158, as the one to replace.
        source.open.store(false, Ordering::Release);
        stream.set_playhead(3_000);
        wait("a read under way", || {
            source.blocked.load(Ordering::Acquire) > 0
        });
        stream.pin(Some(15_750));
        source.open.store(true, Ordering::Release);
        wait("the new window and target", || {
            stream.ready(3_000) && stream.holds(16_050)
        });
        let reads = source.reads.lock().unwrap();
        assert_eq!(
            reads.iter().filter(|&&f| f == 15_800).count(),
            1,
            "{reads:?}"
        );
    }

    #[test]
    fn a_pin_holds_only_once_the_loader_has_planned_with_it() {
        let source = Counting::new(5_000);
        let stream = stream(&source);
        wait("the window", || stream.ready(0));
        source.open.store(false, Ordering::Release);
        stream.set_playhead(1_000);
        wait("a read under way", || {
            source.blocked.load(Ordering::Acquire) > 0
        });
        stream.pin(Some(0));
        thread::sleep(Duration::from_millis(20));
        assert!(!stream.holds(0));
        source.open.store(true, Ordering::Release);
        wait("the pin", || stream.holds(0));
    }

    #[test]
    fn the_target_before_the_last_stays_for_a_seek_sent_but_not_played_yet() {
        let source = Counting::new(20_000);
        let stream = stream(&source);
        stream.pin(Some(15_050));
        wait("the first target", || stream.holds(15_050));
        stream.pin(Some(9_050));
        wait("the second target", || stream.holds(9_050));
        for head in (0..5_000).step_by(100) {
            stream.set_playhead(head);
            wait("the window", || stream.ready(head));
            assert!(stream.holds(15_050), "at {head}");
        }
    }

    #[test]
    fn loop_a_stays_loaded_lap_after_lap() {
        let source = Counting::new(20_000);
        let stream = stream(&source);
        stream.set_loop(Some((5_000, 7_000)));
        for _ in 0..3 {
            for head in (5_000..7_000).step_by(50) {
                stream.set_playhead(head);
                wait("the window", || stream.ready(head));
                assert!(stream.holds(5_000), "at {head}");
            }
        }
    }

    #[test]
    fn holds_means_the_block_of_a_position_and_the_one_after() {
        let source = Counting::new(1_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        assert!(!stream.holds(0));
        // Outside the track there is nothing to wait for.
        assert!(stream.holds(1_000) && stream.holds(5_000));
        source.open.store(true, Ordering::Release);
        wait("the head", || stream.ready(0));
        assert!(stream.holds(-500) && stream.holds(150));
        assert!(
            !stream.holds(290),
            "blocks 2 and 3: only 2 is in the window"
        );
    }

    #[test]
    fn a_block_not_loaded_yet_is_silence_and_a_miss() {
        let source = Counting::new(1_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        let started = Instant::now();
        let (left, right, all) = read(&stream, 0, 50);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "the read waited"
        );
        assert!(!all);
        assert_eq!((left, right), (vec![0.0; 50], vec![0.0; 50]));
        source.open.store(true, Ordering::Release);
        wait("the head", || stream.ready(0));
        assert!(read(&stream, 0, 50).2);
    }

    /// Block 1 never reads.
    struct Broken(Arc<Counting>);

    impl BlockSource for Broken {
        fn frames(&self) -> u64 {
            self.0.frames
        }

        fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize> {
            if (100..200).contains(&first) {
                return Err(io::Error::other("a bad sector"));
            }
            self.0.read(first, out, scratch)
        }
    }

    #[test]
    fn a_block_that_will_not_read_does_not_hold_up_the_others() {
        let source = Arc::new(Broken(Counting::new(1_000)));
        let stream = BlockStream::start(source, WINDOW, Arc::default()).unwrap();
        let loaded = |block: usize| stream.inner.table[block].load(Ordering::Acquire) != 0;
        wait("the blocks after the broken one", || loaded(0) && loaded(2));
        assert!(!loaded(1));
        assert_eq!(read(&stream, 200, 100).0, expected(200, 100, 1_000));
    }

    #[test]
    fn reads_taken_as_fresh_are_always_right_while_slots_are_rewritten() {
        let frames = 200_000;
        let window = Window {
            block_frames: 8,
            ahead: 16,
            ahead_while_building: 16,
            behind: 0,
        };
        let stream = BlockStream::start(Counting::new(frames), window, Arc::default());
        let stream = Arc::new(stream.unwrap());
        let mover = {
            let stream = stream.clone();
            thread::spawn(move || {
                let started = Instant::now();
                while started.elapsed() < Duration::from_millis(300) {
                    for head in (0..frames as i64).step_by(3) {
                        stream.set_playhead(head);
                    }
                }
            })
        };
        let (mut fresh, mut left, mut right) = (0, [0.0; 8], [0.0; 8]);
        while !mover.is_finished() {
            let head = stream.inner.playhead.load(Ordering::Relaxed);
            for at in head..head + 16 {
                let run = stream.run(at, 8);
                if stream.read(at, &mut left[..run], &mut right[..run]) {
                    fresh += 1;
                    assert_eq!(left[..run], expected(at, run, frames as i64)[..], "at {at}");
                }
            }
        }
        mover.join().unwrap();
        assert!(fresh > 0);
    }

    #[test]
    fn outside_the_track_is_silence_and_no_miss() {
        let source = Counting::new(1_000);
        source.open.store(false, Ordering::Release);
        let stream = stream(&source);
        assert_eq!(read(&stream, -30, 30), (vec![0.0; 30], vec![0.0; 30], true));
        assert_eq!(
            read(&stream, 1_000, 30),
            (vec![0.0; 30], vec![0.0; 30], true)
        );
        source.open.store(true, Ordering::Release);
    }

    #[test]
    fn a_read_that_meets_the_loader_writing_is_thrown_away() {
        let source = Counting::new(1_000);
        let stream = stream(&source);
        wait("the head", || stream.ready(0));
        let held = stream.inner.table[0].load(Ordering::Acquire) as usize - 1;
        let slot = &stream.inner.slots[held];
        slot.version.fetch_add(1, Ordering::AcqRel);
        assert!(!read(&stream, 0, 10).2);
        slot.version.fetch_add(1, Ordering::AcqRel);
        assert!(read(&stream, 0, 10).2);
        // A slot that holds another block by now.
        slot.block.store(7, Ordering::Release);
        assert!(!read(&stream, 0, 10).2);
    }

    #[test]
    fn a_cache_being_made_widens_the_window() {
        let source = Counting::new(5_000);
        let streams = Arc::new(Streams::default());
        let stream = BlockStream::start(source.clone(), WINDOW, streams.clone()).unwrap();
        wait("the head", || stream.ready(0));
        let loaded = |block: usize| stream.inner.table[block].load(Ordering::Acquire) != 0;
        assert!(!loaded(4));
        let building = streams.building();
        wait("the wider window", || stream.ready(0));
        assert!(loaded(4));
        drop(building);
        assert_eq!(streams.building.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_fork_has_its_own_playhead() {
        let source = Counting::new(5_000);
        let first = stream(&source);
        first.set_playhead(4_000);
        let second = first.fork().unwrap();
        wait("both windows", || first.ready(4_000) && second.ready(0));
        assert_eq!(read(&second, 0, 100).0, expected(0, 100, 5_000));
        assert_eq!(read(&first, 4_000, 100).0, expected(4_000, 100, 5_000));
    }

    #[test]
    fn dropping_a_stream_ends_its_loader() {
        let source = Counting::new(1_000);
        let stream = stream(&source);
        wait("the head", || stream.ready(0));
        let started = Instant::now();
        drop(stream);
        assert!(started.elapsed() < Duration::from_secs(1));
        wait("the loader gone", || Arc::strong_count(&source) == 1);
    }

    #[test]
    fn dropping_a_stream_does_not_wait_for_a_read_that_hangs() {
        let source = Counting::new(1_000);
        let stream = stream(&source);
        wait("the head", || stream.ready(0));
        source.open.store(false, Ordering::Release);
        stream.set_playhead(700);
        thread::sleep(Duration::from_millis(20));
        let dropping = thread::spawn(move || drop(stream));
        let started = Instant::now();
        while !dropping.is_finished() && started.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(1));
        }
        let dropped = dropping.is_finished();
        source.open.store(true, Ordering::Release);
        assert!(dropped, "the drop waited for the disk");
        wait("the loader gone", || Arc::strong_count(&source) == 1);
    }

    /// Block 1 fails `bad` times, then reads.
    struct Flaky(Arc<Counting>, AtomicU32);

    impl BlockSource for Flaky {
        fn frames(&self) -> u64 {
            self.0.frames
        }

        fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize> {
            let left = self.1.load(Ordering::Relaxed);
            if (100..200).contains(&first) && left > 0 {
                self.1.store(left - 1, Ordering::Relaxed);
                return Err(io::Error::other("a hiccup"));
            }
            self.0.read(first, out, scratch)
        }
    }

    #[test]
    fn a_fault_goes_once_the_block_reads_again() {
        let source = Arc::new(Flaky(Counting::new(1_000), AtomicU32::new(3)));
        let stream = BlockStream::start(source, WINDOW, Arc::default()).unwrap();
        wait("the third failure", || {
            stream.fault().is_some_and(|(tries, _)| tries >= 3)
        });
        wait("the block read", || stream.ready(0));
        assert_eq!(stream.fault(), None);
    }

    #[test]
    fn a_block_that_keeps_failing_is_reported_with_its_error() {
        let source = Arc::new(Broken(Counting::new(1_000)));
        let stream = BlockStream::start(source, WINDOW, Arc::default()).unwrap();
        wait("a first failure", || stream.fault().is_some());
        let (tries, error) = stream.fault().unwrap();
        assert_eq!((tries, error.as_str()), (1, "a bad sector"));
        wait("the third failure", || {
            stream.fault().is_some_and(|(tries, _)| tries >= 3)
        });
    }

    #[test]
    fn the_window_comes_from_the_config_in_frames() {
        let config = StreamConfig::new("/cache".into());
        assert_eq!(
            Window::new(&config, 48_000),
            Window {
                block_frames: 32_768,
                ahead: 288_000,
                ahead_while_building: 480_000,
                behind: 96_000,
            }
        );
        // 576_000 frames at the widest, over blocks of 32_768, can touch 19 blocks; each pin 5.
        assert_eq!(Window::new(&config, 48_000).slots(), 34);
    }
}
