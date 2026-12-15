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
    /// Times the output is believed to have run dry (see `play.rs` for how this is counted).
    pub underruns: u64,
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

/// Applies the phase 0 pass criteria from the design to a finished run.
pub fn judge(report: &Report) -> Verdict {
    let mut failures = Vec::new();
    if report.underruns > 0 {
        failures.push(format!("{} underruns", report.underruns));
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
    if let Some(loopback) = &report.loopback {
        if loopback.frames_decoded == 0 {
            failures.push("no LTC decoded from the loopback input".to_string());
        }
        if loopback.frame_errors > 0 {
            failures.push(format!(
                "{} LTC frame errors in loopback",
                loopback.frame_errors
            ));
        }
        if let Some(offset) = &loopback.click_to_frame_offset_samples {
            let spread = offset.max - offset.min;
            if spread > MAX_CLICK_OFFSET_SPREAD {
                failures.push(format!("music-to-LTC offset varies by {spread} samples"));
            }
        }
    }

    let pass = failures.is_empty();
    let mut reasons = failures;
    if report.loopback.is_none() {
        reasons.push("LTC not verified: no loopback".to_string());
    }
    Verdict { pass, reasons }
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
            stream_errors: vec![],
            underruns: 0,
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
}
