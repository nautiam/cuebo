//! Slot 1's music played on another device. Slot 1's callback copies what it plays into a ring,
//! with its sample count and when it is heard, and the other device's callback resamples it to
//! its own clock.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    Slip, WindowFunction,
};

use crate::core::MAX_TAPS;
use crate::timemap::{Anchor, Smoother};

/// Slot 1's short callbacks are merged into marks this long, so the marks cannot run out.
const MERGED_FRAMES: usize = 32;
/// A timestamp this far off its line is a jump (an xrun), not jitter. Smaller than an LTC
/// slot's: the smoother would take seconds to walk off a step, and the pitch with it.
const CLOCK_JUMP_NANOS: f64 = 5e6;
/// Past this the follower fades out and starts again where it should be: pulling the pitch
/// for seconds would be heard. Settled, the error is a sample or two; while pulling in, tens.
const JUMP_SECONDS: f64 = 0.005;
const FADE_SECONDS: f64 = 0.005;
/// Music turned off or gone behind: shorter is heard as a cut on a PA.
pub(crate) const MUSIC_FADE_SECONDS: f64 = 0.02;
/// Real clocks are a few hundred ppm off: what the loop may ask, inside what Async allows.
const MAX_RATE_ERROR: f64 = 0.015;
const MAX_RELATIVE_RATIO: f64 = 1.02;

// The lock is a second-order loop on the phase error: wide at first to pull in a few hundred
// ppm within seconds, then narrowing so the timestamps' jitter stays out of the pitch.
const FAST_HZ: f64 = 0.5;
const SLOW_HZ: f64 = 0.01;
const NARROWING_SECONDS: f64 = 4.0;
const DAMPING: f64 = 1.0;
/// The phase error is smoothed this many times above the loop's bandwidth.
const PREFILTER: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowMode {
    /// Sinc resampling: clean, at some CPU and half the filter's length of delay.
    Async,
    /// Passes samples through and slips one now and then under a crossfade. Only for two
    /// devices at the same nominal rate; at different rates the follower uses Async.
    Slip,
}

#[derive(Clone, Copy, Debug)]
pub struct FollowConfig {
    pub source_rate: u32,
    pub own_rate: u32,
    /// The longest callback of the following device; longer ones are done in parts.
    pub max_block: usize,
    /// What the ring holds, in frames of slot 1.
    pub ring_frames: usize,
    /// Heard this much later than slot 1 (negative: earlier), as an LTC slot's delay.
    pub delay_nanos: i64,
    pub mode: FollowMode,
}

/// What a follower shows the control thread, written from its own device's callback.
#[derive(Debug)]
pub struct FollowStats {
    /// `f64` bits; infinity: none since the last read.
    least_lead: AtomicU64,
    restarts: AtomicU64,
    hole: AtomicBool,
    sounding: AtomicBool,
}

impl Default for FollowStats {
    fn default() -> Self {
        FollowStats {
            least_lead: AtomicU64::new(f64::INFINITY.to_bits()),
            restarts: AtomicU64::new(0),
            hole: AtomicBool::new(false),
            sounding: AtomicBool::new(false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowReading {
    /// In slot 1's frames, since the last read.
    pub least_lead: Option<f64>,
    pub restarts: u64,
    /// The ring did not have what a callback needed, since the last read.
    pub hole: bool,
    pub sounding: bool,
}

impl FollowStats {
    pub fn note(&self, follower: &Follower) {
        if let Some(lead) = follower.lead_frames() {
            // The reader resets it at any time: a plain store could undo that.
            let _ = self
                .least_lead
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |seen| {
                    (lead < f64::from_bits(seen)).then_some(lead.to_bits())
                });
            if lead < 0.0 {
                self.hole.store(true, Ordering::Relaxed);
            }
        }
        self.restarts.store(follower.restarts(), Ordering::Relaxed);
        self.sounding.store(follower.sounding(), Ordering::Relaxed);
    }

    pub fn take(&self) -> FollowReading {
        let least = f64::from_bits(
            self.least_lead
                .swap(f64::INFINITY.to_bits(), Ordering::Relaxed),
        );
        FollowReading {
            least_lead: least.is_finite().then_some(least),
            restarts: self.restarts.load(Ordering::Relaxed),
            hole: self.hole.swap(false, Ordering::Relaxed),
            sounding: self.sounding.load(Ordering::Relaxed),
        }
    }
}

/// One block of slot 1: its first output sample and when that sample is heard.
#[derive(Clone, Copy, Debug)]
struct Mark {
    first: i64,
    frames: usize,
    heard_at: u64,
    line: u64,
}

/// Slot 1's half.
pub struct FollowTap {
    frames: HeapProd<[f32; 2]>,
    marks: HeapProd<Mark>,
    /// Short writes gather here until they make a mark of `MERGED_FRAMES`.
    pending: Option<Mark>,
    nanos_per_frame: f64,
    dropped: Arc<AtomicU64>,
}

impl FollowTap {
    /// Frames skipped because the ring was full: the follower is too far ahead, not behind.
    pub fn dropped_frames(&self) -> Arc<AtomicU64> {
        self.dropped.clone()
    }

    /// One block as slot 1 plays it. Never allocates; a block that does not fit is skipped
    /// whole, and the follower sees a hole.
    /// `line` changes when slot 1's heard time steps on purpose (a new delay): the follower
    /// starts again on it without counting a restart.
    pub fn write(&mut self, left: &[f32], right: &[f32], first: i64, heard_at: u64, line: u64) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let joins = self.pending.is_some_and(|mark| {
            let due = mark.heard_at as f64 + mark.frames as f64 * self.nanos_per_frame;
            mark.line == line
                && mark.first + mark.frames as i64 == first
                && mark.frames < MERGED_FRAMES
                && (heard_at as f64 - due).abs() <= CLOCK_JUMP_NANOS
        });
        let marks_full = !joins && self.pending.is_some() && self.marks.is_full();
        if marks_full || self.frames.vacant_len() < frames {
            self.dropped.fetch_add(frames as u64, Ordering::Relaxed);
            return;
        }
        if !joins {
            if let Some(mark) = self.pending.take() {
                let _ = self.marks.try_push(mark);
            }
        }
        for (l, r) in left.iter().zip(right) {
            let _ = self.frames.try_push([*l, *r]);
        }
        let mark = self.pending.get_or_insert(Mark {
            first,
            frames: 0,
            heard_at,
            line,
        });
        mark.frames += frames;
        if mark.frames >= MERGED_FRAMES && !self.marks.is_full() {
            let _ = self.marks.try_push(*mark);
            self.pending = None;
        }
    }
}

/// A device clock heard through its callbacks: one line, broken where a timestamp jumps.
struct Clock {
    smoother: Smoother,
    breaks: u64,
}

impl Clock {
    fn new(rate: u32) -> Clock {
        Clock {
            smoother: Smoother::new(rate),
            breaks: 0,
        }
    }

    /// True when the line broke.
    fn update(&mut self, position: i64, heard_at: u64) -> bool {
        let broke = self.known()
            && (heard_at as f64 - self.smoother.nanos_at(position) as f64).abs() > CLOCK_JUMP_NANOS;
        if broke {
            self.breaks += 1;
        }
        self.smoother.update(Anchor {
            position,
            at_nanos: heard_at,
            playing: true,
            generation: self.breaks,
            loads: 0,
        });
        broke
    }

    fn known(&self) -> bool {
        self.smoother.generation().is_some()
    }
}

#[derive(Clone, Copy, Debug)]
struct Lock {
    /// Slot 1's sample, with its fraction, that the next output frame plays.
    position: f64,
    /// Slot 1's frames per output frame: the loop's integrator, which learns the clocks' ratio.
    learned: f64,
    /// What the resampler plays at now: the integrator and the proportional pull.
    rate: f64,
    smoothed_error: f64,
    /// Output frames since the lock started; they narrow the loop.
    played: u64,
    fading_out: bool,
    /// Fading out for a jump or a broken clock, not for a hole.
    jumped: bool,
}

/// The other device's half.
pub struct Follower {
    frames: HeapCons<[f32; 2]>,
    marks: HeapCons<Mark>,
    mark_room: usize,
    line: u64,
    /// Slot 1's sample after the newest in the ring.
    newest: Option<i64>,
    /// When, on this device's clock, `newest` last moved, and how long slot 1's last mark was.
    fed_at: u64,
    mark_nanos: f64,
    heard_now: u64,
    lead: Option<f64>,
    restarts: u64,
    /// Set by `set_delay` or a new line: the jump it makes is no restart.
    deliberate: bool,
    source_broke: bool,
    music_on: bool,
    music_gain: f32,
    /// Runs of consecutive frames in the ring, oldest first; a gap between two is a hole.
    runs: VecDeque<Mark>,
    /// Frames of the oldest run already taken.
    taken: usize,
    /// Slot 1's sample the resampler reads next: a front of the ring past it is a hole.
    next_input: i64,
    source: Clock,
    own: Clock,
    resampler: Box<dyn Resampler<f32>>,
    mode: FollowMode,
    own_rate: f64,
    nominal: f64,
    max_block: usize,
    delay_nanos: f64,
    jump_frames: f64,
    fade_step: f32,
    music_step: f32,
    gain: f32,
    lock: Option<Lock>,
    /// The ratio learned and how narrow the loop got, kept for a start after a hole or a jump:
    /// the clocks have not changed.
    learned: Option<(f64, u64)>,
    /// Where the last lock would be now, after a hole. One reading of the clocks is a sample
    /// or so off, which the narrow loop would take a minute to undo.
    coast: Option<f64>,
    input: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
    last_error: f64,
}

pub fn follow(config: FollowConfig) -> (FollowTap, Follower) {
    let source_rate = config.source_rate.max(1);
    let own_rate = config.own_rate.max(1);
    let max_block = config.max_block.max(8);
    let ratio = f64::from(own_rate) / f64::from(source_rate);
    let mode = if source_rate == own_rate {
        config.mode
    } else {
        FollowMode::Async
    };
    let resampler: Box<dyn Resampler<f32>> = match mode {
        FollowMode::Async => Box::new(
            Async::<f32>::new_sinc(
                ratio,
                MAX_RELATIVE_RATIO,
                &sinc_parameters(),
                max_block,
                2,
                FixedAsync::Output,
            )
            .expect("valid sinc parameters"),
        ),
        FollowMode::Slip => Box::new(
            Slip::<f32>::new(max_block, 2, FixedAsync::Output).expect("block of 8 or more"),
        ),
    };
    let input_max = resampler.input_frames_max();
    let (frames, frames_out) = HeapRb::new(config.ring_frames.max(1)).split();
    let mark_room = config.ring_frames / MERGED_FRAMES + 64;
    let (marks, marks_out) = HeapRb::new(mark_room).split();
    let fade = (FADE_SECONDS * f64::from(own_rate)).max(1.0);
    let follower = Follower {
        frames: frames_out,
        marks: marks_out,
        mark_room,
        line: 0,
        newest: None,
        fed_at: 0,
        mark_nanos: 0.0,
        heard_now: 0,
        lead: None,
        restarts: 0,
        deliberate: false,
        source_broke: false,
        music_on: true,
        music_gain: 1.0,
        runs: VecDeque::with_capacity(mark_room),
        taken: 0,
        next_input: 0,
        source: Clock::new(source_rate),
        own: Clock::new(own_rate),
        resampler,
        mode,
        own_rate: f64::from(own_rate),
        nominal: 1.0 / ratio,
        max_block,
        delay_nanos: config.delay_nanos as f64,
        jump_frames: JUMP_SECONDS * f64::from(source_rate),
        fade_step: (1.0 / fade) as f32,
        music_step: (1.0 / (MUSIC_FADE_SECONDS * f64::from(own_rate)).max(1.0)) as f32,
        gain: 0.0,
        lock: None,
        learned: None,
        coast: None,
        input: vec![vec![0.0; input_max]; 2],
        output: vec![vec![0.0; max_block]; 2],
        last_error: 0.0,
    };
    let tap = FollowTap {
        frames,
        marks,
        pending: None,
        nanos_per_frame: 1e9 / f64::from(source_rate),
        dropped: Arc::default(),
    };
    (tap, follower)
}

const SINC_LEN: usize = 128;
const ASYNC_LAG_FRAMES: f64 = (SINC_LEN / 2 - 1) as f64;

fn sinc_parameters() -> SincInterpolationParameters {
    SincInterpolationParameters {
        sinc_len: SINC_LEN,
        f_cutoff: None,
        interpolation: SincInterpolationType::Cubic,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    }
}

impl Follower {
    /// Fills one callback whose first frame is this device's sample `first`, heard at
    /// `heard_at`. Never allocates.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32], first: i64, heard_at: u64) {
        let frames = left.len().min(right.len());
        left.fill(0.0);
        right.fill(0.0);
        self.heard_now = heard_at;
        let (source_broke, new_line) = self.take_marks();
        let own_broke = self.own.update(first, heard_at);
        // Kept over a callback that plays nothing, so the next jump is not counted as its own.
        self.deliberate |= new_line;
        self.source_broke |= source_broke;
        if !self.source.known() || frames == 0 {
            return;
        }
        let deliberate = std::mem::take(&mut self.deliberate);
        let source_broke = std::mem::take(&mut self.source_broke);
        let at = self.own.smoother.nanos_at(first) as f64 - self.delay_nanos;
        let wanted = self.source.smoother.exact_position_at(at.max(0.0) as u64);
        let broke = source_broke || own_broke;
        match &mut self.lock {
            Some(lock) => {
                self.last_error = wanted - lock.position;
                let jumped = self.last_error.abs() > self.jump_frames;
                if (broke || jumped || deliberate) && !lock.fading_out {
                    let own = own_broke || (jumped && !source_broke && !deliberate);
                    self.restarts += u64::from(own);
                }
                if broke || jumped || deliberate {
                    lock.fading_out = true;
                    lock.jumped = true;
                }
                if !lock.fading_out {
                    // Slip plays up to a frame off the line before it slips one: aim it at
                    // the middle of that frame.
                    // Near equal clocks the side flips back and forth: the aim eases to the
                    // line instead of jumping a frame.
                    let slip = match self.mode {
                        FollowMode::Slip => 0.5 * ((1.0 - lock.learned) / 2e-6).clamp(-1.0, 1.0),
                        FollowMode::Async => 0.0,
                    };
                    let error = self.last_error - slip;
                    steer(lock, error, frames, self.own_rate, self.nominal);
                    self.learned = Some((lock.learned, lock.played));
                }
            }
            None => {
                if broke {
                    self.forget_phase();
                }
                self.start(wanted);
            }
        }
        let mut done = 0;
        while done < frames && self.lock.is_some() {
            let part = (frames - done).min(self.max_block);
            self.play(&mut left[done..done + part], &mut right[done..done + part]);
            done += part;
        }
        let rate = self.learned.map_or(self.nominal, |(rate, _)| rate);
        if let Some(coast) = &mut self.coast {
            *coast += (frames - done) as f64 * rate;
        }
        let target = if self.music_on { 1.0 } else { 0.0 };
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.music_gain = if (target - self.music_gain).abs() <= self.music_step {
                target
            } else {
                self.music_gain + self.music_step.copysign(target - self.music_gain)
            };
            *l *= self.music_gain;
            *r *= self.music_gain;
        }
        let end = self.own.smoother.nanos_at(first + frames as i64) as f64 - self.delay_nanos;
        let needed =
            self.source.smoother.exact_position_at(end.max(0.0) as u64) + self.lag_frames();
        self.lead = self.newest.map(|newest| newest as f64 - needed);
    }

    /// After a jump the loop opens wide again to pull in on the new line; the ratio stays.
    fn forget_phase(&mut self) {
        self.coast = None;
        if let Some((_, played)) = &mut self.learned {
            *played = 0;
        }
    }

    /// Slot 1's frames in the ring past the last one this callback needed. Negative when the
    /// ring does not have them yet; None before slot 1's clock is known.
    pub fn lead_frames(&self) -> Option<f64> {
        self.lead
    }

    /// Starts after a hole, a jump or a break of its own clock or ring; not slot 1's, not a line.
    pub fn restarts(&self) -> u64 {
        self.restarts
    }

    /// Some of its music reaches the device.
    pub fn sounding(&self) -> bool {
        self.lock.is_some() && self.music_gain > 0.0
    }

    /// Off fades the music out; the follower keeps tracking slot 1.
    pub fn set_gain(&mut self, on: bool) {
        self.music_on = on;
        // Silent until it locks, so nothing to fade: its ramp would not have run by then.
        if !on && self.lock.is_none() {
            self.music_gain = 0.0;
        }
    }

    /// Heard this much later than slot 1 from now on: a jump, not a restart.
    pub fn set_delay(&mut self, delay_nanos: i64) {
        self.delay_nanos = delay_nanos as f64;
        self.deliberate = true;
    }

    /// The marks `(first, frames, heard_at)` and frames in the ring, taken out.
    #[cfg(test)]
    pub(crate) fn drain_for_test(&mut self) -> Drained {
        let marks = std::iter::from_fn(|| self.marks.try_pop())
            .map(|mark| (mark.first, mark.frames, mark.heard_at))
            .collect();
        (
            marks,
            std::iter::from_fn(|| self.frames.try_pop()).collect(),
        )
    }

    pub fn mode(&self) -> FollowMode {
        self.mode
    }

    /// Where slot 1 should be against where the follower is, in slot 1's samples.
    pub fn phase_error(&self) -> f64 {
        self.last_error
    }

    /// Output frames per frame of slot 1, as last given to the resampler.
    pub fn ratio(&self) -> Option<f64> {
        self.lock.map(|lock| 1.0 / lock.rate)
    }

    /// Nothing came from slot 1 for longer than one of its marks: a dry ring is its doing.
    fn slot_1_stalled(&self) -> bool {
        self.heard_now.saturating_sub(self.fed_at) as f64 > self.mark_nanos + CLOCK_JUMP_NANOS
    }

    /// Whether slot 1's clock broke, and whether a new line began.
    fn take_marks(&mut self) -> (bool, bool) {
        let (mut broke, mut new_line) = (false, false);
        while let Some(mark) = self.marks.try_pop() {
            if mark.line != self.line {
                self.line = mark.line;
                // A new generation of the smoother: the line starts again from this mark.
                self.source.breaks += 1;
                new_line = true;
            }
            broke |= self.source.update(mark.first, mark.heard_at);
            let end = mark.first + mark.frames as i64;
            if self.newest.is_none_or(|newest| end > newest) {
                self.fed_at = self.heard_now;
                self.mark_nanos = mark.frames as f64 * 1e9 / (self.own_rate * self.nominal);
            }
            self.newest = Some(self.newest.map_or(end, |newest| newest.max(end)));
            match self.runs.back_mut() {
                Some(run) if run.first + run.frames as i64 == mark.first => {
                    run.frames += mark.frames
                }
                _ => {
                    // Room for as many runs as marks: past that the oldest goes, so the deque
                    // never grows.
                    if self.runs.len() == self.mark_room {
                        let left = self.front().map_or(0, |(_, left)| left);
                        self.frames.skip(left);
                        self.take(left);
                    }
                    self.runs.push_back(mark);
                }
            }
        }
        (broke && !new_line, new_line)
    }

    /// Slot 1's sample at the front of the ring, and how many follow it before a hole.
    fn front(&self) -> Option<(i64, usize)> {
        let run = self.runs.front()?;
        Some((run.first + self.taken as i64, run.frames - self.taken))
    }

    /// Takes `count` frames of the front run, which has them.
    fn take(&mut self, count: usize) {
        self.taken += count;
        if self
            .runs
            .front()
            .is_some_and(|run| self.taken >= run.frames)
        {
            self.runs.pop_front();
            self.taken = 0;
        }
    }

    /// Starts on `wanted`, or where the last lock would be, once the ring has it; until then
    /// the device stays silent.
    fn start(&mut self, wanted: f64) {
        let position = match self.coast {
            Some(coast) if (coast - wanted).abs() < self.jump_frames => coast,
            _ => wanted,
        };
        self.resampler.reset();
        let lag = self.lag_frames();
        let begin = (position + lag).ceil() as i64;
        while let Some((front, left)) = self.front() {
            if begin < front {
                // Older than the ring: the wait ends as `wanted` moves on.
                return;
            }
            let skip = ((begin - front) as usize).min(left);
            self.frames.skip(skip);
            self.take(skip);
            if skip < left {
                break;
            }
        }
        let Some((_, left)) = self.front() else {
            return;
        };
        if left < self.resampler.input_frames_next() {
            return;
        }
        let (learned, played) = self.learned.unwrap_or((self.nominal, 0));
        self.next_input = begin;
        self.gain = 0.0;
        self.last_error = 0.0;
        self.lock = Some(Lock {
            position: begin as f64 - lag,
            learned,
            rate: learned,
            smoothed_error: 0.0,
            played,
            fading_out: false,
            jumped: false,
        });
        self.coast = None;
    }

    /// How far behind its input the resampler plays, in slot 1's samples. Measured with the
    /// tone test: `output_delay()` is a frame more, and rounded to output frames.
    fn lag_frames(&self) -> f64 {
        match self.mode {
            FollowMode::Async => ASYNC_LAG_FRAMES,
            FollowMode::Slip => 0.0,
        }
    }

    fn play(&mut self, left: &mut [f32], right: &mut [f32]) {
        let Some(mut lock) = self.lock else {
            return;
        };
        let frames = left.len();
        // Slip needs 4 frames for a crossfade; so few frames are passed through as they are.
        let through = self.mode == FollowMode::Slip && frames < 4;
        if let Some(adjust) = self.resampler.as_adjustable() {
            // `steer` keeps the rate inside the range, so this cannot fail.
            let _ = adjust.set_resample_ratio(1.0 / lock.rate, false);
        }
        if let Some(resize) = self.resampler.as_resizable() {
            let _ = resize.set_chunk_size(frames);
        }
        let needed = if through {
            frames
        } else {
            self.resampler.input_frames_next()
        };
        // A run that ended with the last read leaves the next one at the front: a hole too.
        let available = match self.front() {
            Some((front, left)) if front == self.next_input => left,
            _ => 0,
        };
        let read = needed.min(available);
        self.next_input += read as i64;
        for n in 0..read {
            let frame = self.frames.try_pop().unwrap_or_default();
            self.input[0][n] = frame[0];
            self.input[1][n] = frame[1];
        }
        self.take(read);
        let short = read < needed;
        let indexing = Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len: short.then_some(read),
            active_channels_mask: None,
        };
        let processed = if through {
            for channel in 0..2 {
                self.output[channel][..read].copy_from_slice(&self.input[channel][..read]);
                self.output[channel][read..frames].fill(0.0);
            }
            true
        } else {
            self.resample(needed, frames, &indexing)
        };
        if !processed {
            self.lock = None;
            self.forget_phase();
            return;
        }
        // The ring ran dry or reached a hole: the output made of what it had fades out, and
        // the follower starts again where it should be once there is more.
        let valid = if short {
            if !lock.fading_out && !self.slot_1_stalled() {
                self.restarts += 1;
            }
            lock.fading_out = true;
            let missing = ((needed - read) as f64 / lock.rate).ceil() as usize;
            frames.saturating_sub(missing)
        } else {
            frames
        };
        for n in 0..frames {
            if lock.fading_out {
                // Silent by the end of the valid output, however loud it was.
                let remaining = valid.saturating_sub(n).max(1) as f32;
                self.gain = (self.gain - self.fade_step.max(self.gain / remaining)).max(0.0);
            } else {
                self.gain = (self.gain + self.fade_step).min(1.0);
            }
            let gain = if n < valid { self.gain } else { 0.0 };
            left[n] = self.output[0][n] * gain;
            right[n] = self.output[1][n] * gain;
        }
        lock.position += frames as f64 * lock.rate;
        lock.played += frames as u64;
        if lock.fading_out && self.gain == 0.0 {
            self.lock = None;
            if lock.jumped {
                self.forget_phase();
            } else {
                self.coast = Some(lock.position);
            }
        } else {
            self.lock = Some(lock);
        }
    }

    fn resample(&mut self, needed: usize, frames: usize, indexing: &Indexing) -> bool {
        match (
            SequentialSliceOfVecs::new(&self.input, 2, needed),
            SequentialSliceOfVecs::new_mut(&mut self.output, 2, frames),
        ) {
            (Ok(input), Ok(mut output)) => self
                .resampler
                .process_into_buffer(&input, &mut output, Some(indexing))
                .is_ok(),
            _ => false,
        }
    }
}

/// One step of the loop, once a callback: the integrator learns the rate, the proportional
/// part pulls the phase.
fn steer(lock: &mut Lock, error: f64, frames: usize, own_rate: f64, nominal: f64) {
    let seconds = lock.played as f64 / own_rate;
    let hz = SLOW_HZ + (FAST_HZ - SLOW_HZ) * (-seconds / NARROWING_SECONDS).exp();
    let omega = std::f64::consts::TAU * hz;
    let dt = frames as f64 / own_rate;
    let prefilter = std::f64::consts::TAU * PREFILTER * hz;
    lock.smoothed_error += (error - lock.smoothed_error) * (dt * prefilter).min(1.0);
    let (low, high) = (
        nominal * (1.0 - MAX_RATE_ERROR),
        nominal * (1.0 + MAX_RATE_ERROR),
    );
    lock.learned =
        (lock.learned + omega * omega / own_rate * lock.smoothed_error * dt).clamp(low, high);
    lock.rate =
        (lock.learned + 2.0 * DAMPING * omega / own_rate * lock.smoothed_error).clamp(low, high);
}

#[cfg(test)]
pub(crate) type Drained = (Vec<(i64, usize, u64)>, Vec<[f32; 2]>);

/// What a music slot asks of slot 1's output delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Need {
    Off,
    /// Not measured yet: the delay is not lowered on its account.
    Unknown,
    /// The delay it needs, in slot 1's frames, before the margin.
    Frames(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DelayPlan {
    pub frames: usize,
    pub behind: [bool; MAX_TAPS],
}

/// The delay for the slots that fit under `max`; the others are behind. Stopped, it moves
/// either way past `hysteresis`; in a drained pause it only rises.
pub(crate) fn plan_output_delay(
    current: usize,
    needs: &[Need; MAX_TAPS],
    margin: usize,
    max: usize,
    hysteresis: usize,
    stopped: bool,
) -> DelayPlan {
    if needs.iter().all(|need| *need == Need::Off) {
        return DelayPlan {
            frames: 0,
            behind: [false; MAX_TAPS],
        };
    }
    let mut behind = [false; MAX_TAPS];
    let mut wanted = 0;
    for (need, behind) in needs.iter().zip(&mut behind) {
        if let Need::Frames(frames) = *need {
            let frames = frames.max(0.0).ceil() as usize + margin;
            if frames > max {
                *behind = true;
            } else {
                wanted = wanted.max(frames);
            }
        }
    }
    if needs.contains(&Need::Unknown) {
        wanted = wanted.max(current);
    }
    let moves = if stopped {
        wanted.abs_diff(current) > hysteresis
    } else {
        wanted > current
    };
    DelayPlan {
        frames: if moves { wanted } else { current },
        behind,
    }
}

/// A slot's need from the latencies its devices report, in slot 1's frames at `rate`.
pub(crate) fn first_need(
    latency_1: u64,
    latency_k: u64,
    block_k: usize,
    own_rate: u32,
    delay_nanos: i64,
    rate: u32,
) -> f64 {
    let block = block_k as f64 * 1e9 / f64::from(own_rate.max(1));
    let nanos = latency_k as f64 + block - latency_1 as f64 - delay_nanos as f64;
    nanos * f64::from(rate) / 1e9 + ASYNC_LAG_FRAMES
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;

    const MARGIN: usize = 1_000;
    const MAX: usize = 24_000;
    const HYSTERESIS: usize = 240;

    fn plan(current: usize, needs: [Need; MAX_TAPS], stopped: bool) -> DelayPlan {
        plan_output_delay(current, &needs, MARGIN, MAX, HYSTERESIS, stopped)
    }

    /// Calls `write` for each of slot 1's callbacks and `render` for each of the other
    /// device's, in the order of their times: `(first sample, callback time in ns)`.
    fn drive(
        seconds: f64,
        source: (u32, usize, f64),
        own: (u32, usize),
        mut write: impl FnMut(i64, f64),
        mut render: impl FnMut(i64, f64),
    ) {
        let (source_rate, source_block, ppm) = source;
        let (own_rate, own_block) = own;
        let (mut s, mut o) = (0u64, 0u64);
        loop {
            let source_at = (s * source_block as u64) as f64 * 1e9
                / (f64::from(source_rate) * (1.0 + ppm * 1e-6));
            let own_at = (o * own_block as u64) as f64 * 1e9 / f64::from(own_rate) + 0.37e6;
            if source_at.min(own_at) > seconds * 1e9 {
                return;
            }
            if source_at <= own_at {
                write((s * source_block as u64) as i64, source_at);
                s += 1;
            } else {
                render((o * own_block as u64) as i64, own_at);
                o += 1;
            }
        }
    }

    fn config(source_rate: u32, ring_frames: usize) -> FollowConfig {
        FollowConfig {
            source_rate,
            own_rate: RATE,
            max_block: 512,
            ring_frames,
            delay_nanos: 0,
            mode: FollowMode::Async,
        }
    }

    /// Slot 1 heard `latency` after its callback (and `shift(t)` more); the other device 12 ms.
    fn followed(
        source: (u32, usize, f64),
        seconds: f64,
        latency: f64,
        shift: impl Fn(f64) -> (f64, u64),
        mut each: impl FnMut(&Follower, f64),
    ) -> Follower {
        let (mut tap, mut follower) = follow(config(source.0, 1 << 16));
        let block = vec![0.25f32; source.1];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        drive(
            seconds,
            source,
            (RATE, 256),
            |first, at| {
                let (by, line) = shift(at);
                tap.write(&block, &block, first, (at + latency + by) as u64, line);
            },
            |first, at| {
                follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
                each(&follower, at);
            },
        );
        follower
    }

    #[test]
    fn a_full_ring_counts_what_it_drops() {
        let (mut tap, _follower) = follow(config(RATE, 1_024));
        let block = vec![0.0; 512];
        for n in 0..4 {
            tap.write(&block, &block, n * 512, n as u64 * 10_666_667, 0);
        }
        assert_eq!(tap.dropped_frames().load(Ordering::Relaxed), 1_024);
    }

    #[test]
    fn small_slot_1_blocks_do_not_run_out_of_marks() {
        for (rate, block) in [(48_000u32, 64usize), (192_000, 16)] {
            let ring = 2 * rate as usize;
            let (mut tap, mut follower) = follow(config(rate, ring));
            let frames = vec![0.0; block];
            let mut jitter = 1u64;
            for n in 0..ring / block {
                jitter = jitter
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                let wobble = (jitter >> 33) as f64 / f64::from(u32::MAX >> 1) * 2e6 - 1e6;
                let heard = (n * block) as f64 * 1e9 / f64::from(rate) + 20e6 + wobble;
                tap.write(&frames, &frames, (n * block) as i64, heard as u64, 0);
            }
            assert_eq!(tap.dropped_frames().load(Ordering::Relaxed), 0, "{rate}");
            let mut seen = 0;
            while let Some(mark) = follower.marks.try_pop() {
                assert!(
                    mark.frames <= MERGED_FRAMES + block,
                    "{rate}: {}",
                    mark.frames
                );
                assert_eq!(mark.first as usize, seen);
                seen += mark.frames;
            }
            assert!(ring - seen < MERGED_FRAMES, "{rate}: {seen}");
        }
    }

    #[test]
    fn the_clock_sees_slot_1_drift_through_merged_marks() {
        let follower = followed((RATE, 16, 50.0), 40.0, 30e6, |_| (0.0, 0), |_, _| {});
        let ratio = follower.ratio().expect("locked");
        assert!((ratio * (1.0 + 50e-6) - 1.0).abs() < 5e-6, "{ratio}");
    }

    #[test]
    fn a_new_line_starts_the_follower_without_a_restart() {
        // D rises by 3 ms at 10 s: under the jump threshold, so only the line tells.
        let mut error_after = 0.0f64;
        let follower = followed(
            (RATE, 256, 0.0),
            14.0,
            30e6,
            |at| if at >= 10e9 { (3e6, 1) } else { (0.0, 0) },
            |follower, at| {
                if at > 11e9 {
                    error_after = error_after.max(follower.phase_error().abs());
                }
            },
        );
        assert!(error_after < 2.0, "{error_after}");
        assert_eq!(follower.restarts(), 0);
    }

    #[test]
    fn a_delay_set_before_an_empty_callback_is_still_no_restart() {
        let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
        let block = vec![0.25f32; 256];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        let mut moved = false;
        drive(
            6.0,
            (RATE, 256, 0.0),
            (RATE, 256),
            |first, at| tap.write(&block, &block, first, (at + 30e6) as u64, 0),
            |first, at| {
                if at > 3e9 && !moved {
                    moved = true;
                    follower.set_delay(20_000_000);
                    follower.render(&mut [], &mut [], first, (at + 12e6) as u64);
                }
                follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
            },
        );
        assert_eq!(follower.restarts(), 0);
    }

    #[test]
    fn a_slot_1_break_is_not_a_restart_of_the_follower() {
        let xruns = |at: f64| {
            let jumps = [10e9, 10.3e9, 10.6e9].iter().filter(|&&t| at >= t).count();
            (jumps as f64 * 10e6, 0)
        };
        assert_eq!(
            followed((RATE, 256, 0.0), 14.0, 30e6, xruns, |_, _| {}).restarts(),
            0
        );
    }

    #[test]
    fn a_slot_1_stall_past_the_lead_is_not_a_restart_of_the_follower() {
        // Slot 1's callbacks stop for 40 ms, more than the 18 ms lead, then come all at once
        // and are heard that much later: the ring runs dry through no fault of the follower.
        for jump in [40e6, 0.0] {
            let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
            let block = vec![0.25f32; 256];
            let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
            let mut late = Vec::new();
            let mut ran_dry = false;
            drive(
                14.0,
                (RATE, 256, 0.0),
                (RATE, 256),
                |first, at| {
                    if (10e9..10.04e9).contains(&at) {
                        late.push((first, at));
                        return;
                    }
                    let by = if at >= 10e9 { jump } else { 0.0 };
                    for (first, at) in late.drain(..).chain([(first, at)]) {
                        tap.write(&block, &block, first, (at + 30e6 + by) as u64, 0);
                    }
                },
                |first, at| {
                    follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
                    ran_dry |= follower.lead_frames().is_some_and(|lead| lead < 0.0);
                },
            );
            assert!(ran_dry, "{jump}: the stall never ran the ring dry");
            assert_eq!(follower.restarts(), 0, "{jump}");
        }
    }

    #[test]
    fn a_follower_heard_later_and_later_runs_its_ring_dry_by_itself() {
        // Its latency creeps up 1 % of the time, as Bluetooth can, too slowly to break its
        // clock; slot 1 feeds it on time.
        let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
        let block = vec![0.25f32; 256];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        drive(
            5.0,
            (RATE, 256, 0.0),
            (RATE, 256),
            |first, at| tap.write(&block, &block, first, (at + 30e6) as u64, 0),
            |first, at| {
                let creep = (at - 1e9).max(0.0) * 0.01;
                follower.render(&mut left, &mut right, first, (at + 12e6 + creep) as u64);
            },
        );
        assert!(follower.restarts() > 0);
    }

    #[test]
    fn the_lead_grows_by_what_slot_1_renders_early() {
        let lead = |latency: f64| {
            let mut least = f64::MAX;
            followed(
                (RATE, 256, 0.0),
                6.0,
                latency,
                |_| (0.0, 0),
                |follower, at| {
                    if at > 3e9 {
                        least = least.min(follower.lead_frames().expect("known"));
                    }
                },
            );
            least
        };
        let (now, early) = (lead(30e6), lead(40e6));
        assert!((early - now - 480.0).abs() <= 256.0, "{now} {early}");
    }

    #[test]
    fn a_muted_follower_is_silent_and_keeps_its_lead() {
        let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
        let block = vec![0.25f32; 256];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        let mut loud_after = 0.0f32;
        drive(
            6.0,
            (RATE, 256, 0.0),
            (RATE, 256),
            |first, at| {
                tap.write(&block, &block, first, (at + 30e6) as u64, 0);
            },
            |first, at| {
                if at > 3e9 {
                    follower.set_gain(false);
                }
                follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
                if at > 3.1e9 {
                    loud_after = loud_after.max(left.iter().fold(0.0, |m, v| m.max(v.abs())));
                    assert!(follower.lead_frames().is_some());
                }
            },
        );
        assert_eq!(loud_after, 0.0);
        assert!(follower.ratio().is_some());
    }

    /// Frames from the call to the last one with music, muted after 3 s of play.
    fn frames_to_silence() -> usize {
        let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
        let block = vec![0.25f32; 256];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        let (mut muted, mut since, mut last_loud) = (false, 0, 0);
        drive(
            4.0,
            (RATE, 256, 0.0),
            (RATE, 256),
            |first, at| tap.write(&block, &block, first, (at + 30e6) as u64, 0),
            |first, at| {
                if at > 3e9 && !muted {
                    follower.set_gain(false);
                    muted = true;
                }
                follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
                for v in &left {
                    if muted {
                        since += 1;
                        if v.abs() > 0.0 {
                            last_loud = since;
                        }
                    }
                }
            },
        );
        last_loud
    }

    #[test]
    fn a_follower_muted_before_it_locks_is_never_heard() {
        for lead_ms in [12.0, 15.0, 18.0] {
            let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
            follower.set_gain(false);
            let block = vec![0.25f32; 256];
            let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
            let mut loudest = 0.0f32;
            drive(
                3.0,
                (RATE, 256, 0.0),
                (RATE, 256),
                |first, at| tap.write(&block, &block, first, (at + 12e6 + lead_ms * 1e6) as u64, 0),
                |first, at| {
                    follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
                    loudest = left.iter().fold(loudest, |m, v| m.max(v.abs()));
                },
            );
            assert!(follower.ratio().is_some(), "locked with {lead_ms} ms");
            assert_eq!(loudest, 0.0, "heard with {lead_ms} ms of lead");
        }
    }

    #[test]
    fn music_off_fades_out_over_20_ms() {
        let frames = frames_to_silence();
        let want = (MUSIC_FADE_SECONDS * f64::from(RATE)) as usize;
        assert!(want >= 960, "{want} frames");
        assert!(frames.abs_diff(want) <= 2, "{frames} frames, not {want}");
    }

    #[test]
    fn the_stats_keep_the_least_lead_until_read() {
        let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
        let stats = FollowStats::default();
        assert_eq!(stats.take().least_lead, None);
        let block = vec![0.25f32; 256];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        let mut least = f64::INFINITY;
        drive(
            3.0,
            (RATE, 256, 0.0),
            (RATE, 256),
            |first, at| tap.write(&block, &block, first, (at + 30e6) as u64, 0),
            |first, at| {
                follower.render(&mut left, &mut right, first, (at + 12e6) as u64);
                stats.note(&follower);
                if at > 2e9 {
                    least = least.min(follower.lead_frames().unwrap());
                }
                if (1.9e9..2e9).contains(&at) {
                    stats.take();
                }
            },
        );
        let reading = stats.take();
        assert_eq!(reading.least_lead, Some(least));
        assert!(!reading.hole);
        assert!(reading.sounding);
        assert_eq!(reading.restarts, 0);
        assert_eq!(stats.take().least_lead, None);
        follower.set_gain(false);
        for _ in 0..100 {
            follower.render(&mut left, &mut right, 0, 0);
        }
        stats.note(&follower);
        assert!(!stats.take().sounding);
    }

    #[test]
    fn a_follower_ahead_of_its_ring_is_a_hole() {
        let (mut tap, mut follower) = follow(config(RATE, 1 << 16));
        let stats = FollowStats::default();
        let block = vec![0.25f32; 256];
        let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
        // Slot 1 heard 5 ms after it renders, the follower 30 ms: the ring is always short.
        drive(
            2.0,
            (RATE, 256, 0.0),
            (RATE, 256),
            |first, at| tap.write(&block, &block, first, (at + 5e6) as u64, 0),
            |first, at| {
                follower.render(&mut left, &mut right, first, (at + 30e6) as u64);
                stats.note(&follower);
            },
        );
        let reading = stats.take();
        assert!(reading.hole);
        assert!(reading.least_lead.unwrap() < 0.0);
    }

    #[test]
    fn plan_output_delay_raises_a_short_slot_to_the_margin() {
        let raised = plan(0, [Need::Frames(2_000.0), Need::Off], true);
        assert_eq!(
            raised,
            DelayPlan {
                frames: 3_000,
                behind: [false; 2]
            }
        );
    }

    #[test]
    fn plan_output_delay_lowers_past_the_hysteresis_only_when_stopped() {
        let needs = [Need::Frames(2_000.0), Need::Off];
        assert_eq!(plan(3_200, needs, true).frames, 3_200);
        assert_eq!(plan(3_300, needs, true).frames, 3_000);
        assert_eq!(plan(3_300, needs, false).frames, 3_300);
        assert_eq!(plan(2_990, needs, false).frames, 3_000);
    }

    #[test]
    fn plan_output_delay_is_zero_with_no_music_slot() {
        assert_eq!(plan(5_000, [Need::Off, Need::Off], true).frames, 0);
    }

    #[test]
    fn plan_output_delay_keeps_the_delay_for_a_slot_not_measured_yet() {
        assert_eq!(plan(5_000, [Need::Unknown, Need::Off], true).frames, 5_000);
        let needs = [Need::Unknown, Need::Frames(8_000.0)];
        assert_eq!(plan(5_000, needs, true).frames, 9_000);
    }

    #[test]
    fn plan_output_delay_puts_behind_a_slot_past_the_most_and_fits_the_other() {
        let needs = [Need::Frames(28_800.0), Need::Frames(960.0)];
        assert_eq!(
            plan(0, needs, true),
            DelayPlan {
                frames: 1_960,
                behind: [true, false]
            }
        );
    }

    #[test]
    fn plan_output_delay_has_no_negative_delay() {
        assert_eq!(
            plan(0, [Need::Frames(-3_000.0), Need::Off], true).frames,
            MARGIN
        );
    }

    #[test]
    fn a_measured_need_settles_at_a_lead_of_the_margin() {
        // A slot measured with `least_lead` to spare at delay D needs D − least_lead.
        let (d, least_lead) = (5_000.0, 1_500.0);
        let next = plan(5_000, [Need::Frames(d - least_lead), Need::Off], true).frames;
        assert_eq!(next as f64 - (d - least_lead), MARGIN as f64);
    }

    #[test]
    fn first_need_follows_the_reported_latencies() {
        // Slot 2 at 44.1 kHz, 40 ms late with a 441-frame block; slot 1 10 ms late, at 48 kHz.
        let need = first_need(10_000_000, 40_000_000, 441, 44_100, 0, 48_000);
        let expected = (0.040 + 0.010 - 0.010) * 48_000.0 + 63.0;
        assert!((need - expected).abs() < 0.5, "{need} {expected}");
        let later = first_need(10_000_000, 40_000_000, 441, 44_100, 5_000_000, 48_000);
        assert!((need - later - 240.0).abs() < 0.5, "{later}");
        let earlier = first_need(10_000_000, 40_000_000, 441, 44_100, -5_000_000, 48_000);
        assert!((earlier - need - 240.0).abs() < 0.5, "{earlier}");
    }

    fn heard(sample: usize) -> u64 {
        (sample as f64 * 1e9 / f64::from(RATE) + 10e6).round() as u64
    }

    /// Slot 1 plays its own sample numbers, so Slip at a ratio of 1 plays which sample it is.
    fn played_through_a_hole(offset: usize) -> Vec<f32> {
        let (mut tap, mut follower) = follow(FollowConfig {
            source_rate: RATE,
            own_rate: RATE,
            max_block: BLOCK,
            ring_frames: 1 << 14,
            delay_nanos: (offset as f64 * 1e9 / f64::from(RATE)).round() as i64,
            mode: FollowMode::Slip,
        });
        let mut written = 0;
        let mut out = Vec::new();
        let (mut left, mut right) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
        for callback in 0..400 {
            while written < (callback + 4) * BLOCK {
                let block: Vec<f32> = (written..written + BLOCK).map(|n| n as f32).collect();
                if written != 100 * BLOCK {
                    tap.write(&block, &block, written as i64, heard(written), 0);
                }
                written += BLOCK;
            }
            let first = callback * BLOCK;
            follower.render(&mut left, &mut right, first as i64, heard(first));
            out.extend_from_slice(&left);
        }
        out
    }

    #[test]
    fn a_hole_that_ends_a_block_is_not_played_through() {
        for offset in 0..BLOCK + 8 {
            let out = played_through_a_hole(offset);
            for (n, &value) in out.iter().enumerate() {
                let due = n as f64 - offset as f64;
                // Silence, a fade (smaller) or the sample due; never one from past the hole.
                let fine = value == 0.0 || f64::from(value) <= due + 2.0;
                assert!(fine, "offset {offset}: {n} played {value}");
            }
            let last = out.len() - 1;
            assert!(
                (f64::from(out[last]) - (last - offset) as f64).abs() <= 2.0,
                "offset {offset}"
            );
        }
    }
}
