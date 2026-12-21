//! Follows timecode coming in from LTC, MTC or Art-Net: locks onto it, smooths its jitter,
//! rides out short dropouts and tells a real jump from a stray value. Pure: time is passed in.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use timecode::{wrap_frame, FrameRate};

pub const LOCK_FRAMES: i64 = 4;
pub const FIT_SAMPLES: usize = 16;
pub const DEFAULT_FREEWHEEL_FRAMES: u32 = 10;
pub const MAX_FREEWHEEL_FRAMES: u32 = 250;

/// Largest error, in frames, of a sample against the one before while locking.
const LOCK_TOLERANCE: f64 = 0.5;
/// Larger than this, a sample is stray; two in a row that agree are a jump.
const JUMP_FRAMES: f64 = 1.0;
const STILL_FRAMES: f64 = 2.0;
/// The next sample is late once this many usual intervals have passed.
const DUE_INTERVALS: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SampleKind {
    Running,
    Locate,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimecodeSample {
    /// When this frame started, input latency already removed.
    pub at: Instant,
    /// Frames since midnight at `rate`.
    pub frame: u64,
    pub rate: FrameRate,
    pub kind: SampleKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChaseConfig {
    pub freewheel_frames: u32,
    pub offset_frames: i32,
}

impl Default for ChaseConfig {
    fn default() -> Self {
        ChaseConfig {
            freewheel_frames: DEFAULT_FREEWHEEL_FRAMES,
            offset_frames: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChaseState {
    NoSignal,
    Locking,
    Locked {
        rate: FrameRate,
    },
    Freewheel {
        rate: FrameRate,
    },
    /// `frame` has the input offset added.
    Stopped {
        rate: FrameRate,
        frame: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputProblem {
    InputDevice,
    PortInUse,
}

/// An LTC, MTC or Art-Net input, polled by the Control thread.
pub trait TimecodeSource: Send {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>);
    fn problem(&self) -> Option<InputProblem>;
    /// The input device it reads, for a source that can lose one.
    fn input_device(&self) -> Option<String> {
        None
    }
    /// The input device open now, under its name in the list; None while it is gone.
    fn opened_device(&self) -> Option<String> {
        None
    }
    /// Opens its device again, under the name it is listed as now; false if it still will not open.
    fn reopen(&mut self, _device: &str) -> bool {
        false
    }
}

pub struct Chaser {
    config: ChaseConfig,
    mode: Mode,
    /// The last running sample's frame and rate, and when that frame first came.
    still: Option<(u64, FrameRate, Instant)>,
    jumped: bool,
    /// How long after its frame began each recent sample came in.
    lags: VecDeque<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    at: Instant,
    /// Unwrapped across midnight relative to the points before it.
    frame: i64,
}

enum Mode {
    Idle,
    Locking { rate: FrameRate, points: Vec<Point> },
    Following(Segment),
    Stopped { rate: FrameRate, frame: u64 },
}

enum Timing {
    OnTime,
    Late,
    Gone,
}

struct Segment {
    rate: FrameRate,
    origin: Instant,
    /// Seconds since `origin`, and frame.
    points: VecDeque<(f64, i64)>,
    intervals: VecDeque<f64>,
    last_at: Instant,
    /// A stray sample, kept to see whether the next one agrees with it.
    stray: Option<(Point, FrameRate)>,
}

fn fps(rate: FrameRate) -> f64 {
    let (num, den) = rate.exact();
    num as f64 / den as f64
}

fn seconds(from: Instant, to: Instant) -> f64 {
    if to >= from {
        (to - from).as_secs_f64()
    } else {
        -(from - to).as_secs_f64()
    }
}

/// The representation of `frame` nearest to `expected`, so midnight is not a jump.
fn unwrap_near(frame: u64, expected: f64, rate: FrameRate) -> i64 {
    let day = rate.frames_per_day() as f64;
    let turns = ((expected - frame as f64) / day).round();
    frame as i64 + (turns * day) as i64
}

/// `next` continues `prev`, advancing as the clock says it should.
fn follows(prev: Point, next: &TimecodeSample, rate: FrameRate) -> Option<Point> {
    let elapsed = seconds(prev.at, next.at);
    let expected = prev.frame as f64 + elapsed * fps(rate);
    let frame = unwrap_near(next.frame, expected, rate);
    let ok =
        elapsed > 0.0 && frame > prev.frame && (frame as f64 - expected).abs() <= LOCK_TOLERANCE;
    ok.then_some(Point { at: next.at, frame })
}

impl Segment {
    fn new(rate: FrameRate, points: &[Point]) -> Self {
        let origin = points[0].at;
        let mut segment = Segment {
            rate,
            origin,
            points: VecDeque::with_capacity(FIT_SAMPLES + 1),
            intervals: VecDeque::with_capacity(FIT_SAMPLES),
            last_at: origin,
            stray: None,
        };
        segment.points.push_back((0.0, points[0].frame));
        for &point in &points[1..] {
            segment.add(point);
        }
        segment
    }

    fn add(&mut self, point: Point) {
        self.intervals.push_back(seconds(self.last_at, point.at));
        if self.intervals.len() >= FIT_SAMPLES {
            self.intervals.pop_front();
        }
        self.points
            .push_back((seconds(self.origin, point.at), point.frame));
        if self.points.len() > FIT_SAMPLES {
            self.points.pop_front();
        }
        self.last_at = point.at;
    }

    /// The fit keeps the slope at the nominal rate: a sender's clock is off by ppm, far less
    /// than the jitter a free slope would pick up from 16 samples.
    fn predict(&self, now: Instant) -> f64 {
        let fps = fps(self.rate);
        let base = self
            .points
            .iter()
            .map(|&(t, frame)| frame as f64 - fps * t)
            .sum::<f64>()
            / self.points.len() as f64;
        base + fps * seconds(self.origin, now)
    }

    fn interval(&self) -> f64 {
        let mut sorted: Vec<f64> = self.intervals.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        sorted[(sorted.len() - 1) / 2]
    }

    fn due(&self) -> f64 {
        DUE_INTERVALS * self.interval()
    }

    /// `lag`: how long after its frame began a sample may come in.
    fn timing(&self, now: Instant, freewheel_frames: u32, lag: f64) -> Timing {
        let late = seconds(self.last_at, now) - self.due() - lag;
        if late <= 0.0 {
            Timing::OnTime
        } else if late <= freewheel_frames as f64 / fps(self.rate) {
            Timing::Late
        } else {
            Timing::Gone
        }
    }
}

impl Chaser {
    pub fn new(config: ChaseConfig) -> Self {
        Chaser {
            config: clamp(config),
            mode: Mode::Idle,
            still: None,
            jumped: false,
            lags: VecDeque::with_capacity(FIT_SAMPLES + 1),
        }
    }

    pub fn config(&self) -> ChaseConfig {
        self.config
    }

    pub fn set_config(&mut self, config: ChaseConfig) {
        self.config = clamp(config);
    }

    /// A sample taken in the moment its frame began.
    pub fn push(&mut self, sample: TimecodeSample) {
        self.push_received(sample, sample.at);
    }

    /// `received`: when it was taken in. An LTC frame is read only once it has ended, a frame
    /// or more after it began: the next one is waited for that much longer.
    pub fn push_received(&mut self, sample: TimecodeSample, received: Instant) {
        self.lags.push_back(seconds(sample.at, received));
        if self.lags.len() > FIT_SAMPLES {
            self.lags.pop_front();
        }
        self.expire(sample.at);
        let rate = sample.rate;
        if sample.kind != SampleKind::Running {
            self.still = None;
            self.mode = Mode::Stopped {
                rate,
                frame: sample.frame,
            };
            return;
        }

        match self.still {
            Some((frame, still_rate, since)) if frame == sample.frame && still_rate == rate => {
                if seconds(since, sample.at) * fps(rate) >= STILL_FRAMES - 1e-9 {
                    self.mode = Mode::Stopped { rate, frame };
                }
                // A repeated frame says nothing about speed.
                return;
            }
            _ => self.still = Some((sample.frame, rate, sample.at)),
        }

        let point = Point {
            at: sample.at,
            frame: sample.frame as i64,
        };
        self.mode = match std::mem::replace(&mut self.mode, Mode::Idle) {
            Mode::Idle | Mode::Stopped { .. } => Mode::Locking {
                rate,
                points: vec![point],
            },
            Mode::Locking {
                rate: locking_rate,
                mut points,
            } => {
                let next = if locking_rate == rate {
                    follows(*points.last().unwrap(), &sample, rate)
                } else {
                    None
                };
                match next {
                    Some(next) => {
                        points.push(next);
                        let gap = next.frame - points[points.len() - 2].frame;
                        if next.frame - points[0].frame + gap >= LOCK_FRAMES {
                            Mode::Following(Segment::new(rate, &points))
                        } else {
                            Mode::Locking { rate, points }
                        }
                    }
                    None => Mode::Locking {
                        rate,
                        points: vec![point],
                    },
                }
            }
            Mode::Following(mut segment) => {
                self.follow(&mut segment, &sample, point);
                Mode::Following(segment)
            }
        };
    }

    fn follow(&mut self, segment: &mut Segment, sample: &TimecodeSample, point: Point) {
        if sample.at < segment.last_at {
            return;
        }
        if sample.rate == segment.rate {
            let expected = segment.predict(sample.at);
            let frame = unwrap_near(sample.frame, expected, segment.rate);
            if (frame as f64 - expected).abs() <= JUMP_FRAMES {
                segment.add(Point {
                    at: sample.at,
                    frame,
                });
                segment.stray = None;
                return;
            }
        }
        let agreed = segment
            .stray
            .filter(|&(_, rate)| rate == sample.rate)
            .and_then(|(stray, rate)| follows(stray, sample, rate).map(|next| (stray, next)));
        match agreed {
            Some((stray, next)) => {
                *segment = Segment::new(sample.rate, &[stray, next]);
                self.jumped = true;
            }
            None => segment.stray = Some((point, sample.rate)),
        }
    }

    /// Drops what time alone has ended: a lock whose signal is gone, a lock attempt gone quiet.
    fn expire(&mut self, now: Instant) {
        let gone = match &self.mode {
            Mode::Following(segment) => {
                matches!(
                    segment.timing(now, self.config.freewheel_frames, self.lag()),
                    Timing::Gone
                )
            }
            Mode::Locking { rate, points } => {
                let last = points[points.len() - 1];
                let interval = match points.len() {
                    1 => 2.0 / fps(*rate),
                    n => seconds(points[n - 2].at, last.at),
                };
                seconds(last.at, now) > DUE_INTERVALS * interval + self.lag()
            }
            Mode::Idle | Mode::Stopped { .. } => false,
        };
        if gone {
            self.mode = Mode::Idle;
            self.still = None;
        }
    }

    /// The most recent samples were held back by: a device block and the poll vary it.
    fn lag(&self) -> f64 {
        self.lags.iter().copied().fold(0.0, f64::max)
    }

    pub fn state_at(&mut self, now: Instant) -> ChaseState {
        self.expire(now);
        match &self.mode {
            Mode::Idle => ChaseState::NoSignal,
            Mode::Locking { .. } => ChaseState::Locking,
            Mode::Following(segment) => {
                match segment.timing(now, self.config.freewheel_frames, self.lag()) {
                    Timing::OnTime => ChaseState::Locked { rate: segment.rate },
                    Timing::Late => ChaseState::Freewheel { rate: segment.rate },
                    Timing::Gone => ChaseState::NoSignal,
                }
            }
            &Mode::Stopped { rate, frame } => ChaseState::Stopped {
                rate,
                frame: wrap_frame(frame as i64 + self.config.offset_frames as i64, rate),
            },
        }
    }

    pub fn position_at(&self, now: Instant) -> Option<f64> {
        self.position_ahead(now, Duration::ZERO)
    }

    /// Where the timecode will be `ahead` of `now`, while it is still followed at `now`.
    pub fn position_ahead(&self, now: Instant, ahead: Duration) -> Option<f64> {
        let Mode::Following(segment) = &self.mode else {
            return None;
        };
        if matches!(
            segment.timing(now, self.config.freewheel_frames, self.lag()),
            Timing::Gone
        ) {
            return None;
        }
        let day = segment.rate.frames_per_day() as f64;
        Some((segment.predict(now + ahead) + self.config.offset_frames as f64).rem_euclid(day))
    }

    pub fn take_jump(&mut self) -> bool {
        std::mem::take(&mut self.jumped)
    }
}

fn clamp(config: ChaseConfig) -> ChaseConfig {
    ChaseConfig {
        freewheel_frames: config.freewheel_frames.min(MAX_FREEWHEEL_FRAMES),
        ..config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use timecode::FrameRate;

    fn frame_secs(rate: FrameRate) -> f64 {
        let (num, den) = rate.exact();
        den as f64 / num as f64
    }

    fn at(t0: Instant, seconds: f64) -> Instant {
        t0 + Duration::from_secs_f64(seconds)
    }

    fn running(t0: Instant, seconds: f64, frame: u64, rate: FrameRate) -> TimecodeSample {
        TimecodeSample {
            at: at(t0, seconds),
            frame,
            rate,
            kind: SampleKind::Running,
        }
    }

    fn chaser(freewheel_frames: u32) -> Chaser {
        Chaser::new(ChaseConfig {
            freewheel_frames,
            ..ChaseConfig::default()
        })
    }

    /// Feeds one sample per frame, frames `from..from + count` starting at `start` seconds.
    fn feed(c: &mut Chaser, t0: Instant, start: f64, from: u64, count: u64, rate: FrameRate) {
        let dur = frame_secs(rate);
        for i in 0..count {
            c.push(running(t0, start + i as f64 * dur, from + i, rate));
        }
    }

    struct Lcg(u64);

    impl Lcg {
        /// Uniform in -1..1.
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        }
    }

    #[test]
    fn a_locked_signal_is_predicted_past_the_freewheel() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let mut c = chaser(10);
        feed(&mut c, t0, 0.0, 1000, 8, rate);
        let now = at(t0, 7.0 * frame_secs(rate));
        let ahead = c.position_ahead(now, Duration::from_secs(1)).unwrap();
        assert!((ahead - 1032.0).abs() < 0.01, "{ahead}");
        let gone = at(t0, 7.0 * frame_secs(rate) + 2.0);
        assert_eq!(c.position_ahead(gone, Duration::from_secs(1)), None);
    }

    #[test]
    fn locks_after_four_frames_and_not_before() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let mut c = chaser(10);
        assert_eq!(c.state_at(t0), ChaseState::NoSignal);
        assert_eq!(c.position_at(t0), None);

        for i in 0..3 {
            c.push(running(t0, i as f64 * dur, 1000 + i, rate));
            let now = at(t0, i as f64 * dur);
            assert_eq!(c.state_at(now), ChaseState::Locking, "sample {i}");
            assert_eq!(c.position_at(now), None);
        }
        c.push(running(t0, 3.0 * dur, 1003, rate));
        let now = at(t0, 3.0 * dur);
        assert_eq!(c.state_at(now), ChaseState::Locked { rate });
        let pos = c.position_at(now).unwrap();
        assert!((pos - 1003.0).abs() < 1e-6, "{pos}");
        assert!(!c.take_jump());
    }

    #[test]
    fn mtc_locks_after_two_quarter_frame_cycles() {
        // Each assembled MTC time arrives two frames after the last.
        let t0 = Instant::now();
        let rate = FrameRate::F30;
        let dur = frame_secs(rate);
        let mut c = chaser(10);
        c.push(running(t0, 0.0, 500, rate));
        assert_eq!(c.state_at(t0), ChaseState::Locking);
        c.push(running(t0, 2.0 * dur, 502, rate));
        assert_eq!(c.state_at(at(t0, 2.0 * dur)), ChaseState::Locked { rate });
    }

    #[test]
    fn a_stutter_while_locking_starts_the_count_again() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let mut c = chaser(10);
        feed(&mut c, t0, 0.0, 100, 3, rate);
        // Frame 103 is late by most of a frame: the count restarts from it.
        c.push(running(t0, 3.8 * dur, 103, rate));
        feed(&mut c, t0, 4.8 * dur, 104, 2, rate);
        assert_eq!(c.state_at(at(t0, 5.8 * dur)), ChaseState::Locking);
        c.push(running(t0, 6.8 * dur, 106, rate));
        assert_eq!(c.state_at(at(t0, 6.8 * dur)), ChaseState::Locked { rate });
    }

    #[test]
    fn jittery_artnet_is_followed_within_a_tenth_of_a_frame() {
        for (rate, seed) in [
            (FrameRate::F25, 1),
            (FrameRate::F30, 2),
            (FrameRate::F2997Df, 3),
        ] {
            let t0 = Instant::now();
            let dur = frame_secs(rate);
            let mut jitter = Lcg(seed);
            let mut c = chaser(10);
            let start = 90_000;
            let mut worst: f64 = 0.0;
            for i in 0..500u64 {
                let true_time = 1.0 + i as f64 * dur;
                c.push(running(
                    t0,
                    true_time + jitter.next() * 0.005,
                    start + i,
                    rate,
                ));
                if i < 20 {
                    continue;
                }
                // Between this sample and the next, where the truth is known exactly.
                for k in 0..4 {
                    let t = true_time + k as f64 * dur / 4.0;
                    let expected = (start + i) as f64 + k as f64 / 4.0;
                    assert_eq!(c.state_at(at(t0, t)), ChaseState::Locked { rate });
                    let got = c.position_at(at(t0, t)).unwrap();
                    worst = worst.max((got - expected).abs());
                }
            }
            assert!(worst < 0.1, "{rate:?}: worst {worst} frames");
            assert!(!c.take_jump());
        }
    }

    #[test]
    fn mtc_in_bursts_is_followed_within_a_tenth_of_a_frame() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let mut delay = Lcg(9);
        let mut c = chaser(10);
        let start = 45_000;
        let mut worst: f64 = 0.0;
        // Quarter frames come four at a time, once per frame, a little late; an assembled time
        // is complete every second burst, already moved on by the two frames it took.
        for burst in (1..400u64).filter(|b| b % 2 == 0) {
            let complete = burst as f64 * dur;
            let late = (delay.next() + 1.0) * 0.001;
            c.push(running(t0, complete + late, start + burst, rate));
            if burst < 20 {
                continue;
            }
            for k in 0..8 {
                let t = complete + k as f64 * dur / 4.0;
                let expected = (start + burst) as f64 + k as f64 / 4.0;
                let got = c.position_at(at(t0, t)).unwrap();
                worst = worst.max((got - expected).abs());
            }
        }
        assert!(worst < 0.1, "worst {worst} frames");
    }

    #[test]
    fn a_lost_signal_freewheels_then_stops() {
        for freewheel in [0, 10, 250] {
            let t0 = Instant::now();
            let rate = FrameRate::F25;
            let dur = frame_secs(rate);
            let mut c = chaser(freewheel);
            feed(&mut c, t0, 0.0, 2_000, 50, rate);
            let last = 49.0 * dur;
            let last_frame = 2_049.0;

            // Half a frame of grace after the next frame was due.
            let now = at(t0, last + 1.4 * dur);
            assert_eq!(c.state_at(now), ChaseState::Locked { rate }, "{freewheel}");

            let end = 1.5 + freewheel as f64;
            if freewheel > 0 {
                let now = at(t0, last + (end - 0.1) * dur);
                assert_eq!(
                    c.state_at(now),
                    ChaseState::Freewheel { rate },
                    "{freewheel}"
                );
                let pos = c.position_at(now).unwrap();
                assert!((pos - (last_frame + end - 0.1)).abs() < 0.01, "{pos}");
            }

            for later in [end + 0.1, end + 100.0] {
                let now = at(t0, last + later * dur);
                assert_eq!(c.state_at(now), ChaseState::NoSignal, "{freewheel}");
                assert_eq!(c.position_at(now), None);
            }
            // Gone means gone: the next samples have to lock again.
            feed(&mut c, t0, last + 400.0 * dur, 3_000, 2, rate);
            assert_eq!(c.state_at(at(t0, last + 401.0 * dur)), ChaseState::Locking);
        }
    }

    #[test]
    fn a_short_dropout_continues_without_a_jump() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let mut c = chaser(10);
        feed(&mut c, t0, 0.0, 0, 30, rate);
        assert_eq!(
            c.state_at(at(t0, 33.0 * dur)),
            ChaseState::Freewheel { rate }
        );
        // Frames 30..35 never arrive.
        feed(&mut c, t0, 35.0 * dur, 35, 10, rate);
        let now = at(t0, 44.0 * dur);
        assert_eq!(c.state_at(now), ChaseState::Locked { rate });
        assert!(!c.take_jump());
        assert!((c.position_at(now).unwrap() - 44.0).abs() < 0.01);
    }

    #[test]
    fn one_stray_sample_is_ignored_and_two_are_a_jump() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let mut c = chaser(10);
        feed(&mut c, t0, 0.0, 1_000, 30, rate);

        c.push(running(t0, 30.0 * dur, 5_000, rate));
        feed(&mut c, t0, 31.0 * dur, 1_031, 5, rate);
        let now = at(t0, 35.0 * dur);
        assert_eq!(c.state_at(now), ChaseState::Locked { rate });
        assert!(!c.take_jump());
        assert!((c.position_at(now).unwrap() - 1_035.0).abs() < 0.01);

        c.push(running(t0, 36.0 * dur, 9_000, rate));
        assert!(!c.take_jump());
        assert!((c.position_at(at(t0, 36.0 * dur)).unwrap() - 1_036.0).abs() < 0.01);
        c.push(running(t0, 37.0 * dur, 9_001, rate));
        let now = at(t0, 37.0 * dur);
        assert_eq!(c.state_at(now), ChaseState::Locked { rate });
        assert!(c.take_jump());
        assert!(!c.take_jump(), "reading clears it");
        assert!((c.position_at(now).unwrap() - 9_001.0).abs() < 0.01);
    }

    #[test]
    fn a_source_standing_still_stops_without_freewheel() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let mut c = chaser(10);
        feed(&mut c, t0, 0.0, 700, 30, rate);
        // Paused: the same frame keeps coming.
        c.push(running(t0, 30.0 * dur, 729, rate));
        c.push(running(t0, 31.0 * dur, 729, rate));
        let stopped = ChaseState::Stopped { rate, frame: 729 };
        assert_eq!(c.state_at(at(t0, 31.0 * dur)), stopped);
        assert_eq!(c.position_at(at(t0, 31.0 * dur)), None);
        assert_eq!(c.state_at(at(t0, 100.0)), stopped);

        // Running again needs a new lock.
        feed(&mut c, t0, 40.0 * dur, 730, 3, rate);
        assert_eq!(c.state_at(at(t0, 42.0 * dur)), ChaseState::Locking);
        feed(&mut c, t0, 43.0 * dur, 733, 1, rate);
        assert_eq!(c.state_at(at(t0, 43.0 * dur)), ChaseState::Locked { rate });
    }

    #[test]
    fn locate_and_stopped_samples_stop_at_once() {
        for kind in [SampleKind::Locate, SampleKind::Stopped] {
            let t0 = Instant::now();
            let rate = FrameRate::F30;
            let dur = frame_secs(rate);
            let mut c = chaser(10);
            feed(&mut c, t0, 0.0, 100, 30, rate);
            c.push(TimecodeSample {
                at: at(t0, 30.0 * dur),
                frame: 54_000,
                rate,
                kind,
            });
            let state = c.state_at(at(t0, 30.0 * dur));
            assert_eq!(
                state,
                ChaseState::Stopped {
                    rate,
                    frame: 54_000
                },
                "{kind:?}"
            );
            assert_eq!(c.state_at(at(t0, 60.0)), state, "{kind:?}: no freewheel");
        }
    }

    #[test]
    fn a_new_rate_mid_stream_is_a_jump() {
        let t0 = Instant::now();
        let mut c = chaser(10);
        let (old, new) = (FrameRate::F25, FrameRate::F30);
        feed(&mut c, t0, 0.0, 10, 10, old);
        let start = 10.0 * frame_secs(old);
        feed(&mut c, t0, start, 20, 1, new);
        assert_eq!(c.state_at(at(t0, start)), ChaseState::Locked { rate: old });
        assert!(!c.take_jump());
        feed(&mut c, t0, start + frame_secs(new), 21, 1, new);
        let now = at(t0, start + frame_secs(new));
        assert_eq!(c.state_at(now), ChaseState::Locked { rate: new });
        assert!(c.take_jump());
        assert!((c.position_at(now).unwrap() - 21.0).abs() < 0.01);
    }

    #[test]
    fn the_input_offset_is_added_and_midnight_wraps() {
        let t0 = Instant::now();
        let rate = FrameRate::F25;
        let dur = frame_secs(rate);
        let day = rate.frames_per_day();
        for offset in [-3i32, 3] {
            let mut c = Chaser::new(ChaseConfig {
                offset_frames: offset,
                ..ChaseConfig::default()
            });
            // 23:59:59:15 onwards, across midnight.
            feed(&mut c, t0, 0.0, day - 10, 10, rate);
            feed(&mut c, t0, 10.0 * dur, 0, 10, rate);
            let now = at(t0, 19.0 * dur);
            assert_eq!(c.state_at(now), ChaseState::Locked { rate });
            assert!(!c.take_jump(), "offset {offset}: midnight is not a jump");
            let expected = (9 + offset as i64).rem_euclid(day as i64) as f64;
            let pos = c.position_at(now).unwrap();
            assert!((pos - expected).abs() < 0.01, "offset {offset}: {pos}");
        }

        let mut c = Chaser::new(ChaseConfig {
            offset_frames: -3,
            ..ChaseConfig::default()
        });
        feed(&mut c, t0, 0.0, 0, 10, rate);
        let pos = c.position_at(t0).unwrap();
        assert!((pos - (day - 3) as f64).abs() < 0.01, "{pos}");
        c.push(TimecodeSample {
            at: at(t0, 10.0 * dur),
            frame: 1,
            rate,
            kind: SampleKind::Locate,
        });
        assert_eq!(
            c.state_at(at(t0, 10.0 * dur)),
            ChaseState::Stopped {
                rate,
                frame: day - 2
            }
        );
    }

    #[test]
    fn freewheel_is_capped() {
        let c = chaser(10_000);
        assert_eq!(c.config().freewheel_frames, MAX_FREEWHEEL_FRAMES);
        assert_eq!(ChaseConfig::default().freewheel_frames, 10);
    }
}
