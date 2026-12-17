use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::channels::{music_channels, MusicLayout};
use crate::decode::{decode, MediaError, MediaInfo};
use crate::ltc::{HintFinder, LtcHint};

pub const PEAK_BUCKET_FRAMES: u32 = 256;

/// Lowest and highest value of the mono mix in each run of `frames_per_bucket` frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Peaks {
    pub frames_per_bucket: u32,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

/// The one mono mix of the waveform: a window read later must give the same bits.
pub(crate) struct Mix {
    scale: f32,
    layout: Option<MusicLayout>,
}

impl Mix {
    pub(crate) fn new(channels: u16, exclude: &[u16]) -> Mix {
        Mix {
            scale: 1.0 / channels as f32,
            layout: (!exclude.is_empty()).then(|| music_channels(channels, exclude)),
        }
    }

    pub(crate) fn of(&self, frame: &[f32]) -> f32 {
        match self.layout {
            None => frame.iter().sum::<f32>() * self.scale,
            Some(MusicLayout::Stereo(l, r)) => {
                (frame[usize::from(l)] + frame[usize::from(r)]) / 2.0
            }
            Some(MusicLayout::Mono(c)) => frame[usize::from(c)],
            Some(MusicLayout::Silent) => 0.0,
        }
    }
}

struct PeakBuilder {
    peaks: Peaks,
    low: f32,
    high: f32,
    filled: u32,
}

impl PeakBuilder {
    fn new() -> Self {
        PeakBuilder {
            peaks: Peaks {
                frames_per_bucket: PEAK_BUCKET_FRAMES,
                min: Vec::new(),
                max: Vec::new(),
            },
            low: f32::MAX,
            high: f32::MIN,
            filled: 0,
        }
    }

    fn push(&mut self, block: &[f32], channels: u16, exclude: &[u16]) {
        let mix = Mix::new(channels, exclude);
        for frame in block.chunks_exact(channels as usize) {
            let mono = mix.of(frame);
            self.low = self.low.min(mono);
            self.high = self.high.max(mono);
            self.filled += 1;
            if self.filled == PEAK_BUCKET_FRAMES {
                self.close_bucket();
            }
        }
    }

    fn close_bucket(&mut self) {
        self.peaks.min.push(self.low);
        self.peaks.max.push(self.high);
        self.low = f32::MAX;
        self.high = f32::MIN;
        self.filled = 0;
    }

    fn finish(mut self) -> Peaks {
        if self.filled > 0 {
            self.close_bucket();
        }
        self.peaks
    }
}

/// With `exclude` empty, every channel is in the waveform and the first seconds are searched for
/// LTC. Otherwise the waveform is the music the engine plays without those channels.
pub fn analyze(
    path: &Path,
    exclude: &[u16],
    cancel: &AtomicBool,
) -> Result<(MediaInfo, Peaks, Option<LtcHint>), MediaError> {
    let mut builder = PeakBuilder::new();
    let mut hints = exclude.is_empty().then(HintFinder::new);
    let info = decode(path, cancel, &mut |block, channels, rate| {
        builder.push(block, channels, exclude);
        if let Some(hints) = hints.as_mut() {
            hints.push(block, channels, rate);
        }
    })?;
    Ok((info, builder.finish(), hints.and_then(HintFinder::finish)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ltc::tests::{music_left_ltc_right, SINE_AMPLITUDE};
    use timecode::ltc::scan::MeasuredRate;
    use timecode::FrameRate;

    #[test]
    fn analyze_hints_the_ltc_channel() {
        let path = music_left_ltc_right("hint.wav", 48_000, 3);
        let (info, _, hint) = analyze(&path, &[], &AtomicBool::new(false)).unwrap();
        assert_eq!(info.channels, 2);
        let hint = hint.expect("a hint");
        assert_eq!(hint.channel, 1);
        // The first decoded frame is 01:00:00:01; the file itself starts at 01:00:00:00.
        assert_eq!(hint.at_sample_zero, Some(90_000));
        assert!(!hint.drop_frame);
        assert_eq!(hint.rate, MeasuredRate::Known(FrameRate::F25));
        assert!(hint.fps_milli.abs_diff(25_000) <= 1, "{}", hint.fps_milli);
    }

    #[test]
    fn analyze_without_the_ltc_channel_draws_only_music() {
        let path = music_left_ltc_right("music.wav", 48_000, 3);
        let (_, mixed, _) = analyze(&path, &[], &AtomicBool::new(false)).unwrap();
        let (_, music, hint) = analyze(&path, &[1], &AtomicBool::new(false)).unwrap();
        assert_eq!(hint, None);
        let loudest = |peaks: &Peaks| {
            peaks
                .max
                .iter()
                .chain(&peaks.min)
                .fold(0.0f32, |most, value| most.max(value.abs()))
        };
        assert!(
            loudest(&music) <= SINE_AMPLITUDE + 1e-3,
            "{}",
            loudest(&music)
        );
        assert!(loudest(&music) > SINE_AMPLITUDE - 1e-2);
        assert!(
            loudest(&mixed) > SINE_AMPLITUDE + 0.05,
            "{}",
            loudest(&mixed)
        );
        assert_eq!(music.min.len(), mixed.min.len());

        let (_, silent, _) = analyze(&path, &[0, 1], &AtomicBool::new(false)).unwrap();
        assert_eq!(loudest(&silent), 0.0);
    }
}
