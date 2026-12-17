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
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (slot, value) in self.values.iter().zip(values) {
            slot.store(value, Ordering::Relaxed);
        }
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    pub(crate) fn read(&self) -> [u64; N] {
        loop {
            let before = self.seq.load(Ordering::Acquire);
            if before & 1 == 1 {
                spin_loop();
                continue;
            }
            let values = std::array::from_fn(|i| self.values[i].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == before {
                return values;
            }
        }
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

/// Anchors kept for `read_at`: one callback's first anchor and the jumps of a loop in its buffer.
const KEPT: usize = 16;

pub struct TimeMap {
    cell: SeqCell<5>,
    /// The last `KEPT` anchors, oldest first, after how many were ever published.
    kept: SeqCell<{ 1 + KEPT * 5 }>,
    /// The track number and B of the loop playing, `u64::MAX` for none.
    loop_end: SeqCell<2>,
    /// The first anchor of the latest generation: a sender may only see later ones.
    began: SeqCell<2>,
    began_generation: AtomicU64,
}

impl Default for TimeMap {
    fn default() -> Self {
        TimeMap {
            cell: SeqCell::new([0; 5]),
            kept: SeqCell::new([0; 1 + KEPT * 5]),
            loop_end: SeqCell::new([0, u64::MAX]),
            began: SeqCell::new([u64::MAX, 0]),
            began_generation: AtomicU64::new(u64::MAX),
        }
    }
}

impl TimeMap {
    /// From the audio thread; never blocks.
    pub fn publish(&self, anchor: Anchor) {
        // Before the anchor, so a reader that sees the anchor sees where its generation began.
        if self.began_generation.load(Ordering::Relaxed) != anchor.generation {
            self.began_generation
                .store(anchor.generation, Ordering::Relaxed);
            self.began
                .write([anchor.generation, anchor.position as u64]);
        }
        let values = [
            anchor.position as u64,
            anchor.at_nanos,
            u64::from(anchor.playing),
            anchor.generation,
            anchor.loads,
        ];
        // One writer: what it reads back is what it last wrote.
        let mut kept = self.kept.read();
        let count = kept[0] as usize;
        let slot = 1 + (count % KEPT) * 5;
        kept[slot..slot + 5].copy_from_slice(&values);
        kept[0] += 1;
        self.kept.write(kept);
        self.cell.write(values);
    }

    /// B of the loop of track `loads` (each Load and Next numbers one): a reader ahead of the
    /// music stops there until the jump back is published.
    pub fn set_loop_end(&self, loads: u64, end: Option<i64>) {
        self.loop_end
            .write([loads, end.map_or(u64::MAX, |end| end as u64)]);
    }

    pub fn loop_end(&self, loads: u64) -> Option<i64> {
        let [of, end] = self.loop_end.read();
        (of == loads && end != u64::MAX).then_some(end as i64)
    }

    /// The anchor in effect at `nanos`: the last one at or before it, or the oldest kept.
    pub fn read_at(&self, nanos: u64) -> Anchor {
        let kept = self.kept.read();
        let mut found = None;
        for anchor in Self::in_order(&kept) {
            if found.is_none() || anchor.at_nanos <= nanos {
                found = Some(anchor);
            }
        }
        found.unwrap_or_else(|| self.read())
    }

    /// When the next break after the one in effect at `nanos` is heard, if one is kept.
    pub fn next_after(&self, nanos: u64) -> Option<u64> {
        let kept = self.kept.read();
        let now = self.read_at(nanos).generation;
        let next = Self::in_order(&kept)
            .find(|anchor| anchor.at_nanos > nanos && anchor.generation != now)
            .map(|anchor| anchor.at_nanos);
        next
    }

    fn in_order(kept: &[u64; 1 + KEPT * 5]) -> impl Iterator<Item = Anchor> + '_ {
        let count = kept[0] as usize;
        (count.saturating_sub(KEPT)..count).map(move |index| {
            let slot = 1 + (index % KEPT) * 5;
            let [position, at_nanos, playing, generation, loads] =
                std::array::from_fn(|i| kept[slot + i]);
            Anchor {
                position: position as i64,
                at_nanos,
                playing: playing != 0,
                generation,
                loads,
            }
        })
    }

    /// Where generation `generation` began, while it is the latest.
    pub fn began(&self, generation: u64) -> Option<i64> {
        let [began, position] = self.began.read();
        (began == generation).then_some(position as i64)
    }

    pub fn read(&self) -> Anchor {
        let [position, at_nanos, playing, generation, loads] = self.cell.read();
        Anchor {
            position: position as i64,
            at_nanos,
            playing: playing != 0,
            generation,
            loads,
        }
    }
}

// An alpha-beta filter on the time error: GAIN corrects the time, GAIN²/(2-GAIN) the rate.
const GAIN: f64 = 0.03;
const RATE_GAIN: f64 = GAIN * GAIN / (2.0 - GAIN);
/// Real devices are off by a few hundred ppm; anything past this is a glitch, not a clock.
const MAX_RATE_ERROR: f64 = 0.01;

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
        assert_eq!(map.next_after(10 * TICK), Some(11 * TICK));
        assert_eq!(map.next_after(12 * TICK), None);
        for k in 0..100 {
            map.publish(anchor(5_000 + k, (30 + k as u64) * TICK, 4));
        }
        assert_eq!(map.read_at(0).generation, 4);
    }

    #[test]
    fn the_loop_end_belongs_to_one_track() {
        let map = TimeMap::default();
        assert_eq!(map.loop_end(0), None);
        map.set_loop_end(3, Some(96_000));
        assert_eq!(map.loop_end(3), Some(96_000));
        assert_eq!(map.loop_end(4), None);
        map.set_loop_end(3, None);
        assert_eq!(map.loop_end(3), None);
    }

    #[test]
    fn began_is_the_first_anchor_of_the_latest_generation() {
        let map = TimeMap::default();
        assert_eq!(map.began(0), None);
        map.publish(anchor(100, TICK, 1));
        map.publish(anchor(580, 2 * TICK, 1));
        assert_eq!(map.began(1), Some(100));
        map.publish(anchor(9_000, 3 * TICK, 2));
        map.publish(anchor(9_480, 4 * TICK, 2));
        assert_eq!(map.began(2), Some(9_000));
        assert_eq!(map.began(1), None);
    }
}
