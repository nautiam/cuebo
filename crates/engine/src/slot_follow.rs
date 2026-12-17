//! Slot 1's music played on another device. Slot 1's callback copies what it plays into a ring,
//! with its sample count and when it is heard, and the other device's callback resamples it to
//! its own clock. Not yet called by the engine.

use std::collections::VecDeque;

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    Slip, WindowFunction,
};

use crate::timemap::{Anchor, Smoother};

/// Blocks of slot 1 the ring keeps marks for.
const MARKS: usize = 1024;
/// A timestamp this far off its line is a jump (an xrun), not jitter. Smaller than an LTC
/// slot's: the smoother would take seconds to walk off a step, and the pitch with it.
const CLOCK_JUMP_NANOS: f64 = 5e6;
/// Past this the follower fades out and starts again where it should be: pulling the pitch
/// for seconds would be heard. Settled, the error is a sample or two; while pulling in, tens.
const JUMP_SECONDS: f64 = 0.005;
const FADE_SECONDS: f64 = 0.005;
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

/// One block of slot 1: its first output sample and when that sample is heard.
#[derive(Clone, Copy, Debug)]
struct Mark {
    first: i64,
    frames: usize,
    heard_at: u64,
}

/// Slot 1's half.
pub struct FollowTap {
    frames: HeapProd<[f32; 2]>,
    marks: HeapProd<Mark>,
}

impl FollowTap {
    /// One block as slot 1 plays it. Never allocates; a block that does not fit is skipped
    /// whole, and the follower sees a hole.
    pub fn write(&mut self, left: &[f32], right: &[f32], first: i64, heard_at: u64) {
        let frames = left.len().min(right.len());
        if frames == 0 || self.frames.vacant_len() < frames || self.marks.is_full() {
            return;
        }
        for (l, r) in left.iter().zip(right) {
            let _ = self.frames.try_push([*l, *r]);
        }
        let _ = self.marks.try_push(Mark {
            first,
            frames,
            heard_at,
        });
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
    let (marks, marks_out) = HeapRb::new(MARKS).split();
    let fade = (FADE_SECONDS * f64::from(own_rate)).max(1.0);
    let follower = Follower {
        frames: frames_out,
        marks: marks_out,
        runs: VecDeque::with_capacity(MARKS),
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
        gain: 0.0,
        lock: None,
        learned: None,
        coast: None,
        input: vec![vec![0.0; input_max]; 2],
        output: vec![vec![0.0; max_block]; 2],
        last_error: 0.0,
    };
    (FollowTap { frames, marks }, follower)
}

const SINC_LEN: usize = 128;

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
        let source_broke = self.take_marks();
        let own_broke = self.own.update(first, heard_at);
        if !self.source.known() || frames == 0 {
            return;
        }
        let at = self.own.smoother.nanos_at(first) as f64 - self.delay_nanos;
        let wanted = self.source.smoother.exact_position_at(at.max(0.0) as u64);
        let broke = source_broke || own_broke;
        match &mut self.lock {
            Some(lock) => {
                self.last_error = wanted - lock.position;
                if broke || self.last_error.abs() > self.jump_frames {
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
    }

    /// After a jump the loop opens wide again to pull in on the new line; the ratio stays.
    fn forget_phase(&mut self) {
        self.coast = None;
        if let Some((_, played)) = &mut self.learned {
            *played = 0;
        }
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

    fn take_marks(&mut self) -> bool {
        let mut broke = false;
        while let Some(mark) = self.marks.try_pop() {
            broke |= self.source.update(mark.first, mark.heard_at);
            match self.runs.back_mut() {
                Some(run) if run.first + run.frames as i64 == mark.first => {
                    run.frames += mark.frames
                }
                _ => {
                    // Room for as many runs as marks: past that the oldest goes, so the deque
                    // never grows.
                    if self.runs.len() == MARKS {
                        let left = self.front().map_or(0, |(_, left)| left);
                        self.frames.skip(left);
                        self.take(left);
                    }
                    self.runs.push_back(mark);
                }
            }
        }
        broke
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
            FollowMode::Async => (SINC_LEN / 2 - 1) as f64,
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
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;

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
                    tap.write(&block, &block, written as i64, heard(written));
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
