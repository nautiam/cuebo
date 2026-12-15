//! The "music" the probe plays next to the LTC.

use std::path::Path;

/// A stereo source addressed by absolute sample position, so it can never drift from the LTC.
pub trait Music: Send {
    /// Fills `left` and `right`; index `i` is sample position `first_sample + i`.
    fn fill(&mut self, first_sample: i64, left: &mut [f32], right: &mut [f32]);
}

const CLICK_LEVEL: f32 = 0.5;
const CLICKS_PER_SECOND_DIVISOR: u32 = 1_000; // a click lasts 1 ms

/// Silence, except for a 1 ms click that starts exactly on every whole second (positions >= 0).
/// The click gives the loopback measurement an edge to compare against LTC frame boundaries.
pub struct ClickTrack {
    pub sample_rate: u32,
}

impl Music for ClickTrack {
    fn fill(&mut self, first_sample: i64, left: &mut [f32], right: &mut [f32]) {
        let rate = self.sample_rate as i64;
        let click_len = (self.sample_rate / CLICKS_PER_SECOND_DIVISOR) as i64;
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let pos = first_sample + i as i64;
            let value = if pos >= 0 && pos % rate < click_len {
                CLICK_LEVEL
            } else {
                0.0
            };
            *l = value;
            *r = value;
        }
    }
}

/// A WAV file held in memory. Silent outside the file; mono files play on both channels.
pub struct WavMusic {
    left: Vec<f32>,
    right: Vec<f32>,
}

impl WavMusic {
    pub fn open(path: &Path, device_sample_rate: u32) -> Result<Self, String> {
        let mut reader = hound::WavReader::open(path)
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let spec = reader.spec();
        if spec.sample_rate != device_sample_rate {
            return Err(format!(
                "{} is {} Hz but the device runs at {} Hz; the probe does not resample",
                path.display(),
                spec.sample_rate,
                device_sample_rate
            ));
        }
        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<Result<_, _>>()
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?,
            hound::SampleFormat::Int => {
                let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 / scale))
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?
            }
        };
        let channels = spec.channels.max(1) as usize;
        let left: Vec<f32> = samples.iter().step_by(channels).copied().collect();
        let right: Vec<f32> = if channels == 1 {
            left.clone()
        } else {
            samples.iter().skip(1).step_by(channels).copied().collect()
        };
        Ok(WavMusic { left, right })
    }
}

impl Music for WavMusic {
    fn fill(&mut self, first_sample: i64, left: &mut [f32], right: &mut [f32]) {
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let pos = first_sample + i as i64;
            let index = usize::try_from(pos).ok();
            *l = index.and_then(|p| self.left.get(p)).copied().unwrap_or(0.0);
            *r = index
                .and_then(|p| self.right.get(p))
                .copied()
                .unwrap_or(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_starts_exactly_on_each_second() {
        let mut c = ClickTrack {
            sample_rate: 48_000,
        };
        let (mut l, mut r) = (vec![0.0; 96_100], vec![0.0; 96_100]);
        c.fill(0, &mut l, &mut r);
        assert_eq!(l[0], 0.5);
        assert_eq!(l[47], 0.5);
        assert_eq!(l[48], 0.0);
        assert_eq!(l[47_999], 0.0);
        assert_eq!(l[48_000], 0.5);
        assert_eq!(l[96_000], 0.5);
        assert_eq!(l, r);
    }

    #[test]
    fn click_is_silent_before_zero_and_chunk_invariant() {
        let mut c = ClickTrack {
            sample_rate: 48_000,
        };
        let (mut l, mut r) = (vec![1.0; 100], vec![1.0; 100]);
        c.fill(-100, &mut l, &mut r);
        assert!(l.iter().all(|s| *s == 0.0));
        assert!(r.iter().all(|s| *s == 0.0));
        let (mut l2, mut r2) = (vec![0.0; 10], vec![0.0; 10]);
        c.fill(47_995, &mut l2, &mut r2);
        assert_eq!(l2, [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.5]);
        assert_eq!(r2, l2);
    }

    fn write_mono_wav(name: &str, sample_rate: u32, samples: &[f32]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("tc-probe-{}-{name}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for s in samples {
            writer.write_sample(*s).unwrap();
        }
        writer.finalize().unwrap();
        path
    }

    #[test]
    fn wav_music_is_silent_outside_the_file_and_duplicates_mono() {
        let path = write_mono_wav("inside", 48_000, &[0.25, 0.5, -0.5, 0.125]);
        let mut music = WavMusic::open(&path, 48_000).unwrap();
        let (mut l, mut r) = (vec![9.0; 6], vec![9.0; 6]);
        music.fill(-1, &mut l, &mut r);
        assert_eq!(l, [0.0, 0.25, 0.5, -0.5, 0.125, 0.0]);
        assert_eq!(r, l);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn wav_music_rejects_sample_rate_mismatch() {
        let path = write_mono_wav("mismatch", 48_000, &[0.0; 4]);
        let err = WavMusic::open(&path, 44_100).err().unwrap();
        assert!(err.contains("48000") && err.contains("44100"), "{err}");
        std::fs::remove_file(path).unwrap();
    }
}
