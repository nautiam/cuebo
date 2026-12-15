//! Analysis of the audio captured back from the output: is the LTC intact, and does the
//! music stay locked to it?

use timecode::ltc::LtcDecoder;
use timecode::FrameRate;

use crate::report::{stats, Loopback};

/// A click channel sample above this level is part of a click.
const CLICK_THRESHOLD: f32 = 0.1;

pub struct LoopbackAnalyzer {
    decoder: LtcDecoder,
    rate: FrameRate,
    measure_click: bool,
    samples_seen: u64,
    frames_decoded: u64,
    frame_errors: u64,
    previous_frame_number: Option<u64>,
    /// Stream index of every decoded frame boundary, in order.
    frame_ends: Vec<u64>,
    /// A click only counts as a new onset after this much quiet.
    quiet_needed: u64,
    quiet_run: u64,
    /// Click onsets still waiting for a frame boundary at or after them.
    pending_onsets: Vec<u64>,
    click_offsets: Vec<f64>,
    /// A click further than this from every frame boundary has no LTC to be measured against.
    half_frame_samples: f64,
    clicks_detected: u64,
    clicks_unmatched: u64,
}

impl LoopbackAnalyzer {
    pub fn new(sample_rate: u32, rate: FrameRate, measure_click: bool) -> Self {
        LoopbackAnalyzer {
            decoder: LtcDecoder::new(sample_rate),
            rate,
            measure_click,
            samples_seen: 0,
            frames_decoded: 0,
            frame_errors: 0,
            previous_frame_number: None,
            frame_ends: Vec::new(),
            quiet_needed: sample_rate as u64 / 2,
            quiet_run: 0,
            pending_onsets: Vec::new(),
            click_offsets: Vec::new(),
            half_frame_samples: {
                let (frames, seconds) = rate.exact();
                sample_rate as f64 * seconds as f64 / frames as f64 / 2.0
            },
            clicks_detected: 0,
            clicks_unmatched: 0,
        }
    }

    /// Feeds one block of the captured LTC channel and, sample for sample, the click channel.
    pub fn push(&mut self, ltc: &[f32], click: &[f32]) {
        let day = self.rate.frames_per_day();
        for frame in self.decoder.push(ltc) {
            self.frames_decoded += 1;
            match frame.timecode.to_frame_number(self.rate) {
                Ok(number) => {
                    if self
                        .previous_frame_number
                        .is_some_and(|p| (p + 1) % day != number)
                    {
                        self.frame_errors += 1;
                    }
                    self.previous_frame_number = Some(number);
                }
                Err(_) => self.frame_errors += 1,
            }
            self.frame_ends.push(frame.end_sample);
        }

        if self.measure_click {
            for (i, sample) in click.iter().enumerate() {
                if sample.abs() > CLICK_THRESHOLD {
                    if self.quiet_run >= self.quiet_needed {
                        self.pending_onsets.push(self.samples_seen + i as u64);
                        self.clicks_detected += 1;
                    }
                    self.quiet_run = 0;
                } else {
                    self.quiet_run += 1;
                }
            }
            self.resolve_onsets(false);
        }
        self.samples_seen += ltc.len() as u64;
    }

    /// LTC frames decoded so far.
    pub fn frames_decoded(&self) -> u64 {
        self.frames_decoded
    }

    /// Clicks heard so far on the click channel.
    pub fn clicks_detected(&self) -> u64 {
        self.clicks_detected
    }

    /// Matches each waiting click onset with the nearest frame boundary. An onset is only
    /// matched once a boundary at or after it is known, unless `flush` forces it.
    fn resolve_onsets(&mut self, flush: bool) {
        let Some(&latest_end) = self.frame_ends.last() else {
            return;
        };
        let frame_ends = &self.frame_ends;
        let click_offsets = &mut self.click_offsets;
        let clicks_unmatched = &mut self.clicks_unmatched;
        let half_frame = self.half_frame_samples;
        self.pending_onsets.retain(|&onset| {
            if latest_end < onset && !flush {
                return true;
            }
            let after = frame_ends.partition_point(|&end| end < onset);
            let nearest = [after.checked_sub(1), Some(after)]
                .into_iter()
                .flatten()
                .filter_map(|i| frame_ends.get(i))
                .map(|&end| onset as f64 - end as f64)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()));
            match nearest {
                Some(offset) if offset.abs() <= half_frame => click_offsets.push(offset),
                _ => *clicks_unmatched += 1,
            }
            false
        });
    }

    pub fn finish(
        mut self,
        device: String,
        ltc_channel: u16,
        click_channel: Option<u16>,
    ) -> Loopback {
        self.resolve_onsets(true);
        // Still waiting means no frame was ever decoded.
        self.clicks_unmatched += self.pending_onsets.len() as u64;
        let frame_lengths: Vec<f64> = self
            .frame_ends
            .windows(2)
            .map(|pair| (pair[1] - pair[0]) as f64)
            .collect();
        Loopback {
            device,
            ltc_channel,
            click_channel,
            frames_decoded: self.frames_decoded,
            frame_errors: self.frame_errors,
            frame_length_samples: stats(&frame_lengths),
            click_to_frame_offset_samples: (self.measure_click && !self.click_offsets.is_empty())
                .then(|| stats(&self.click_offsets)),
            clicks_unmatched: self.clicks_unmatched,
            capture_overruns: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{ClickTrack, Music};
    use timecode::ltc::render_ltc;
    use timecode::FrameRate;

    const SR: u32 = 48_000;
    const ORIGIN: u64 = 108_000; // 01:00:00:00 at 30 fps

    /// `seconds` of LTC and click as a device would hand them back: delayed by `latency` samples,
    /// with the click delayed a further `click_skew` samples.
    fn captured(seconds: usize, latency: usize, click_skew: usize) -> (Vec<f32>, Vec<f32>) {
        let n = SR as usize * seconds;
        let mut ltc = vec![0.0; n];
        render_ltc(&mut ltc, 0, ORIGIN, SR, FrameRate::F30, 0.125);
        let (mut click, mut unused) = (vec![0.0; n], vec![0.0; n]);
        ClickTrack { sample_rate: SR }.fill(0, &mut click, &mut unused);

        let mut ltc_in = vec![0.0; latency];
        ltc_in.extend(ltc);
        let mut click_in = vec![0.0; latency + click_skew];
        click_in.extend(click);
        click_in.truncate(ltc_in.len());
        (ltc_in, click_in)
    }

    fn analyze(ltc: &[f32], click: &[f32]) -> Loopback {
        let mut analyzer = LoopbackAnalyzer::new(SR, FrameRate::F30, true);
        for (l, c) in ltc.chunks(512).zip(click.chunks(512)) {
            analyzer.push(l, c);
        }
        analyzer.finish("in".into(), 1, Some(2))
    }

    #[test]
    fn clean_capture_has_no_errors_and_zero_click_offset() {
        let (ltc, click) = captured(5, 1_234, 0);
        let result = analyze(&ltc, &click);
        assert!(result.frames_decoded >= 145, "{}", result.frames_decoded);
        assert_eq!(result.frame_errors, 0);
        assert_eq!(result.frame_length_samples.min, 1_600.0);
        assert_eq!(result.frame_length_samples.max, 1_600.0);
        let offset = result.click_to_frame_offset_samples.unwrap();
        assert_eq!((offset.min, offset.max), (0.0, 0.0));
        assert_eq!((result.ltc_channel, result.click_channel), (1, Some(2)));
    }

    #[test]
    fn constant_click_skew_is_reported_as_a_constant_offset() {
        let (ltc, click) = captured(5, 1_234, 3);
        let offset = analyze(&ltc, &click).click_to_frame_offset_samples.unwrap();
        assert_eq!((offset.min, offset.max), (3.0, 3.0));
    }

    #[test]
    fn click_slightly_ahead_of_the_frame_boundary_is_a_small_negative_offset() {
        // LTC delayed 2 samples more than the click.
        let (mut ltc, click) = captured(5, 1_234, 0);
        ltc.splice(0..0, [0.0, 0.0]);
        ltc.truncate(click.len());
        let offset = analyze(&ltc, &click).click_to_frame_offset_samples.unwrap();
        assert_eq!((offset.min, offset.max), (-2.0, -2.0));
    }

    #[test]
    fn dropped_input_samples_show_up_as_frame_errors() {
        let (mut ltc, mut click) = captured(5, 1_234, 0);
        ltc.drain(100_000..105_000);
        click.drain(100_000..105_000);
        assert!(analyze(&ltc, &click).frame_errors >= 1);
    }

    #[test]
    fn silence_decodes_nothing() {
        let result = analyze(&vec![0.0; SR as usize], &vec![0.0; SR as usize]);
        assert_eq!(result.frames_decoded, 0);
        assert!(result.click_to_frame_offset_samples.is_none());
    }

    #[test]
    fn click_is_not_measured_when_disabled() {
        let (ltc, click) = captured(3, 0, 0);
        let mut analyzer = LoopbackAnalyzer::new(SR, FrameRate::F30, false);
        analyzer.push(&ltc, &click);
        let result = analyzer.finish("in".into(), 1, None);
        assert!(result.frames_decoded > 0);
        assert!(result.click_to_frame_offset_samples.is_none());
        assert_eq!(result.click_channel, None);
    }

    #[test]
    fn a_click_that_arrives_before_any_ltc_is_left_out_of_the_offset() {
        // Capture runs for 0.6 s before the output starts, so the first click counts as an
        // onset although no frame boundary has been decoded near it yet.
        let (ltc, click) = captured(5, 28_800, 0);
        let result = analyze(&ltc, &click);
        assert_eq!(result.frame_errors, 0);
        let offset = result.click_to_frame_offset_samples.unwrap();
        assert_eq!((offset.min, offset.max), (0.0, 0.0));
        assert_eq!(result.clicks_unmatched, 1);
    }

    #[test]
    fn progress_can_be_read_while_capturing() {
        let (ltc, click) = captured(3, 1_234, 0);
        let mut analyzer = LoopbackAnalyzer::new(SR, FrameRate::F30, true);
        assert_eq!(
            (analyzer.frames_decoded(), analyzer.clicks_detected()),
            (0, 0)
        );
        analyzer.push(&ltc, &click);
        assert!(
            analyzer.frames_decoded() >= 85,
            "{}",
            analyzer.frames_decoded()
        );
        assert_eq!(analyzer.clicks_detected(), 2);
    }
}
