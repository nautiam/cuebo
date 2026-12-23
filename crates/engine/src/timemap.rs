//! Where the audio is heard and when, handed from the audio thread to the threads that send
//! timecode, and smoothed so those threads do not inherit the jitter of the callbacks.

use std::hint::spin_loop;
use std::sync::atomic::{fence, AtomicU64, Ordering};

/// Several values written together by one thread and read whole by others, without a lock.
pub(crate) struct SeqCell<const N: usize> {
    seq: AtomicU64,
    values: [AtomicU64; N],
}

impl<const N: usize> SeqCell<N> {
    pub(crate) fn new(values: [u64; N]) -> Self {
        SeqCell {
            seq: AtomicU64::new(0),
            values: values.map(AtomicU64::new),
        }
    }

    /// One writer only.
    pub(crate) fn write(&self, values: [u64; N]) {
        self.write_with(|slots| {
            for (slot, value) in slots.iter().zip(values) {
                slot.store(value, Ordering::Relaxed);
            }
        });
    }

    /// One writer only; `write` changes only the values it stores to.
    pub(crate) fn write_with(&self, write: impl FnOnce(&[AtomicU64; N])) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        write(&self.values);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// `read` may see a torn state; what it returns then is thrown away and it runs again.
    pub(crate) fn read_with<R>(&self, read: impl Fn(&[AtomicU64; N]) -> R) -> R {
        loop {
            let before = self.seq.load(Ordering::Acquire);
            if before & 1 == 1 {
                spin_loop();
                continue;
            }
            let value = read(&self.values);
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == before {
                return value;
            }
        }
    }

    pub(crate) fn read(&self) -> [u64; N] {
        self.read_with(|values| std::array::from_fn(|i| values[i].load(Ordering::Relaxed)))
    }
}

/// Engine sample `position` is heard at `at_nanos`, counted from the engine's epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub position: i64,
    pub at_nanos: u64,
    pub playing: bool,
    pub generation: u64,
    /// The number of the track playing (each Load and Next numbers one): a sender fed a new
    /// track waits for it.
    pub loads: u64,
}

/// What holds at a moment: the anchor in effect, B of the loop it plays, and the next break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InEffect {
    pub anchor: Anchor,
    /// The playhead goes no further than this until a later anchor jumps back.
    pub loop_end: Option<i64>,
    /// When the next anchor that is not a step on this one's line is heard, if one is kept.
    pub next_break: Option<u64>,
}

/// Anchors are kept by time: one less than `GAP` after the kept one before it takes the place
/// of the last, unless that one is a break. With jumps a frame (33 ms) or more apart, the kept
/// anchors reach at least 2.4 s back: past that output delay, a jump is seen early.
const KEPT: usize = 400;
const GAP: u64 = 10_000_000;
/// Position, time, playing, generation, track number, B or `NO_END`, `BREAK` or when the anchors
/// kept in this slot began, whether a loop's jump began the generation, and the position of the
/// first anchor kept in this slot.
const SLOT: usize = 9;
const BREAK: u64 = u64::MAX;
const NO_END: u64 = u64::MAX;

/// How a generation ended: its last anchor kept, B of the loop it played, and the break after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub last: Anchor,
    pub loop_end: Option<i64>,
    pub then: Option<Anchor>,
}

pub struct TimeMap {
    cell: SeqCell<5>,
    /// How many anchors were ever kept, then the last `KEPT` of them.
    kept: SeqCell<{ 1 + KEPT * SLOT }>,
    /// The first anchor of the latest generation: a sender may only see later ones.
    began: SeqCell<2>,
    began_generation: AtomicU64,
    /// The first anchor of the latest generation a command began, not a loop's jump.
    asked: SeqCell<5>,
    /// When the last sample rendered is heard; `u64::MAX` until a render says.
    rendered_until: AtomicU64,
}

impl Default for TimeMap {
    fn default() -> Self {
        TimeMap {
            cell: SeqCell::new([0; 5]),
            kept: SeqCell::new([0; 1 + KEPT * SLOT]),
            began: SeqCell::new([u64::MAX, 0]),
            began_generation: AtomicU64::new(u64::MAX),
            asked: SeqCell::new([0, 0, 0, u64::MAX, 0]),
            rendered_until: AtomicU64::new(u64::MAX),
        }
    }
}

fn cells(anchor: Anchor) -> [u64; 5] {
    [
        anchor.position as u64,
        anchor.at_nanos,
        u64::from(anchor.playing),
        anchor.generation,
        anchor.loads,
    ]
}

fn from_cells([position, at_nanos, playing, generation, loads]: [u64; 5]) -> Anchor {
    Anchor {
        position: position as i64,
        at_nanos,
        playing: playing != 0,
        generation,
        loads,
    }
}

fn field(kept: &[AtomicU64], index: usize, field: usize) -> u64 {
    kept[1 + (index % KEPT) * SLOT + field].load(Ordering::Relaxed)
}

impl TimeMap {
    /// From the audio thread; never blocks.
    pub fn publish(&self, anchor: Anchor) {
        self.publish_in_loop(anchor, None);
    }

    /// `loop_end` is B of the loop that plays from this anchor on, when it is still ahead.
    pub fn publish_in_loop(&self, anchor: Anchor, loop_end: Option<i64>) {
        self.publish_as(anchor, loop_end, false);
    }

    /// The first anchor of a loop's jump from B to A.
    pub fn publish_wrap(&self, anchor: Anchor, loop_end: Option<i64>) {
        self.publish_as(anchor, loop_end, true);
    }

    fn publish_as(&self, anchor: Anchor, loop_end: Option<i64>, wrap: bool) {
        // Before the anchor, so a reader that sees the anchor sees where its generation began.
        if self.began_generation.load(Ordering::Relaxed) != anchor.generation {
            self.began_generation
                .store(anchor.generation, Ordering::Relaxed);
            self.began
                .write([anchor.generation, anchor.position as u64]);
            if !wrap {
                self.asked.write(cells(anchor));
            }
        }
        let values = [
            anchor.position as u64,
            anchor.at_nanos,
            u64::from(anchor.playing),
            anchor.generation,
            anchor.loads,
            loop_end.map_or(NO_END, |end| end as u64),
        ];
        self.kept.write_with(|kept| {
            // One writer: what it reads back is what it last wrote.
            let count = kept[0].load(Ordering::Relaxed) as usize;
            let same = |index| (2..6).all(|f| field(kept, index, f) == values[f]);
            let first = count == 0 || !same(count - 1);
            let began = if first {
                BREAK
            } else {
                field(kept, count - 1, 6)
            };
            // Told with the first anchor only, kept with each: the first may no longer be.
            let goes_on = count > 0 && field(kept, count - 1, 3) == anchor.generation;
            let jumped = wrap || (goes_on && field(kept, count - 1, 7) != 0);
            let replace = began != BREAK && anchor.at_nanos < began.saturating_add(GAP);
            let index = if replace { count - 1 } else { count };
            let slot = 1 + (index % KEPT) * SLOT;
            for (f, value) in values.into_iter().enumerate() {
                kept[slot + f].store(value, Ordering::Relaxed);
            }
            if !replace {
                kept[slot + 8].store(anchor.position as u64, Ordering::Relaxed);
            }
            let began = match (first, replace) {
                (true, _) => BREAK,
                (false, true) => began,
                (false, false) => anchor.at_nanos,
            };
            kept[slot + 6].store(began, Ordering::Relaxed);
            kept[slot + 7].store(u64::from(jumped), Ordering::Relaxed);
            if !replace {
                kept[0].store(count as u64 + 1, Ordering::Relaxed);
            }
        });
        let [position, at, playing, generation, loads, _] = values;
        self.cell.write([position, at, playing, generation, loads]);
    }

    pub fn read_at(&self, nanos: u64) -> Anchor {
        self.in_effect(nanos).anchor
    }

    /// The last anchor kept at or before `nanos`, or the oldest kept, with what goes with it.
    pub fn in_effect(&self, nanos: u64) -> InEffect {
        self.find(nanos).0
    }

    /// Also how many kept anchors it looked at.
    fn find(&self, nanos: u64) -> (InEffect, usize) {
        let found = self.kept.read_with(|kept| {
            let count = kept[0].load(Ordering::Relaxed) as usize;
            let oldest = count.saturating_sub(KEPT);
            if count == 0 {
                return None;
            }
            // From the newest back: readers ask about now, and only the output delay is ahead.
            let mut found = oldest;
            let mut looked = 0;
            for index in (oldest..count).rev() {
                looked += 1;
                if field(kept, index, 1) <= nanos {
                    found = index;
                    break;
                }
            }
            let key = |index| std::array::from_fn::<u64, 4, _>(|f| field(kept, index, 2 + f));
            let next_break = (found + 1..count)
                .find(|&index| key(index) != key(found))
                .map(|index| field(kept, index, 1));
            let values: [u64; 6] = std::array::from_fn(|f| field(kept, found, f));
            Some((values, next_break, looked))
        });
        let Some((values, next_break, looked)) = found else {
            let anchor = self.read();
            let none = InEffect {
                anchor,
                loop_end: None,
                next_break: None,
            };
            return (none, 0);
        };
        let [position, at_nanos, playing, generation, loads, end] = values;
        let anchor = Anchor {
            position: position as i64,
            at_nanos,
            playing: playing != 0,
            generation,
            loads,
        };
        let loop_end = (end != NO_END).then_some(end as i64);
        (
            InEffect {
                anchor,
                loop_end,
                next_break,
            },
            looked,
        )
    }

    /// Where the sound of `anchor`, one that was in effect, is cut off by the next stall rendered
    /// after it: from there on it is heard by a later line.
    pub fn stall_after(&self, anchor: &Anchor, nanos_per_sample: f64) -> Option<i64> {
        if !anchor.playing {
            return None;
        }
        self.kept.read_with(|kept| {
            let count = kept[0].load(Ordering::Relaxed) as usize;
            let oldest = count.saturating_sub(KEPT);
            // As first kept in its slot: a later one may have taken the anchor's place there.
            let first = |index| {
                let (at, began) = (field(kept, index, 1), field(kept, index, 6));
                let at = if began == BREAK { at } else { began };
                (field(kept, index, 8) as i64, at)
            };
            let from = (oldest..count)
                .rev()
                .find(|&index| first(index).1 <= anchor.at_nanos)?;
            (from + 1..count)
                .take_while(|&index| field(kept, index, 3) == anchor.generation)
                .find_map(|index| {
                    let (position, at) = first(index);
                    let last = field(kept, index - 1, 0) as i64;
                    let took = at as f64 - field(kept, index - 1, 1) as f64;
                    let moved = position.saturating_sub(last) as f64 * nanos_per_sample;
                    (took - moved > jump_nanos(moved)).then_some(position)
                })
        })
    }

    /// Where the line in effect at `nanos` is heard while a loop's jump rendered after it is not
    /// yet: short of B. `None` once a command began a later generation: that is told at once.
    pub fn short_of_jump(&self, nanos: u64, generation: u64, nanos_per_sample: f64) -> Option<i64> {
        let InEffect {
            anchor, loop_end, ..
        } = self.in_effect(nanos);
        let b = loop_end?;
        let asked = self.asked().map_or(0, |asked| asked.generation);
        let only_jumps = anchor.generation < generation && asked <= anchor.generation;
        (only_jumps && anchor.playing && anchor.at_nanos <= nanos).then(|| {
            let since = (nanos - anchor.at_nanos) as f64 / nanos_per_sample;
            (anchor.position + since as i64).min(b - 1)
        })
    }

    /// The latest kept anchor of `generation`, which later ones may have followed.
    pub fn latest_of(&self, generation: u64) -> Option<Anchor> {
        self.end_of(generation).map(|ended| ended.last)
    }

    pub fn end_of(&self, generation: u64) -> Option<Ended> {
        let (last, end, then) = self.kept.read_with(|kept| {
            let count = kept[0].load(Ordering::Relaxed) as usize;
            let cells = |index| std::array::from_fn::<u64, 5, _>(|f| field(kept, index, f));
            (count.saturating_sub(KEPT)..count)
                .rev()
                .find(|&index| field(kept, index, 3) == generation)
                .map(|index| {
                    let then = (index + 1 < count).then(|| cells(index + 1));
                    (cells(index), field(kept, index, 5), then)
                })
        })?;
        Some(Ended {
            last: from_cells(last),
            loop_end: (end != NO_END).then_some(end as i64),
            then: then.map(from_cells),
        })
    }

    /// Where generation `generation` began: the latest, or one whose first anchor is still kept.
    pub fn began(&self, generation: u64) -> Option<i64> {
        let [began, position] = self.began.read();
        if began == generation {
            return Some(position as i64);
        }
        self.kept.read_with(|kept| {
            let count = kept[0].load(Ordering::Relaxed) as usize;
            let oldest = count.saturating_sub(KEPT);
            let first = (oldest..count).find(|&index| field(kept, index, 3) == generation)?;
            // The oldest kept may be a later one of its generation.
            (first > oldest || oldest == 0).then(|| field(kept, first, 0) as i64)
        })
    }

    /// Whether a loop jumped back to A after generation `seen`, up to the start of `generation`.
    pub fn looped(&self, seen: u64, generation: u64) -> bool {
        self.kept.read_with(|kept| {
            let count = kept[0].load(Ordering::Relaxed) as usize;
            (count.saturating_sub(KEPT)..count).any(|index| {
                let kept_generation = field(kept, index, 3);
                seen < kept_generation
                    && kept_generation <= generation
                    && field(kept, index, 7) != 0
            })
        })
    }

    /// From the audio thread, once a buffer is rendered.
    pub fn rendered_until(&self, nanos: u64) {
        self.rendered_until.store(nanos, Ordering::Release);
    }

    /// Its output is closed: nothing sent on it waits for a render.
    pub fn renders_no_more(&self) {
        self.rendered_until.store(u64::MAX, Ordering::Release);
    }

    pub fn heard_rendered_until(&self) -> u64 {
        self.rendered_until.load(Ordering::Acquire)
    }

    /// The latest anchor, and until when what is rendered is heard. Read in this order: a
    /// render anchors its block before it tells it rendered, so the anchor is never older.
    pub fn read_with_rendered_until(&self) -> (Anchor, u64) {
        let until = self.heard_rendered_until();
        (self.read(), until)
    }

    /// The latest generation a command began, from its first anchor.
    pub fn asked(&self) -> Option<Anchor> {
        let anchor = from_cells(self.asked.read());
        (anchor.generation != u64::MAX).then_some(anchor)
    }

    pub fn read(&self) -> Anchor {
        from_cells(self.cell.read())
    }
}

// An alpha-beta filter on the time error: GAIN corrects the time, GAIN²/(2-GAIN) the rate.
const GAIN: f64 = 0.03;
const RATE_GAIN: f64 = GAIN * GAIN / (2.0 - GAIN);
/// Real devices are off by a few hundred ppm; anything past this is a glitch, not a clock.
const MAX_RATE_ERROR: f64 = 0.01;
/// Off the line by this, and by twice the gap since the last anchor (up to five times this, as
/// callbacks come in bursts), sound was dropped and is heard from then on.
const JUMP_NANOS: f64 = 20e6;

/// The most a line may be off, `moved` ns of sound after the last look at it, before it jumps.
fn jump_nanos(moved: f64) -> f64 {
    (2.0 * moved).clamp(JUMP_NANOS, 5.0 * JUMP_NANOS)
}

/// A steady line through the anchors: the device's sample clock against the system clock.
#[derive(Clone, Copy, Debug)]
pub struct Smoother {
    nominal: f64,
    nanos_per_sample: f64,
    base_position: i64,
    base_nanos: f64,
    playing: bool,
    generation: Option<u64>,
}

impl Smoother {
    pub fn new(sample_rate: u32) -> Smoother {
        let nominal = 1e9 / f64::from(sample_rate.max(1));
        Smoother {
            nominal,
            nanos_per_sample: nominal,
            base_position: 0,
            base_nanos: 0.0,
            playing: false,
            generation: None,
        }
    }

    pub fn update(&mut self, anchor: Anchor) {
        let at = anchor.at_nanos as f64;
        let moved = anchor.position - self.base_position;
        if self.generation != Some(anchor.generation) || !anchor.playing || !self.playing {
            // A break in the sound: start again from this anchor, keeping the rate learned.
            self.generation = Some(anchor.generation);
            self.playing = anchor.playing;
            self.base_position = anchor.position;
            self.base_nanos = at;
            return;
        }
        if moved <= 0 {
            return;
        }
        let predicted = self.base_nanos + moved as f64 * self.nanos_per_sample;
        let error = at - predicted;
        self.base_position = anchor.position;
        if error.abs() > jump_nanos(moved as f64 * self.nanos_per_sample) {
            self.base_nanos = at;
            return;
        }
        self.base_nanos = predicted + GAIN * error;
        let limit = self.nominal * MAX_RATE_ERROR;
        self.nanos_per_sample = (self.nanos_per_sample + RATE_GAIN * error / moved as f64)
            .clamp(self.nominal - limit, self.nominal + limit);
    }

    pub fn generation(&self) -> Option<u64> {
        self.generation
    }

    pub fn nanos_at(&self, position: i64) -> u64 {
        let nanos =
            self.base_nanos + (position - self.base_position) as f64 * self.nanos_per_sample;
        nanos.round().max(0.0) as u64
    }

    /// Stands still while the transport does.
    pub fn position_at(&self, nanos: u64) -> i64 {
        self.exact_position_at(nanos).floor() as i64
    }

    /// With the fraction of a sample: what a device at another rate needs.
    pub fn exact_position_at(&self, nanos: u64) -> f64 {
        if !self.playing {
            return self.base_position as f64;
        }
        let since = nanos as f64 - self.base_nanos;
        self.base_position as f64 + since / self.nanos_per_sample
    }

    pub fn nanos_per_sample(&self) -> f64 {
        self.nanos_per_sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    const TICK: u64 = 10_000_000;

    fn anchor(position: i64, at_nanos: u64, generation: u64) -> Anchor {
        Anchor {
            position,
            at_nanos,
            playing: true,
            generation,
            loads: 0,
        }
    }

    /// A small deterministic generator, so the jitter is the same on every run.
    struct Lcg(u64);

    impl Lcg {
        /// Uniform in -1..1.
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        }
    }

    #[test]
    fn readers_never_see_a_torn_anchor() {
        let map = Arc::new(TimeMap::default());
        let done = Arc::new(AtomicBool::new(false));
        let writer = {
            let (map, done) = (map.clone(), done.clone());
            std::thread::spawn(move || {
                let mut p = 1i64;
                while !done.load(Ordering::Relaxed) {
                    map.publish(anchor(p, p as u64 * 7, p as u64));
                    p += 1;
                }
            })
        };
        for _ in 0..1_000_000 {
            let seen = map.read();
            assert_eq!(seen.at_nanos, seen.position as u64 * 7);
            assert_eq!(seen.generation, seen.position as u64);
        }
        done.store(true, Ordering::Relaxed);
        writer.join().unwrap();
    }

    /// The audio thread anchors a block before it tells it rendered: read as a pair, what is
    /// rendered is never told past the anchor read with it. Each block here is numbered by
    /// its anchor's generation and by the until it tells, so the two compare.
    #[test]
    fn a_rendered_until_is_never_read_newer_than_its_anchor() {
        let map = Arc::new(TimeMap::default());
        let done = Arc::new(AtomicBool::new(false));
        let writer = {
            let (map, done) = (map.clone(), done.clone());
            std::thread::spawn(move || {
                let mut p = 1i64;
                while !done.load(Ordering::Relaxed) {
                    map.publish(anchor(p, p as u64 * 7, p as u64));
                    map.rendered_until(p as u64);
                    p += 1;
                }
            })
        };
        let newer = (0..1_000_000).find_map(|_| {
            let (seen, until) = map.read_with_rendered_until();
            (until != u64::MAX && until > seen.generation).then_some((until, seen.generation))
        });
        // Stopped first: a writer left spinning would slow the tests after this one.
        done.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        assert_eq!(newer, None, "rendered until read with an older anchor");
    }

    #[test]
    fn a_delay_lowered_while_stopped_finds_the_new_line() {
        let map = TimeMap::default();
        let ms = |ms: u64| ms * 1_000_000;
        let stopped = |at| Anchor {
            playing: false,
            ..anchor(4_800, at, 1)
        };
        // Stopped at 4800 with 300 ms of delay: each block is heard 300 ms after it is made.
        for block in 0..50 {
            map.publish(stopped(ms(300 + 10 * block)));
        }
        // The delay drops to 0 at 500 ms: the new line is heard before the anchors kept.
        let new_line = anchor(9_600, ms(500), 2);
        map.publish(new_line);
        for at in [500, 650, 790, 900] {
            assert_eq!(map.read_at(ms(at)), new_line, "at {at} ms");
        }
        let before = map.in_effect(ms(499));
        assert_eq!(before.anchor.generation, 1);
        assert_eq!(before.next_break, Some(ms(500)));
    }

    #[test]
    fn smoother_follows_a_steady_clock() {
        let mut smoother = Smoother::new(48_000);
        for k in 0..1000 {
            smoother.update(anchor(480 * k, TICK * k as u64, 1));
            let ahead = k + 3;
            let error = smoother.nanos_at(480 * ahead) as i64 - (TICK * ahead as u64) as i64;
            assert!(error.abs() < 1000, "{error} ns at {k}");
            assert!((smoother.position_at(TICK * k as u64) - 480 * k).abs() <= 1);
        }
    }

    #[test]
    fn smoother_hides_callback_jitter() {
        let mut smoother = Smoother::new(48_000);
        let mut noise = Lcg(42);
        // Quarter frames of 30 fps: 400 samples, 8.333 ms apart.
        let quarter = 400i64;
        let step = 1e9 / 120.0;
        let mut previous: Option<f64> = None;
        let mut next = 0i64;
        for k in 0..1000u64 {
            let truth = TICK * (k + 10);
            let jitter = (noise.next() * 5e6) as i64;
            smoother.update(anchor(480 * k as i64, (truth as i64 + jitter) as u64, 1));
            // The quarter frames due before the next anchor are timed with what is known now.
            while (next * quarter) < 480 * (k as i64 + 1) {
                let at = smoother.nanos_at(next * quarter) as f64;
                if let (Some(before), true) = (previous, k >= 100) {
                    let off = (at - before - step).abs();
                    assert!(off < 0.5e6, "quarter frame {next} is {off} ns off");
                }
                previous = Some(at);
                next += 1;
            }
        }
    }

    #[test]
    fn smoother_tracks_a_drifting_clock() {
        let mut smoother = Smoother::new(48_000);
        // The device runs 200 ppm fast: 480.096 samples every 10 ms, for 60 seconds.
        for k in 0..6000u64 {
            let position = (k as f64 * 480.0 * 1.0002).round() as i64;
            smoother.update(anchor(position, TICK * k, 1));
            let ahead = ((k + 1) as f64 * 480.0 * 1.0002).round() as i64;
            let error = smoother.nanos_at(ahead) as i64 - (TICK * (k + 1)) as i64;
            assert!(error.abs() < 1_000_000, "{error} ns at {k}");
            // Correcting the time alone would trail by about 70 µs: the rate must be learned.
            if k >= 1000 {
                assert!(error.abs() < 25_000, "{error} ns at {k}");
            }
        }
    }

    #[test]
    fn the_exact_position_falls_between_samples() {
        let mut smoother = Smoother::new(48_000);
        for k in 0..100 {
            smoother.update(anchor(480 * k, TICK * k as u64, 1));
        }
        // A quarter of a sample (5208.3 ns) after sample 48_000.
        let at = TICK * 100 + 5_208;
        let exact = smoother.exact_position_at(at);
        assert!((exact - 48_000.25).abs() < 0.01, "{exact}");
        assert_eq!(exact.floor() as i64, smoother.position_at(at));
        let mut paused = anchor(5_000, 3_000_000_000, 2);
        paused.playing = false;
        smoother.update(paused);
        assert_eq!(smoother.exact_position_at(9_000_000_000), 5_000.0);
    }

    #[test]
    fn smoother_jumps_with_sound_a_stall_dropped() {
        let mut smoother = Smoother::new(48_000);
        for k in 0..100 {
            smoother.update(anchor(480 * k, TICK * k as u64, 1));
        }
        let dropped = 30_000_000;
        smoother.update(anchor(480 * 100, TICK * 100 + dropped, 1));
        let error = smoother.nanos_at(480 * 101) as i64 - (TICK * 101 + dropped) as i64;
        assert!(error.abs() < 100_000, "{error} ns");
    }

    #[test]
    fn smoother_rides_out_large_buffers_coming_in_bursts() {
        // 1024-frame buffers three at once, when the last is due: the line runs a buffer late, and
        // each one is a buffer off it. A sender reads each more than once.
        let period = 1024 * 1_000_000_000 / 48_000;
        for reads in [1, 2] {
            let mut smoother = Smoother::new(48_000);
            for k in 0..400u64 {
                for _ in 0..reads {
                    smoother.update(anchor(1024 * k as i64, period * (k - k % 3 + 2), 1));
                }
                let truth = period * (k + 2);
                let error = smoother.nanos_at(1024 * (k as i64 + 1)) as i64 - truth as i64;
                if k >= 200 {
                    assert!(
                        error.abs() < 3_000_000,
                        "{error} ns at {k}, read {reads} times"
                    );
                }
            }
        }
    }

    #[test]
    fn smoother_restarts_on_a_new_generation() {
        let mut smoother = Smoother::new(48_000);
        for k in 0..100 {
            smoother.update(anchor(480 * k, TICK * k as u64 + 3_000_000, 1));
        }
        smoother.update(anchor(1_000_000, 2_000_000_000, 2));
        assert_eq!(smoother.nanos_at(1_000_000), 2_000_000_000);
        assert_eq!(smoother.position_at(2_000_000_000), 1_000_000);
        let mut paused = anchor(5_000, 3_000_000_000, 3);
        paused.playing = false;
        smoother.update(paused);
        assert_eq!(smoother.position_at(9_000_000_000), 5_000);
    }

    #[test]
    fn the_anchor_in_effect_at_a_time_is_read_from_the_last_ones() {
        let map = TimeMap::default();
        // One callback: its first anchor, then two jumps inside its buffer.
        map.publish(anchor(1_000, 10 * TICK, 1));
        map.publish(anchor(200, 11 * TICK, 2));
        map.publish(anchor(200, 12 * TICK, 3));
        assert_eq!(map.read().generation, 3);
        assert_eq!(map.read_at(10 * TICK + 5).generation, 1);
        assert_eq!(map.read_at(11 * TICK).generation, 2);
        assert_eq!(map.read_at(12 * TICK - 1).generation, 2);
        assert_eq!(map.read_at(20 * TICK).generation, 3);
        // Before all it keeps, the oldest.
        assert_eq!(map.read_at(0).generation, 1);
        assert_eq!(map.in_effect(10 * TICK).next_break, Some(11 * TICK));
        assert_eq!(map.in_effect(12 * TICK).next_break, None);
        for k in 0..400 {
            map.publish(anchor(5_000 + k, (30 + k as u64) * TICK, 4));
        }
        assert_eq!(map.read_at(0).generation, 4);
    }

    #[test]
    fn the_loop_end_is_the_one_of_the_anchor_in_effect() {
        let map = TimeMap::default();
        map.publish_in_loop(anchor(0, 10 * TICK, 1), Some(96_000));
        // The loop is cleared in a later buffer, not yet heard.
        map.publish_in_loop(anchor(9_600, 30 * TICK, 1), None);
        assert_eq!(map.in_effect(20 * TICK).loop_end, Some(96_000));
        assert_eq!(map.in_effect(20 * TICK).next_break, Some(30 * TICK));
        assert_eq!(map.in_effect(30 * TICK).loop_end, None);
        // Cleared just after a step: the clear still starts where it is heard.
        let map = TimeMap::default();
        map.publish_in_loop(anchor(0, 0, 1), Some(96_000));
        map.publish_in_loop(anchor(960, 20_000_000, 1), Some(96_000));
        map.publish_in_loop(anchor(1_056, 22_000_000, 1), None);
        map.publish_in_loop(anchor(1_152, 24_000_000, 1), None);
        assert_eq!(map.in_effect(23_000_000).loop_end, None);
        assert_eq!(map.in_effect(21_000_000).loop_end, Some(96_000));
    }

    /// 50 kHz: 10 ms is 500 samples, with no rounding.
    const NANOS_PER_SAMPLE: f64 = 20_000.0;

    #[test]
    fn before_a_loop_jump_is_heard_the_line_is_the_one_it_jumps_from() {
        let map = TimeMap::default();
        map.publish_in_loop(anchor(91_000, 0, 1), Some(96_000));
        map.publish_in_loop(anchor(91_500, TICK, 1), Some(96_000));
        // B is rendered: the jump back to A is heard as the line reaches it.
        map.publish_wrap(anchor(48_000, 10 * TICK, 2), Some(96_000));
        let at = |nanos| map.short_of_jump(nanos, 2, NANOS_PER_SAMPLE);
        assert_eq!(at(5 * TICK), Some(93_500));
        assert_eq!(at(9 * TICK), Some(95_500));
        assert_eq!(at(10 * TICK), None);
        // Heard late, the jump still leaves the line short of B.
        let late = TimeMap::default();
        late.publish_in_loop(anchor(91_000, 0, 1), Some(96_000));
        late.publish_wrap(anchor(48_000, 12 * TICK, 2), Some(96_000));
        assert_eq!(
            late.short_of_jump(11 * TICK, 2, NANOS_PER_SAMPLE),
            Some(95_999)
        );
    }

    #[test]
    fn a_seek_after_the_line_is_not_held_short_of_b() {
        let map = TimeMap::default();
        map.publish_in_loop(anchor(91_000, 0, 1), Some(96_000));
        map.publish_in_loop(anchor(60_000, 100 * TICK, 2), Some(96_000));
        assert_eq!(map.short_of_jump(50 * TICK, 2, NANOS_PER_SAMPLE), None);
        // Nor before any anchor kept, a line out of the loop, or one on the generation playing.
        let map = TimeMap::default();
        map.publish_in_loop(anchor(91_000, 10 * TICK, 1), Some(96_000));
        map.publish_wrap(anchor(48_000, 20 * TICK, 2), Some(96_000));
        assert_eq!(map.short_of_jump(5 * TICK, 2, NANOS_PER_SAMPLE), None);
        let map = TimeMap::default();
        map.publish(anchor(91_000, 0, 1));
        map.publish_wrap(anchor(48_000, 100 * TICK, 2), None);
        assert_eq!(map.short_of_jump(50 * TICK, 2, NANOS_PER_SAMPLE), None);
        let map = TimeMap::default();
        map.publish_in_loop(anchor(91_000, 0, 1), Some(96_000));
        assert_eq!(map.short_of_jump(50 * TICK, 1, NANOS_PER_SAMPLE), None);
    }

    /// 128-frame callbacks, a jump back every frame of 30 fps, for 20 s.
    fn small_buffers_and_short_jumps(map: &TimeMap) -> impl Fn(u64) -> u64 {
        let callback = 128 * 1_000_000_000 / 48_000;
        let jump = 1_000_000_000 / 30;
        let generation_at = move |nanos: u64| 1 + nanos / jump;
        let mut at = 0;
        while at < 20_000_000_000 {
            let generation = generation_at(at);
            map.publish(anchor(at as i64, at, generation));
            let next = generation * jump;
            if next < at + callback {
                map.publish(anchor(next as i64, next, generation + 1));
            }
            at += callback;
        }
        generation_at
    }

    #[test]
    fn the_anchors_kept_reach_back_2_4_seconds_whatever_the_buffer() {
        let map = TimeMap::default();
        let generation_at = small_buffers_and_short_jumps(&map);
        let newest = map.read().at_nanos;
        for back_ms in 0..2_400 {
            let at = newest - back_ms * 1_000_000;
            let effect = map.in_effect(at);
            assert_eq!(
                effect.anchor.generation,
                generation_at(at),
                "{back_ms} ms back"
            );
            assert!(effect.anchor.at_nanos <= at, "{back_ms} ms back");
        }
    }

    #[test]
    fn each_stall_is_found_at_its_sample_500_ms_ahead() {
        for buffer in [32, 64, 128, 480, 1024] {
            let map = TimeMap::default();
            let nanos = |samples: i64| (samples as f64 * 1e9 / 48_000.0) as u64;
            let count = 24_000 / buffer + 1;
            let stalls = [count / 3, count / 3 + 1, count - 1];
            let at = |k: i64| {
                let stalled = stalls.iter().filter(|stall| **stall <= k).count() as u64;
                nanos(k * buffer) + stalled * 60_000_000
            };
            for k in 0..count {
                map.publish(anchor(k * buffer, at(k), 1));
            }
            for k in 0..count {
                let seen = map.read_at(at(k));
                let mut cuts = stalls.iter().map(|stall| stall * buffer);
                let next = cuts.find(|cut| *cut > seen.position);
                let found = map.stall_after(&seen, 1e9 / 48_000.0);
                assert_eq!(found, next, "{buffer}: {k}");
            }
        }
    }

    #[test]
    fn a_reader_looks_at_no_more_anchors_than_the_delay_holds() {
        let map = TimeMap::default();
        let _ = small_buffers_and_short_jumps(&map);
        let newest = map.read().at_nanos;
        // 500 ms of output delay: about 50 steps and 15 jumps.
        let (effect, looked) = map.find(newest - 500_000_000);
        assert!(looked <= 70, "{looked}");
        assert!(effect.next_break.is_some());
        let (_, looked) = map.find(0);
        assert!(looked <= KEPT, "{looked}");
    }

    #[test]
    fn the_newest_anchor_is_kept_for_the_line() {
        let map = TimeMap::default();
        for k in 0..1000u64 {
            map.publish(anchor(128 * k as i64, k * 2_666_667, 1));
        }
        assert_eq!(map.in_effect(u64::MAX).anchor, map.read());
    }

    #[test]
    fn a_loops_jump_is_told_from_a_command_while_its_generation_is_kept() {
        let map = TimeMap::default();
        map.publish_in_loop(anchor(0, 0, 1), Some(96_000));
        map.publish_wrap(anchor(48_000, 10 * TICK, 2), Some(96_000));
        map.publish_in_loop(anchor(60_000, 20 * TICK, 3), Some(96_000));
        assert!(map.looped(1, 2));
        // The seek after it, seen first with the jump missed, comes in a later round too.
        assert!(map.looped(1, 3));
        assert!(!map.looped(2, 3));
        assert!(!map.looped(2, 2));
        // Its first anchor is kept no more.
        map.publish_wrap(anchor(48_000, 30 * TICK, 4), Some(96_000));
        for k in 0..KEPT as u64 {
            let at = anchor(48_000 + 500 * k as i64, (31 + k) * TICK, 4);
            map.publish_in_loop(at, None);
        }
        assert!(map.looped(3, 4));
    }

    #[test]
    fn began_is_the_first_anchor_of_a_generation_while_it_is_kept() {
        let map = TimeMap::default();
        assert_eq!(map.began(0), None);
        map.publish(anchor(100, TICK, 1));
        map.publish(anchor(580, 2 * TICK, 1));
        assert_eq!(map.began(1), Some(100));
        map.publish(anchor(9_000, 3 * TICK, 2));
        map.publish(anchor(9_480, 4 * TICK, 2));
        assert_eq!(map.began(2), Some(9_000));
        assert_eq!(map.began(1), Some(100));
        assert_eq!(map.began(3), None);
        // Where the first anchor of 2 went, only later ones of it are left.
        for k in 5..KEPT as u64 + 3 {
            map.publish(anchor(9_000 + 480 * k as i64, k * TICK, 2));
        }
        map.publish(anchor(0, 1_000 * TICK, 3));
        assert_eq!(map.end_of(2).map(|ended| ended.last.generation), Some(2));
        assert_eq!((map.began(1), map.began(2)), (None, None));
    }
}
