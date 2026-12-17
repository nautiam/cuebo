//! Finds LTC recorded in audio: which channels carry it, at which rate, and which timecode the
//! first sample would have. Pure: the caller decodes the file.

use std::collections::BTreeMap;

use crate::ltc::decode::{DecodedFrame, LtcDecoder};
use crate::{sample_at_frame, wrap_frame, FrameRate, Timecode};

pub const MAX_SCAN_CHANNELS: u16 = 8;
pub const LOCK_FRAMES: u64 = 25;
pub const MAX_RUNS: usize = 256;
pub const MAX_JUMPS: usize = 8;
/// About 5.5 hours at 30 fps.
const MAX_FRAMES_PER_CHANNEL: usize = 600_000;
/// ±0.02 % around a nominal rate counts as that rate.
const RATE_TOLERANCE_PARTS: i128 = 5_000;

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelLtc {
    pub channel: u16,
    pub runs: Vec<LtcRun>,
    pub truncated: bool,
    pub rate: MeasuredRate,
    /// Measured on the longest run, even when `rate` is `Known`.
    pub fps_milli: u32,
    pub frames: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LtcRun {
    /// First sample of the run's first frame.
    pub start_sample: u64,
    /// `end_sample` of the run's last frame.
    pub end_sample: u64,
    pub first: Timecode,
    pub drop_frame: bool,
    pub frames: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeasuredRate {
    Known(FrameRate),
    Other { fps_milli: u32, drop_frame: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct OffsetSuggestion {
    /// Timecode at sample 0 of the file, wrapped at 24 hours.
    pub offset_frames: u64,
    /// File frame boundary minus Cuebo frame boundary.
    pub phase_samples: i32,
    pub consistent: bool,
    pub jumps: Vec<u64>,
}

/// Enough to tell from frame to frame whether a channel has locked; `finish` groups exactly.
#[derive(Default)]
struct Streak {
    last: Option<DecodedFrame>,
    first_gap: u64,
    frames: u64,
}

impl Streak {
    fn push(&mut self, frame: DecodedFrame) {
        let continues = self.last.is_some_and(|last| {
            let gap = frame.end_sample - last.end_sample;
            let close = self.frames < 2 || 2 * gap <= 3 * self.first_gap;
            close
                && [24, 25, 30].iter().any(|&nominal| {
                    next_label(last.timecode, nominal, last.drop_frame) == frame.timecode
                })
        });
        if continues {
            if self.frames == 1 {
                self.first_gap = frame.end_sample - self.last.map_or(0, |last| last.end_sample);
            }
            self.frames += 1;
        } else {
            self.frames = 1;
        }
        self.last = Some(frame);
    }
}

struct Channel {
    decoder: LtcDecoder,
    samples: Vec<f32>,
    frames: Vec<DecodedFrame>,
    truncated: bool,
    streak: Streak,
    locked: bool,
}

pub struct LtcScanner {
    sample_rate: u32,
    width: usize,
    channels: Vec<Channel>,
    /// The start of an interleaved frame that the last block cut off.
    partial: Vec<f32>,
}

impl LtcScanner {
    /// Past `MAX_SCAN_CHANNELS`, channels are not scanned.
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        let scanned = channels.min(MAX_SCAN_CHANNELS);
        LtcScanner {
            sample_rate,
            width: usize::from(channels.max(1)),
            channels: (0..scanned)
                .map(|_| Channel {
                    decoder: LtcDecoder::new(sample_rate),
                    samples: Vec::new(),
                    frames: Vec::new(),
                    truncated: false,
                    streak: Streak::default(),
                    locked: false,
                })
                .collect(),
            partial: Vec::new(),
        }
    }

    pub fn push_interleaved(&mut self, block: &[f32]) {
        let mut rest = block;
        if !self.partial.is_empty() {
            let wanted = (self.width - self.partial.len()).min(rest.len());
            self.partial.extend_from_slice(&rest[..wanted]);
            rest = &rest[wanted..];
            if self.partial.len() < self.width {
                return;
            }
            let whole = std::mem::take(&mut self.partial);
            self.push_whole(&whole);
        }
        let whole = rest.len() / self.width * self.width;
        self.push_whole(&rest[..whole]);
        self.partial.extend_from_slice(&rest[whole..]);
    }

    fn push_whole(&mut self, block: &[f32]) {
        let width = self.width;
        for (index, channel) in self.channels.iter_mut().enumerate() {
            channel.samples.clear();
            channel
                .samples
                .extend(block.iter().skip(index).step_by(width).copied());
            for frame in channel.decoder.push(&channel.samples) {
                channel.streak.push(frame);
                channel.locked |= channel.streak.frames >= LOCK_FRAMES;
                if channel.frames.len() < MAX_FRAMES_PER_CHANNEL {
                    channel.frames.push(frame);
                } else {
                    channel.truncated = true;
                }
            }
        }
    }

    pub fn locked(&self) -> bool {
        self.channels.iter().any(|channel| channel.locked)
    }

    /// Locked channels only, in channel order.
    pub fn finish(self) -> Vec<ChannelLtc> {
        let sample_rate = self.sample_rate;
        self.channels
            .into_iter()
            .enumerate()
            .filter_map(|(index, channel)| {
                channel_ltc(
                    index as u16,
                    &channel.frames,
                    channel.truncated,
                    sample_rate,
                )
            })
            .collect()
    }
}

/// A run before its start is known: that needs the measured rate.
struct Group {
    first: DecodedFrame,
    last_end: u64,
    frames: u64,
}

fn channel_ltc(
    channel: u16,
    frames: &[DecodedFrame],
    truncated: bool,
    sample_rate: u32,
) -> Option<ChannelLtc> {
    // A stray label from noise must not decide the rate, so each nominal groups the frames and
    // the one that keeps the most frames in the fewest runs wins.
    let (groups, truncated) = [24, 25, 30]
        .into_iter()
        .map(|nominal| group_frames(frames, nominal, truncated))
        .max_by_key(|(groups, _)| {
            let kept: u64 = groups.iter().map(|group| group.frames).sum();
            (kept, std::cmp::Reverse(groups.len()))
        })?;

    let longest = groups.iter().max_by_key(|group| group.frames)?;
    let span = u64::max(longest.last_end - longest.first.end_sample, 1);
    let counted = longest.frames - 1;
    let fps_milli = ((2 * u128::from(counted) * u128::from(sample_rate) * 1000 + u128::from(span))
        / (2 * u128::from(span))) as u32;
    let rate = match_rate(
        counted,
        span,
        sample_rate,
        longest.first.drop_frame,
        fps_milli,
    );

    let runs: Vec<LtcRun> = groups
        .iter()
        .map(|group| LtcRun {
            start_sample: start_of(group.first.end_sample, sample_rate, fps_milli),
            end_sample: group.last_end,
            first: group.first.timecode,
            drop_frame: group.first.drop_frame,
            frames: group.frames,
        })
        .collect();
    Some(ChannelLtc {
        channel,
        frames: runs.iter().map(|run| run.frames).sum(),
        runs,
        truncated,
        rate,
        fps_milli,
    })
}

fn group_frames(frames: &[DecodedFrame], nominal: u8, mut truncated: bool) -> (Vec<Group>, bool) {
    let mut groups: Vec<Group> = Vec::new();
    let mut current: Option<(Group, Gaps)> = None;
    let mut previous: Option<DecodedFrame> = None;
    for &frame in frames {
        let joined = match (current.as_mut(), previous) {
            (Some((group, gaps)), Some(last)) => {
                let gap = frame.end_sample - last.end_sample;
                let near = gaps.allows(gap);
                if near && next_label(last.timecode, nominal, last.drop_frame) == frame.timecode {
                    gaps.add(gap);
                    group.last_end = frame.end_sample;
                    group.frames += 1;
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if !joined {
            if let Some((group, _)) = current.take() {
                keep(group, &mut groups, &mut truncated);
            }
            current = Some((
                Group {
                    first: frame,
                    last_end: frame.end_sample,
                    frames: 1,
                },
                Gaps::default(),
            ));
        }
        previous = Some(frame);
    }
    if let Some((group, _)) = current.take() {
        keep(group, &mut groups, &mut truncated);
    }
    (groups, truncated)
}

/// Runs too short to be LTC are noise; past `MAX_RUNS` the rest is dropped.
fn keep(group: Group, groups: &mut Vec<Group>, truncated: &mut bool) {
    if group.frames < LOCK_FRAMES {
        return;
    }
    if groups.len() < MAX_RUNS {
        groups.push(group);
    } else {
        *truncated = true;
    }
}

/// Distinct frame spacings of a run and how often each was seen, for its median.
#[derive(Default)]
struct Gaps {
    counts: BTreeMap<u64, u64>,
    total: u64,
    first: u64,
}

impl Gaps {
    fn add(&mut self, gap: u64) {
        if self.total == 0 {
            self.first = gap;
        }
        *self.counts.entry(gap).or_default() += 1;
        self.total += 1;
    }

    /// Spacing to compare with: the first one until the run has three frames, then the median.
    fn reference(&self) -> Option<u64> {
        if self.total == 0 {
            return None;
        }
        if self.total < 2 {
            return Some(self.first);
        }
        let middle = (self.total - 1) / 2;
        let mut seen = 0;
        for (&gap, &count) in &self.counts {
            seen += count;
            if seen > middle {
                return Some(gap);
            }
        }
        None
    }

    fn allows(&self, gap: u64) -> bool {
        self.reference()
            .is_none_or(|reference| 2 * gap <= 3 * reference)
    }
}

/// `counted` frame intervals over `span` samples, as one of the rates Cuebo runs at if close enough.
pub fn match_rate(
    counted: u64,
    span: u64,
    sample_rate: u32,
    drop_frame: bool,
    fps_milli: u32,
) -> MeasuredRate {
    let measured = i128::from(counted) * i128::from(sample_rate);
    let known = FrameRate::ALL.into_iter().find(|&rate| {
        let flag_fits = match rate {
            FrameRate::F2997Df => drop_frame,
            FrameRate::F30 => !drop_frame,
            FrameRate::F24 | FrameRate::F25 => true,
        };
        let (num, den) = rate.exact();
        // |counted × sr / span − num / den| within 0.02 % of num / den.
        let difference = (measured * i128::from(den) - i128::from(num) * i128::from(span)).abs();
        flag_fits && difference * RATE_TOLERANCE_PARTS <= i128::from(num) * i128::from(span)
    });
    match known {
        Some(rate) => MeasuredRate::Known(rate),
        None => MeasuredRate::Other {
            fps_milli,
            drop_frame,
        },
    }
}

fn start_of(end_sample: u64, sample_rate: u32, fps_milli: u32) -> u64 {
    let fps_milli = i128::from(fps_milli.max(1));
    let scaled = i128::from(end_sample) * fps_milli - i128::from(sample_rate) * 1000;
    ((2 * scaled + fps_milli).div_euclid(2 * fps_milli)).max(0) as u64
}

/// The label that follows `tc`; drop-frame skips frames 0 and 1 of minutes not divisible by 10.
fn next_label(tc: Timecode, nominal: u8, drop_frame: bool) -> Timecode {
    let mut next = tc;
    next.frames += 1;
    if next.frames >= nominal {
        next.frames = 0;
        next.seconds += 1;
        if next.seconds >= 60 {
            next.seconds = 0;
            next.minutes += 1;
            if next.minutes >= 60 {
                next.minutes = 0;
                next.hours = (next.hours + 1) % 24;
            }
            if drop_frame && !next.minutes.is_multiple_of(10) {
                next.frames = 2;
            }
        }
    }
    next
}

fn offset_of(run: &LtcRun, sample_rate: u32, rate: FrameRate) -> Option<(u64, i32)> {
    let n = run.first.to_frame_number(rate).ok()?;
    let (num, den) = rate.exact();
    let scale = i128::from(den) * i128::from(sample_rate);
    let s = i128::from(run.start_sample);
    // The Cuebo frame boundary nearest the run's start.
    let idx = (2 * s * i128::from(num) + scale).div_euclid(2 * scale) as i64;
    let offset = wrap_frame(n as i64 - idx, rate);
    let phase = run.start_sample as i64 - sample_at_frame(idx, sample_rate, rate);
    Some((offset, phase as i32))
}

pub fn suggest_offset(ltc: &ChannelLtc, sample_rate: u32, rate: FrameRate) -> OffsetSuggestion {
    let mut runs = ltc.runs.iter();
    let Some((offset_frames, phase_samples)) = runs
        .next()
        .and_then(|run| offset_of(run, sample_rate, rate))
    else {
        return OffsetSuggestion {
            offset_frames: 0,
            phase_samples: 0,
            consistent: false,
            jumps: Vec::new(),
        };
    };
    let mut suggestion = OffsetSuggestion {
        offset_frames,
        phase_samples,
        consistent: true,
        jumps: Vec::new(),
    };
    let (num, den) = rate.exact();
    let frame_len = i128::from(den) * i128::from(sample_rate);
    for run in runs {
        // Where the first run says this one should start; comparing offsets instead would see a
        // jump wherever the phase is near half a frame and the decoder one sample off.
        let in_place = run.first.to_frame_number(rate).is_ok_and(|n| {
            let frames = wrap_frame(n as i64 - offset_frames as i64, rate);
            let expected =
                sample_at_frame(frames as i64, sample_rate, rate) + i64::from(phase_samples);
            let off = i128::from(run.start_sample as i64 - expected).abs();
            2 * off * i128::from(num) <= frame_len
        });
        if !in_place {
            suggestion.consistent = false;
            if suggestion.jumps.len() < MAX_JUMPS {
                suggestion.jumps.push(run.start_sample);
            }
        }
    }
    suggestion
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ltc::{dbfs_to_amplitude, render_ltc};

    // Odd, so that interleaved frames are cut across calls.
    const BLOCK: usize = 4099;

    fn ltc(
        seconds: f64,
        from_frame: u64,
        sr: u32,
        rate: FrameRate,
        first_sample: i64,
        dbfs: f32,
    ) -> Vec<f32> {
        let mut out = vec![0.0; (seconds * f64::from(sr)).round() as usize];
        render_ltc(
            &mut out,
            first_sample,
            from_frame,
            sr,
            rate,
            dbfs_to_amplitude(dbfs),
        );
        out
    }

    fn interleave(channels: &[Vec<f32>]) -> Vec<f32> {
        let len = channels.iter().map(Vec::len).max().unwrap_or(0);
        let mut out = Vec::with_capacity(len * channels.len());
        for i in 0..len {
            for channel in channels {
                out.push(channel.get(i).copied().unwrap_or(0.0));
            }
        }
        out
    }

    fn scan(samples: &[f32], sr: u32, channels: u16) -> Vec<ChannelLtc> {
        let mut scanner = LtcScanner::new(sr, channels);
        for block in samples.chunks(BLOCK) {
            scanner.push_interleaved(block);
        }
        scanner.finish()
    }

    fn only(found: Vec<ChannelLtc>) -> ChannelLtc {
        assert_eq!(found.len(), 1, "{found:?}");
        found.into_iter().next().unwrap()
    }

    fn frame(text: &str, rate: FrameRate) -> u64 {
        Timecode::parse(text, rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap()
    }

    fn silence(seconds: f64, sr: u32) -> Vec<f32> {
        vec![0.0; (seconds * f64::from(sr)).round() as usize]
    }

    fn noise(seed: u64, n: usize, dbfs: f32) -> Vec<f32> {
        let amplitude = dbfs_to_amplitude(dbfs);
        let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (0..n)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                ((state >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * amplitude
            })
            .collect()
    }

    fn sine(hz: f32, n: usize, sr: u32, amplitude: f32) -> Vec<f32> {
        (0..n)
            .map(|i| (i as f32 * hz * std::f32::consts::TAU / sr as f32).sin() * amplitude)
            .collect()
    }

    fn mono(samples: &[f32], sr: u32) -> ChannelLtc {
        only(scan(samples, sr, 1))
    }

    fn offset(found: &ChannelLtc, sr: u32, rate: FrameRate) -> OffsetSuggestion {
        suggest_offset(found, sr, rate)
    }

    #[test]
    fn every_supported_rate_and_sample_rate_is_measured_exactly() {
        for rate in FrameRate::ALL {
            for sr in [44_100, 48_000, 96_000] {
                let origin = frame("01:00:00:00", rate);
                let found = mono(&ltc(10.0, origin, sr, rate, 0, -18.0), sr);
                let case = format!("{rate:?} at {sr}");
                assert_eq!(found.rate, MeasuredRate::Known(rate), "{case}");
                assert_eq!(found.runs.len(), 1, "{case}");
                let suggestion = offset(&found, sr, rate);
                assert_eq!(suggestion.offset_frames, origin, "{case}");
                assert!(
                    suggestion.phase_samples.abs() <= 1,
                    "{case}: {suggestion:?}"
                );
                assert!(suggestion.consistent, "{case}");
                let (num, den) = rate.exact();
                let exact = num as f64 * 1000.0 / den as f64;
                assert!(
                    (f64::from(found.fps_milli) - exact).abs() <= 1.0,
                    "{case}: {}",
                    found.fps_milli
                );
            }
        }
    }

    #[test]
    fn a_file_starting_mid_frame_reports_its_phase() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let origin = frame("01:00:00:00", rate);
        // A frame is 1920 samples: 957 in, the next boundary is nearer; 963 in, this one is.
        for (into, offset_frames, phase) in [
            (37, origin, -37),
            (957, origin, -957),
            (963, origin + 1, 957),
        ] {
            let found = mono(&ltc(5.0, origin, sr, rate, into, -18.0), sr);
            let suggestion = offset(&found, sr, rate);
            assert_pair_places_the_run(&found, &suggestion, sr, rate);
            assert_eq!(suggestion.offset_frames, offset_frames, "{into}");
            assert!(
                (suggestion.phase_samples - phase).abs() <= 1,
                "{into}: {suggestion:?}"
            );
        }
    }

    /// The offset and phase put the first run's first frame where it was found.
    fn assert_pair_places_the_run(
        found: &ChannelLtc,
        suggestion: &OffsetSuggestion,
        sr: u32,
        rate: FrameRate,
    ) {
        let run = found.runs[0];
        let n = run.first.to_frame_number(rate).unwrap();
        let frames = wrap_frame(n as i64 - suggestion.offset_frames as i64, rate);
        let placed = sample_at_frame(frames as i64, sr, rate) + i64::from(suggestion.phase_samples);
        assert_eq!(placed, run.start_sample as i64, "{suggestion:?}");
    }

    #[test]
    fn exactly_half_a_frame_in_may_round_either_way() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let origin = frame("01:00:00:00", rate);
        let found = mono(&ltc(5.0, origin, sr, rate, 960, -18.0), sr);
        let suggestion = offset(&found, sr, rate);
        assert_pair_places_the_run(&found, &suggestion, sr, rate);
        assert!(
            [origin, origin + 1].contains(&suggestion.offset_frames),
            "{suggestion:?}"
        );
        assert!(suggestion.phase_samples.abs() <= 961, "{suggestion:?}");
        assert!(suggestion.consistent);
    }

    #[test]
    fn leading_silence_is_extrapolated_back_to_sample_zero() {
        let (sr, rate) = (48_000, FrameRate::F25);
        // 3.48 s is 87 whole frames; 3.5 s would sit exactly between two boundaries.
        let mut samples = silence(3.48, sr);
        samples.extend(ltc(5.0, frame("01:00:00:00", rate), sr, rate, 0, -18.0));
        let found = mono(&samples, sr);
        let suggestion = offset(&found, sr, rate);
        assert_eq!(suggestion.offset_frames, frame("01:00:00:00", rate) - 87);
        assert!(suggestion.phase_samples.abs() <= 1, "{suggestion:?}");
        let start = found.runs[0].start_sample as i64;
        let first = found.runs[0].first.to_frame_number(rate).unwrap() - frame("01:00:00:00", rate);
        assert!(
            (start - 167_040 - first as i64 * 1920).abs() <= 1,
            "{start}"
        );
    }

    #[test]
    fn inverted_polarity_gives_the_same_result() {
        let (sr, rate) = (48_000, FrameRate::F2997Df);
        let samples = ltc(5.0, frame("10:00:00;00", rate), sr, rate, 123, -18.0);
        let inverted: Vec<f32> = samples.iter().map(|s| -s).collect();
        let (plain, flipped) = (mono(&samples, sr), mono(&inverted, sr));
        assert_eq!(plain.rate, flipped.rate);
        assert_eq!(plain.runs.len(), flipped.runs.len());
        assert_eq!(
            offset(&plain, sr, rate).offset_frames,
            offset(&flipped, sr, rate).offset_frames
        );
        assert!(
            plain.runs[0]
                .start_sample
                .abs_diff(flipped.runs[0].start_sample)
                <= 1
        );
        assert!(plain.frames.abs_diff(flipped.frames) <= 1);
    }

    #[test]
    fn quiet_ltc_still_locks() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let origin = frame("01:00:00:00", rate);
        let reference = mono(&ltc(10.0, origin, sr, rate, 0, -18.0), sr).frames;
        for dbfs in [-6.0, -18.0, -40.0, -60.0] {
            let found = mono(&ltc(10.0, origin, sr, rate, 0, dbfs), sr);
            assert!(
                found.frames.abs_diff(reference) <= 1,
                "{dbfs}: {}",
                found.frames
            );
            assert_eq!(offset(&found, sr, rate).offset_frames, origin, "{dbfs}");
        }
        let hiss = noise(7, 10 * sr as usize, -80.0);
        let noisy: Vec<f32> = ltc(10.0, origin, sr, rate, 0, -60.0)
            .iter()
            .zip(&hiss)
            .map(|(a, b)| a + b)
            .collect();
        let found = mono(&noisy, sr);
        assert!(found.frames.abs_diff(reference) <= 1, "{}", found.frames);
        assert_eq!(offset(&found, sr, rate).offset_frames, origin);
    }

    #[test]
    fn noise_and_music_never_lock() {
        let sr = 48_000;
        let n = 60 * sr as usize;
        for seed in [1, 2, 3] {
            let samples = noise(seed, n, -20.0);
            let mut scanner = LtcScanner::new(sr, 1);
            scanner.push_interleaved(&samples);
            assert!(!scanner.locked(), "seed {seed}");
            assert!(scanner.finish().is_empty(), "seed {seed}");
        }
        let hiss = noise(9, n, -40.0);
        let music: Vec<f32> = (0..n)
            .map(|i| {
                [110.0f32, 220.0, 330.0]
                    .iter()
                    .map(|hz| (i as f32 * hz * std::f32::consts::TAU / sr as f32).sin() * 0.2)
                    .sum::<f32>()
                    + hiss[i]
            })
            .collect();
        assert!(scan(&music, sr, 1).is_empty());
    }

    #[test]
    fn a_jump_is_reported() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let mut samples = ltc(5.0, frame("01:00:00:00", rate), sr, rate, 0, -18.0);
        samples.extend(ltc(5.0, frame("02:00:00:00", rate), sr, rate, 0, -18.0));
        let found = mono(&samples, sr);
        assert_eq!(found.runs.len(), 2, "{found:?}");
        let suggestion = offset(&found, sr, rate);
        assert!(!suggestion.consistent);
        assert_eq!(suggestion.jumps.len(), 1);
        assert!(
            suggestion.jumps[0].abs_diff(5 * u64::from(sr)) <= 1920,
            "{:?}",
            suggestion.jumps
        );
        assert_eq!(suggestion.offset_frames, frame("01:00:00:00", rate));
    }

    #[test]
    fn a_dropout_that_resumes_in_place_is_consistent() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let mut samples = ltc(11.0, frame("01:00:00:00", rate), sr, rate, 0, -18.0);
        samples[5 * sr as usize..6 * sr as usize].fill(0.0);
        let found = mono(&samples, sr);
        assert_eq!(found.runs.len(), 2, "{found:?}");
        let suggestion = offset(&found, sr, rate);
        assert!(suggestion.consistent, "{suggestion:?}");
        assert!(suggestion.jumps.is_empty());
    }

    #[test]
    fn drop_frame_offsets_cross_minute_marks() {
        let (sr, rate) = (48_000, FrameRate::F2997Df);
        for start in ["00:00:59;20", "00:09:59;20"] {
            let origin = frame(start, rate);
            let found = mono(&ltc(10.0, origin, sr, rate, 0, -18.0), sr);
            assert_eq!(found.rate, MeasuredRate::Known(rate), "{start}");
            assert_eq!(found.runs.len(), 1, "{start}: {found:?}");
            assert!(found.runs[0].drop_frame);
            assert_eq!(offset(&found, sr, rate).offset_frames, origin, "{start}");
        }
    }

    #[test]
    fn offsets_wrap_at_midnight() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let mut samples = silence(3.0, sr);
        samples.extend(ltc(5.0, frame("23:59:58:00", rate), sr, rate, 0, -18.0));
        let found = mono(&samples, sr);
        assert_eq!(found.runs.len(), 1, "{found:?}");
        assert_eq!(
            offset(&found, sr, rate).offset_frames,
            wrap_frame(frame("23:59:58:00", rate) as i64 - 75, rate)
        );
    }

    #[test]
    fn unsupported_rates_are_reported_not_guessed() {
        // Rendered for 48048 Hz and read as 48000: the rate runs 1000/1001 slow.
        for (rate, expected) in [(FrameRate::F24, 23_976), (FrameRate::F30, 29_970)] {
            let samples = ltc(10.0, frame("01:00:00:00", rate), 48_048, rate, 0, -18.0);
            let found = mono(&samples, 48_000);
            match found.rate {
                MeasuredRate::Other {
                    fps_milli,
                    drop_frame,
                } => {
                    assert!(fps_milli.abs_diff(expected) <= 1, "{rate:?}: {fps_milli}");
                    assert!(!drop_frame);
                }
                other => panic!("{rate:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn only_the_ltc_channel_locks() {
        let (sr, rate) = (48_000, FrameRate::F30);
        let n = 5 * sr as usize;
        let samples = interleave(&[
            sine(440.0, n, sr, 0.3),
            noise(4, n, -20.0),
            ltc(5.0, frame("01:00:00:00", rate), sr, rate, 0, -18.0),
            vec![0.0; n],
        ]);
        let found = scan(&samples, sr, 4);
        assert_eq!(found.iter().map(|f| f.channel).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn channels_past_the_eighth_are_not_scanned() {
        let (sr, rate) = (48_000, FrameRate::F25);
        let n = 3 * sr as usize;
        let code = ltc(3.0, frame("01:00:00:00", rate), sr, rate, 0, -18.0);
        for (on, expected) in [(7usize, vec![7u16]), (9, vec![])] {
            let mut channels = vec![vec![0.0; n]; 10];
            channels[on] = code.clone();
            let found = scan(&interleave(&channels), sr, 10);
            assert_eq!(
                found.iter().map(|f| f.channel).collect::<Vec<_>>(),
                expected,
                "{on}"
            );
        }
    }

    #[test]
    fn a_stray_frame_label_does_not_set_the_frame_count() {
        let sr = 48_000;
        let mut burst = ltc(
            0.1,
            frame("00:00:00:26", FrameRate::F30),
            sr,
            FrameRate::F30,
            0,
            -18.0,
        );
        burst.extend(silence(0.5, sr));
        let stray: Vec<u8> = LtcDecoder::new(sr)
            .push(&burst)
            .into_iter()
            .map(|decoded| decoded.timecode.frames)
            .collect();
        assert!(stray.iter().any(|&label| label >= 25), "{stray:?}");
        for rate in [FrameRate::F24, FrameRate::F25] {
            let mut samples = burst.clone();
            samples.extend(ltc(10.0, frame("01:00:00:00", rate), sr, rate, 0, -18.0));
            let found = scan(&samples, sr, 1);
            assert_eq!(found.len(), 1, "{rate:?}: {found:?}");
            let found = &found[0];
            assert_eq!(found.rate, MeasuredRate::Known(rate), "{rate:?}");
            assert_eq!(found.runs.len(), 1, "{rate:?}: {:?}", found.runs);
            assert!(!found.truncated, "{rate:?}");
        }
    }

    #[test]
    fn labels_follow_drop_frame_rules() {
        let tc = |text: &str| Timecode::parse(text, FrameRate::F30).unwrap();
        assert_eq!(next_label(tc("00:00:59:29"), 30, true), tc("00:01:00:02"));
        assert_eq!(next_label(tc("00:09:59:29"), 30, true), tc("00:10:00:00"));
        assert_eq!(next_label(tc("23:59:59:24"), 25, false), tc("00:00:00:00"));
        assert_eq!(next_label(tc("00:00:00:23"), 24, false), tc("00:00:01:00"));
    }
}
