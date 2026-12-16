use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::decode::{decode, MediaError, MediaInfo};

pub const PEAK_BUCKET_FRAMES: u32 = 256;

/// Lowest and highest value of the mono mix in each run of `frames_per_bucket` frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Peaks {
    pub frames_per_bucket: u32,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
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

    fn push(&mut self, block: &[f32], channels: u16) {
        let scale = 1.0 / channels as f32;
        for frame in block.chunks_exact(channels as usize) {
            let mono = frame.iter().sum::<f32>() * scale;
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

pub fn analyze(path: &Path, cancel: &AtomicBool) -> Result<(MediaInfo, Peaks), MediaError> {
    let mut builder = PeakBuilder::new();
    let info = decode(path, cancel, &mut |block, channels, _rate| {
        builder.push(block, channels)
    })?;
    Ok((info, builder.finish()))
}
