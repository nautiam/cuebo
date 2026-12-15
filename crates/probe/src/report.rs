//! The JSON report the probe writes, and the rules that turn it into a verdict.

use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
pub struct Report {
    pub tool_version: String,
    pub os: String,
    pub arch: String,
    pub host: String,
    pub device: String,
    pub device_channels: u16,
    pub sample_rate: u32,
    /// Sample format the output stream was opened with, e.g. `f32` or `i16`.
    pub sample_format: String,
    pub buffer_frames_min: u32,
    pub buffer_frames_max: u32,
    pub channel_map: Vec<String>,
    pub fps: String,
    pub start: String,
    pub seconds_requested: u32,
    pub frames_rendered: u64,
    pub callbacks: u64,
    /// Time between consecutive output callbacks, by the monotonic clock.
    pub callback_interval_ms: Stats,
    /// Every error the audio backend reported while the streams were running.
    pub stream_errors: Vec<String>,
    /// Things the backend said that do not make the run invalid, e.g. real-time priority refused.
    pub notes: Vec<String>,
    /// Output underruns the audio backend itself reported.
    pub underruns: u64,
    /// Output callbacks that came later than a full device buffer lasts. WASAPI never reports
    /// underruns, so there this is the only sign that the output ran dry. `null` when the
    /// buffer is a single period long, where callback timing cannot show an empty buffer.
    pub suspected_underruns: Option<u64>,
    pub loopback: Option<Loopback>,
    pub verdict: Verdict,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Stats {
    pub min: f64,
    pub mean: f64,
    pub p99: f64,
    pub max: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Loopback {
    pub device: String,
    pub ltc_channel: u16,
    pub click_channel: Option<u16>,
    pub frames_decoded: u64,
    pub frame_errors: u64,
    /// Distance between consecutive decoded frame boundaries.
    pub frame_length_samples: Stats,
    /// Where each click landed relative to the nearest LTC frame boundary.
    pub click_to_frame_offset_samples: Option<Stats>,
    /// Clicks with no decoded frame boundary within half a frame, left out of the offset.
    /// One at the very start is normal: capture begins before the first LTC frame is decoded.
    pub clicks_unmatched: u64,
    /// Times the backend said captured audio was lost on the loopback input.
    pub capture_overruns: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Verdict {
    pub pass: bool,
    pub reasons: Vec<String>,
}

impl Report {
    /// The report as the JSON text written to the `--report` file.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("cannot turn the report into JSON: {e}"))
    }
}

impl Verdict {
    /// The one-line summary printed at the end of a run.
    pub fn line(&self) -> String {
        let word = if self.pass { "PASS" } else { "FAIL" };
        if self.reasons.is_empty() {
            format!("verdict: {word}")
        } else {
            format!("verdict: {word} ({})", self.reasons.join("; "))
        }
    }
}

/// The music must stay within this many samples of the same spot relative to the LTC (+/-1 sample).
const MAX_CLICK_OFFSET_SPREAD: f64 = 2.0;

/// Minimum, mean, 99th percentile (nearest rank) and maximum. All zero for an empty slice.
pub fn stats(values: &[f64]) -> Stats {
    if values.is_empty() {
        return Stats {
            min: 0.0,
            mean: 0.0,
            p99: 0.0,
            max: 0.0,
        };
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = ((sorted.len() as f64 * 0.99).ceil() as usize).clamp(1, sorted.len());
    Stats {
        min: sorted[0],
        mean: sorted.iter().sum::<f64>() / sorted.len() as f64,
        p99: sorted[rank - 1],
        max: sorted[sorted.len() - 1],
    }
}

/// Host name of the one backend that never reports output underruns itself.
const HOST_WITHOUT_UNDERRUN_REPORTS: &str = "WASAPI";
/// Frames the LTC decoder may miss at the two ends of a run without it meaning anything.
const LTC_FRAMES_ALLOWED_MISSING: u64 = 5;
/// A decoded frame may be this many samples off its nominal length: edge detection on a
/// captured signal is good to one sample.
const FRAME_LENGTH_TOLERANCE: f64 = 1.0;

/// Counts the times between output callbacks that were longer than the audio a full device
/// buffer holds: by then the device had nothing left to play.
///
/// This only works where the device keeps more than it asks for per callback (WASAPI: each
/// callback refills the whole buffer, the first one from empty). Where every callback asks for
/// the same amount the buffer is one period long and the answer is `None`. The first interval
/// is left out: it spans the moment the stream is started.
pub fn count_long_gaps(
    intervals_ms: &[f64],
    buffer_frames_min: u32,
    buffer_frames_max: u32,
    sample_rate: u32,
) -> Option<u64> {
    if buffer_frames_min >= buffer_frames_max || sample_rate == 0 {
        return None;
    }
    let buffer_ms = buffer_frames_max as f64 * 1_000.0 / sample_rate as f64;
    let long = intervals_ms.iter().skip(1).filter(|gap| **gap > buffer_ms);
    Some(long.count() as u64)
}

/// Applies the phase 0 pass criteria from the design to a finished run.
pub fn judge(report: &Report) -> Verdict {
    let mut failures = Vec::new();
    let mut remarks = Vec::new();

    if report.underruns > 0 {
        failures.push(format!("{} underruns", report.underruns));
    }
    let host_is_silent_on_underruns = report.host == HOST_WITHOUT_UNDERRUN_REPORTS;
    match report.suspected_underruns {
        Some(0) => {}
        Some(count) => {
            let text =
                format!("{count} output gaps longer than the device buffer (suspected underruns)");
            if host_is_silent_on_underruns {
                failures.push(text);
            } else {
                remarks.push(text);
            }
        }
        None if host_is_silent_on_underruns => remarks.push(
            "output underruns cannot be detected on this device without loopback".to_string(),
        ),
        None => {}
    }
    if !report.stream_errors.is_empty() {
        failures.push(format!("{} stream errors", report.stream_errors.len()));
    }
    let frames_requested = report.seconds_requested as u64 * report.sample_rate as u64;
    if report.frames_rendered < frames_requested {
        failures.push(format!(
            "playback stopped early: rendered {} of {} frames",
            report.frames_rendered, frames_requested
        ));
    }

    match &report.loopback {
        Some(loopback) => judge_loopback(report, loopback, &mut failures, &mut remarks),
        None => remarks.push("LTC not verified: no loopback".to_string()),
    }

    let pass = failures.is_empty();
    let mut reasons = failures;
    reasons.append(&mut remarks);
    Verdict { pass, reasons }
}

fn judge_loopback(
    report: &Report,
    loopback: &Loopback,
    failures: &mut Vec<String>,
    remarks: &mut Vec<String>,
) {
    // (frames, seconds) of the timecode rate, e.g. 30000 frames in 1001 seconds.
    let rate = crate::parse_fps(&report.fps).ok().map(|rate| rate.exact());

    if loopback.frames_decoded == 0 {
        failures.push("no LTC decoded from the loopback input".to_string());
    } else if let (Some((frames, seconds)), true) = (rate, report.sample_rate > 0) {
        let samples_per_second = report.sample_rate as u64;
        let expected = report.frames_rendered * frames / (seconds * samples_per_second);
        if loopback.frames_decoded + LTC_FRAMES_ALLOWED_MISSING < expected {
            failures.push(format!(
                "decoded only {} of about {} LTC frames in loopback",
                loopback.frames_decoded, expected
            ));
        }
        // Lengths across a frame error are meaningless; the frame error already fails the run.
        if loopback.frame_errors == 0 && loopback.frames_decoded >= 2 {
            let nominal = (samples_per_second * seconds) as f64 / frames as f64;
            let length = &loopback.frame_length_samples;
            if length.min < nominal.floor() - FRAME_LENGTH_TOLERANCE
                || length.max > nominal.ceil() + FRAME_LENGTH_TOLERANCE
            {
                failures.push(format!(
                    "LTC frame length ranges from {} to {} samples in loopback (nominal {nominal:.1})",
                    length.min, length.max
                ));
            }
        }
    }
    if loopback.frame_errors > 0 {
        failures.push(format!(
            "{} LTC frame errors in loopback",
            loopback.frame_errors
        ));
    }

    match (
        loopback.click_channel,
        &loopback.click_to_frame_offset_samples,
    ) {
        (_, Some(offset)) => {
            let spread = offset.max - offset.min;
            if spread > MAX_CLICK_OFFSET_SPREAD {
                failures.push(format!("music-to-LTC offset varies by {spread} samples"));
            }
        }
        (Some(_), None) if report.fps == "29.97" => {
            remarks.push("music-to-LTC offset not measured at 29.97 drop-frame".to_string());
        }
        (Some(channel), None) => failures.push(format!(
            "no click could be measured against the LTC on loopback input {channel}: \
             check the cable and the input level"
        )),
        (None, None) => {}
    }

    if loopback.clicks_unmatched > 1 {
        remarks.push(format!(
            "{} clicks arrived with no LTC frame nearby",
            loopback.clicks_unmatched
        ));
    }
    if loopback.capture_overruns > 0 {
        remarks.push(format!(
            "{} capture overruns on the loopback input",
            loopback.capture_overruns
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> Report {
        Report {
            tool_version: "0.1.0".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            host: "ALSA".into(),
            device: "Test Device".into(),
            device_channels: 2,
            sample_rate: 48_000,
            buffer_frames_min: 480,
            buffer_frames_max: 480,
            channel_map: vec!["MONO".into(), "LTC".into()],
            fps: "30".into(),
            start: "01:00:00:00".into(),
            seconds_requested: 10,
            frames_rendered: 480_000,
            callbacks: 1_000,
            callback_interval_ms: Stats {
                min: 9.9,
                mean: 10.0,
                p99: 10.2,
                max: 10.4,
            },
            sample_format: "f32".into(),
            stream_errors: vec![],
            notes: vec![],
            underruns: 0,
            suspected_underruns: Some(0),
            loopback: None,
            verdict: Verdict {
                pass: false,
                reasons: vec![],
            },
        }
    }

    fn clean_loopback() -> Loopback {
        Loopback {
            device: "Test Input".into(),
            ltc_channel: 1,
            click_channel: Some(2),
            frames_decoded: 298,
            frame_errors: 0,
            frame_length_samples: Stats {
                min: 1_600.0,
                mean: 1_600.0,
                p99: 1_600.0,
                max: 1_600.0,
            },
            click_to_frame_offset_samples: Some(Stats {
                min: 0.0,
                mean: 0.5,
                p99: 1.0,
                max: 1.0,
            }),
            clicks_unmatched: 0,
            capture_overruns: 0,
        }
    }

    #[test]
    fn stats_of_values() {
        let s = stats(&[1.0, 2.0, 3.0, 4.0]);
        assert_eq!((s.min, s.mean, s.max), (1.0, 2.5, 4.0));
        assert_eq!(s.p99, 4.0);
        let e = stats(&[]);
        assert_eq!((e.min, e.mean, e.p99, e.max), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn passes_without_loopback_but_says_ltc_is_unverified() {
        let v = judge(&sample_report());
        assert!(v.pass);
        assert!(v.reasons.iter().any(|r| r.contains("no loopback")));
    }

    #[test]
    fn fails_on_underruns_stream_errors_or_short_playback() {
        let mut r = sample_report();
        r.underruns = 1;
        assert!(!judge(&r).pass);

        let mut r = sample_report();
        r.stream_errors.push("x".into());
        assert!(!judge(&r).pass);

        let mut r = sample_report();
        r.frames_rendered = 479_999;
        assert!(!judge(&r).pass);
    }

    #[test]
    fn loopback_rules() {
        let mut r = sample_report();
        r.loopback = Some(clean_loopback());
        let v = judge(&r);
        assert!(v.pass);
        assert!(v.reasons.is_empty());

        let mut r = sample_report();
        let mut l = clean_loopback();
        l.frame_errors = 1;
        r.loopback = Some(l);
        assert!(!judge(&r).pass);

        let mut r = sample_report();
        let mut l = clean_loopback();
        l.frames_decoded = 0;
        r.loopback = Some(l);
        assert!(!judge(&r).pass);

        let mut r = sample_report();
        let mut l = clean_loopback();
        l.click_to_frame_offset_samples = Some(Stats {
            min: 10.0,
            mean: 11.0,
            p99: 13.0,
            max: 13.0,
        });
        r.loopback = Some(l);
        assert!(!judge(&r).pass);
    }

    #[test]
    fn report_serializes_to_json() {
        let json = sample_report().to_json().unwrap();
        for key in [
            "\"device_channels\"",
            "\"callback_interval_ms\"",
            "\"underruns\"",
            "\"verdict\"",
            "\"loopback\": null",
        ] {
            assert!(json.contains(key), "{key}");
        }
    }

    #[test]
    fn verdict_line() {
        let pass = Verdict {
            pass: true,
            reasons: vec!["LTC not verified: no loopback".into()],
        };
        assert_eq!(pass.line(), "verdict: PASS (LTC not verified: no loopback)");
        let clean = Verdict {
            pass: true,
            reasons: vec![],
        };
        assert_eq!(clean.line(), "verdict: PASS");
        let fail = Verdict {
            pass: false,
            reasons: vec!["1 underruns".into(), "x".into()],
        };
        assert_eq!(fail.line(), "verdict: FAIL (1 underruns; x)");
    }

    fn with_loopback(change: impl FnOnce(&mut Loopback)) -> Report {
        let mut report = sample_report();
        let mut loopback = clean_loopback();
        change(&mut loopback);
        report.loopback = Some(loopback);
        report
    }

    fn failure(report: &Report) -> String {
        let verdict = judge(report);
        assert!(!verdict.pass, "expected FAIL, got {}", verdict.line());
        verdict.reasons.join("; ")
    }

    #[test]
    fn long_gaps_count_only_intervals_longer_than_the_device_buffer() {
        // The device asks for 240 frames at a time out of a 480-frame buffer, which at
        // 48 kHz holds exactly 10 ms of audio.
        let gaps = [5.0, 9.9, 10.0, 10.5, 25.0];
        assert_eq!(count_long_gaps(&gaps, 240, 480, 48_000), Some(2));
        assert_eq!(count_long_gaps(&[], 240, 480, 48_000), Some(0));
    }

    #[test]
    fn the_gap_before_the_stream_really_starts_is_not_an_underrun() {
        assert_eq!(
            count_long_gaps(&[300.0, 5.0, 5.0], 240, 480, 48_000),
            Some(0)
        );
    }

    #[test]
    fn gaps_say_nothing_when_every_callback_asks_for_the_same_amount() {
        // The buffer is then one period long, and a callback that starts a little late is
        // ordinary jitter, not an empty buffer.
        assert_eq!(count_long_gaps(&[5.0, 30.0, 10.7], 512, 512, 48_000), None);
        assert_eq!(count_long_gaps(&[], 0, 0, 48_000), None);
    }

    #[test]
    fn unmeasurable_underruns_are_remarked_only_where_the_host_reports_none_itself() {
        let mut r = sample_report();
        r.host = "WASAPI".into();
        r.suspected_underruns = None;
        let v = judge(&r);
        assert!(v.pass);
        assert!(
            v.reasons.iter().any(|x| x.contains("cannot be detected")),
            "{}",
            v.line()
        );

        let mut r = sample_report();
        r.suspected_underruns = None;
        assert!(!judge(&r)
            .reasons
            .iter()
            .any(|x| x.contains("cannot be detected")));
    }

    #[test]
    fn suspected_underruns_fail_on_wasapi_which_never_reports_them_itself() {
        let mut r = sample_report();
        r.host = "WASAPI".into();
        r.suspected_underruns = Some(3);
        assert!(failure(&r).contains("3 output gaps longer than the device buffer"));
    }

    #[test]
    fn suspected_underruns_are_only_a_remark_on_hosts_that_report_underruns() {
        let mut r = sample_report();
        r.host = "CoreAudio".into();
        r.suspected_underruns = Some(3);
        let v = judge(&r);
        assert!(v.pass);
        assert!(v.reasons.iter().any(|x| x.contains("3 output gaps")));
    }

    #[test]
    fn fails_when_far_fewer_ltc_frames_were_decoded_than_played() {
        // 10 s at 30 fps is 300 frames; the decoder may miss a few at either end.
        assert!(judge(&with_loopback(|l| l.frames_decoded = 295)).pass);
        let reasons = failure(&with_loopback(|l| l.frames_decoded = 294));
        assert!(reasons.contains("294 of about 300 LTC frames"), "{reasons}");
    }

    #[test]
    fn expected_ltc_frames_follow_what_was_actually_played_and_the_frame_rate() {
        let mut r = with_loopback(|l| {
            l.frames_decoded = 100;
            l.frame_length_samples = Stats {
                min: 1_601.0,
                mean: 1_601.6,
                p99: 1_602.0,
                max: 1_602.0,
            };
            l.click_to_frame_offset_samples = None;
        });
        r.fps = "29.97".into();
        let reasons = failure(&r);
        // 480000 samples at 30000/1001 fps is 299.7 frames.
        assert!(reasons.contains("100 of about 299 LTC frames"), "{reasons}");
    }

    #[test]
    fn fails_when_a_click_channel_was_given_but_no_click_was_measured() {
        let reasons = failure(&with_loopback(|l| l.click_to_frame_offset_samples = None));
        assert!(reasons.contains("no click"), "{reasons}");
        assert!(reasons.contains("input 2"), "{reasons}");
    }

    #[test]
    fn no_click_measurement_is_expected_at_drop_frame_and_only_remarked() {
        let mut r = with_loopback(|l| {
            l.frames_decoded = 298;
            l.frame_length_samples = Stats {
                min: 1_601.0,
                mean: 1_601.6,
                p99: 1_602.0,
                max: 1_602.0,
            };
            l.click_to_frame_offset_samples = None;
        });
        r.fps = "29.97".into();
        let v = judge(&r);
        assert!(v.pass, "{}", v.line());
        assert!(v
            .reasons
            .iter()
            .any(|x| x.contains("not measured at 29.97")));
    }

    #[test]
    fn no_click_channel_means_no_click_rule() {
        let v = judge(&with_loopback(|l| {
            l.click_channel = None;
            l.click_to_frame_offset_samples = None;
        }));
        assert!(v.pass, "{}", v.line());
    }

    #[test]
    fn fails_when_an_ltc_frame_is_more_than_a_sample_off_its_nominal_length() {
        let length = |min: f64, max: f64| Stats {
            min,
            mean: 1_600.0,
            p99: max,
            max,
        };
        assert!(
            judge(&with_loopback(
                |l| l.frame_length_samples = length(1_599.0, 1_601.0)
            ))
            .pass
        );
        let reasons = failure(&with_loopback(|l| {
            l.frame_length_samples = length(1_598.0, 1_600.0)
        }));
        assert!(reasons.contains("LTC frame length"), "{reasons}");
        let reasons = failure(&with_loopback(|l| {
            l.frame_length_samples = length(1_600.0, 1_602.0)
        }));
        assert!(reasons.contains("1600 to 1602"), "{reasons}");
    }

    #[test]
    fn a_fractional_nominal_frame_length_allows_both_neighbouring_lengths() {
        // 44.1 kHz at 24 fps: 1837.5 samples per frame.
        let mut r = with_loopback(|l| {
            l.frames_decoded = 238;
            l.frame_length_samples = Stats {
                min: 1_836.0,
                mean: 1_837.5,
                p99: 1_839.0,
                max: 1_839.0,
            };
        });
        r.sample_rate = 44_100;
        r.frames_rendered = 441_000;
        r.fps = "24".into();
        assert!(judge(&r).pass, "{}", judge(&r).line());
    }

    #[test]
    fn capture_overruns_and_unmatched_clicks_are_remarks_not_failures() {
        let v = judge(&with_loopback(|l| {
            l.capture_overruns = 2;
            l.clicks_unmatched = 4;
        }));
        assert!(v.pass, "{}", v.line());
        assert!(v.reasons.iter().any(|x| x.contains("2 capture overruns")));
        assert!(v.reasons.iter().any(|x| x.contains("4 clicks")));
    }

    #[test]
    fn one_unmatched_click_at_the_start_is_normal_and_not_remarked() {
        let v = judge(&with_loopback(|l| l.clicks_unmatched = 1));
        assert!(v.pass);
        assert!(v.reasons.is_empty(), "{}", v.line());
    }

    #[test]
    fn the_report_names_the_sample_format_and_carries_notes() {
        let mut r = sample_report();
        r.notes.push("output: real-time priority refused".into());
        let json = r.to_json().unwrap();
        assert!(json.contains("\"sample_format\": \"f32\""), "{json}");
        assert!(json.contains("real-time priority refused"), "{json}");
        assert!(json.contains("\"suspected_underruns\": 0"), "{json}");
        r.suspected_underruns = None;
        assert!(r
            .to_json()
            .unwrap()
            .contains("\"suspected_underruns\": null"));
    }
}
