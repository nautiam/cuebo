//! LTC recorded in an audio file: on which channel, from which timecode, at which rate.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use timecode::ltc::scan::{suggest_offset, ChannelLtc, LtcScanner, MeasuredRate};

use crate::decode::{decode, MediaError, MediaInfo};

/// A file with no LTC this far in is not read to the end.
pub const GIVE_UP_SECONDS: u64 = 60;
/// How far the waveform analysis looks for LTC.
pub const HINT_SECONDS: u64 = 30;

#[derive(Clone, Debug, PartialEq)]
pub struct LtcReport {
    /// `frames` counts only what was read when the scan gave up.
    pub info: MediaInfo,
    pub channels: Vec<ChannelLtc>,
    /// False when the scan gave up before the end.
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LtcHint {
    pub channel: u16,
    /// Frame number of the timecode at sample 0 of the file, at a rate Cuebo offers.
    pub at_sample_zero: Option<u64>,
    pub drop_frame: bool,
    pub rate: MeasuredRate,
    pub fps_milli: u32,
}

/// Scans the whole file at its own sample rate.
pub fn scan_ltc(path: &Path, cancel: &AtomicBool) -> Result<LtcReport, MediaError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    let stop = AtomicBool::new(false);
    let mut scanner: Option<LtcScanner> = None;
    let mut layout = (0u32, 0u16);
    let mut frames = 0u64;
    let mut gave_up = false;
    let decoded = decode(path, &stop, &mut |block, channels, rate| {
        let scanner = scanner.get_or_insert_with(|| LtcScanner::new(rate, channels));
        scanner.push_interleaved(block);
        layout = (rate, channels);
        frames += (block.len() / usize::from(channels.max(1))) as u64;
        if cancel.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
        } else if frames >= GIVE_UP_SECONDS * u64::from(rate) && !scanner.locked() {
            gave_up = true;
            stop.store(true, Ordering::Relaxed);
        }
    });
    match decoded {
        Err(MediaError::Cancelled) if gave_up && !cancel.load(Ordering::Relaxed) => Ok(LtcReport {
            info: MediaInfo {
                sample_rate: layout.0,
                channels: layout.1,
                frames,
            },
            channels: Vec::new(),
            complete: false,
        }),
        Err(error) => Err(error),
        Ok(info) => Ok(LtcReport {
            info,
            channels: scanner.map(LtcScanner::finish).unwrap_or_default(),
            complete: true,
        }),
    }
}

/// Looks for LTC in the first `HINT_SECONDS` of decoded blocks.
pub(crate) struct HintFinder {
    scanner: Option<LtcScanner>,
    sample_rate: u32,
    left: u64,
    done: bool,
    hint: Option<LtcHint>,
}

impl HintFinder {
    pub(crate) fn new() -> Self {
        HintFinder {
            scanner: None,
            sample_rate: 0,
            left: 0,
            done: false,
            hint: None,
        }
    }

    pub(crate) fn push(&mut self, block: &[f32], channels: u16, rate: u32) {
        if self.done {
            return;
        }
        if self.scanner.is_none() {
            self.scanner = Some(LtcScanner::new(rate, channels));
            self.sample_rate = rate;
            self.left = HINT_SECONDS * u64::from(rate);
        }
        let width = usize::from(channels.max(1));
        let wanted = (block.len() / width).min(usize::try_from(self.left).unwrap_or(usize::MAX));
        if let Some(scanner) = self.scanner.as_mut() {
            scanner.push_interleaved(&block[..wanted * width]);
        }
        self.left -= wanted as u64;
        if self.left == 0 {
            self.close();
        }
    }

    fn close(&mut self) {
        self.done = true;
        let Some(scanner) = self.scanner.take() else {
            return;
        };
        let sample_rate = self.sample_rate;
        self.hint = scanner.finish().iter().find_map(|found| {
            let run = found.runs.first()?;
            let at_sample_zero = match found.rate {
                MeasuredRate::Known(rate) => {
                    Some(suggest_offset(found, sample_rate, rate).offset_frames)
                }
                MeasuredRate::Other { .. } => None,
            };
            Some(LtcHint {
                channel: found.channel,
                at_sample_zero,
                drop_frame: run.drop_frame,
                rate: found.rate,
                fps_milli: found.fps_milli,
            })
        });
    }

    pub(crate) fn finish(mut self) -> Option<LtcHint> {
        self.close();
        self.hint
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use timecode::ltc::render_ltc;
    use timecode::{FrameRate, Timecode};

    pub(crate) const SINE_AMPLITUDE: f32 = 0.25;

    /// A 16-bit PCM WAV; `sample(frame, channel)` in -1..1.
    pub(crate) fn wav(
        name: &str,
        rate: u32,
        channels: u16,
        frames: usize,
        sample: impl Fn(usize, u16) -> f32,
    ) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cuebo-media-ltc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let data = frames as u32 * u32::from(channels) * 2;
        let mut bytes = Vec::with_capacity(44 + data as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for frame in 0..frames {
            for channel in 0..channels {
                let value = (sample(frame, channel).clamp(-1.0, 1.0) * 32767.0) as i16;
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// LTC from 01:00:00:00 at 25 fps, starting `delay` samples in.
    pub(crate) fn ltc(rate: u32, frames: usize, delay: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames];
        if delay < frames {
            render_ltc(&mut out[delay..], 0, 90_000, rate, FrameRate::F25, 0.5);
        }
        out
    }

    pub(crate) fn sine(frame: usize, rate: u32) -> f32 {
        (frame as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * SINE_AMPLITUDE
    }

    /// LTC that starts at sample 0 is first decoded on its second frame.
    pub(crate) fn starts_at_one_hour(first: Timecode) -> bool {
        let n = first.to_frame_number(FrameRate::F25).unwrap();
        (90_000..=90_001).contains(&n)
    }

    pub(crate) fn music_left_ltc_right(name: &str, rate: u32, seconds: usize) -> PathBuf {
        let frames = seconds * rate as usize;
        let code = ltc(rate, frames, 0);
        wav(name, rate, 2, frames, |frame, channel| {
            if channel == 0 {
                sine(frame, rate)
            } else {
                code[frame]
            }
        })
    }

    fn scan(path: &Path) -> LtcReport {
        scan_ltc(path, &AtomicBool::new(false)).unwrap()
    }

    fn found_on(report: &LtcReport) -> Vec<u16> {
        report.channels.iter().map(|found| found.channel).collect()
    }

    #[test]
    fn scan_ltc_finds_the_ltc_channel() {
        let report = scan(&music_left_ltc_right("right.wav", 48_000, 3));
        assert!(report.complete);
        assert_eq!(found_on(&report), [1]);
        let found = &report.channels[0];
        assert_eq!(found.rate, MeasuredRate::Known(FrameRate::F25));
        assert!(
            starts_at_one_hour(found.runs[0].first),
            "{}",
            found.runs[0].first
        );
        let suggestion = suggest_offset(found, 48_000, FrameRate::F25);
        assert_eq!(
            (
                suggestion.offset_frames,
                suggestion.phase_samples,
                suggestion.consistent
            ),
            (90_000, 0, true)
        );

        let rate = 44_100;
        let frames = 3 * rate as usize;
        let code = ltc(rate, frames, 0);
        let four = wav(
            "four.wav",
            rate,
            4,
            frames,
            |frame, channel| match channel {
                0 | 1 => sine(frame, rate),
                3 => code[frame],
                _ => 0.0,
            },
        );
        assert_eq!(found_on(&scan(&four)), [3]);

        let only = wav("only.wav", rate, 1, frames, |frame, _| code[frame]);
        let report = scan(&only);
        assert_eq!(found_on(&report), [0]);
        assert_eq!(report.info.channels, 1);
    }

    #[test]
    fn ltc_after_the_hint_window_is_still_found_by_a_scan() {
        let rate = 16_000;
        let frames = (HINT_SECONDS as usize + 3) * rate as usize;
        let code = ltc(rate, frames, (HINT_SECONDS as usize + 1) * rate as usize);
        let path = wav("late.wav", rate, 1, frames, |frame, _| code[frame]);
        let report = scan(&path);
        assert_eq!(found_on(&report), [0]);
        let mut finder = HintFinder::new();
        for block in code.chunks(4096) {
            finder.push(block, 1, rate);
        }
        assert_eq!(finder.finish(), None);
    }

    #[test]
    fn a_file_without_ltc_gives_up_after_the_limit() {
        let tone = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/audio/tone.wav");
        let report = scan(&tone);
        assert!(report.channels.is_empty());
        assert!(report.complete);

        let rate = 8_000;
        let frames = (GIVE_UP_SECONDS as usize + 5) * rate as usize;
        let long = wav("long.wav", rate, 1, frames, |frame, _| sine(frame, rate));
        let report = scan(&long);
        assert!(report.channels.is_empty());
        assert!(!report.complete);
        assert_eq!(report.info.sample_rate, rate);
        assert!(report.info.frames >= GIVE_UP_SECONDS * u64::from(rate));
        assert!(report.info.frames < frames as u64);
    }

    #[test]
    fn a_cancelled_scan_returns_cancelled() {
        let path = music_left_ltc_right("cancel.wav", 48_000, 1);
        assert_eq!(
            scan_ltc(&path, &AtomicBool::new(true)),
            Err(MediaError::Cancelled)
        );
    }
}
