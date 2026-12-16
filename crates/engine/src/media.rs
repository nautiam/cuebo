//! The music of a track, decoded whole into memory at the engine's sample rate.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Resampler};

pub use cuebo_media::{MediaError, MediaInfo};

/// Longer tracks are refused: the whole track lives in memory.
pub const MAX_TRACK_SECONDS: u64 = 5400;
// The length limit counts in the file's own rate, so a file may not claim more than this.
const MAX_FILE_RATE: u32 = 384_000;

/// Two channels of the same length at the engine's rate; a mono file is on both.
pub struct Media {
    pub sample_rate: u32,
    pub left: Box<[f32]>,
    pub right: Box<[f32]>,
}

/// Decodes `path` and resamples it to `engine_rate`. `MediaInfo` describes the file itself.
pub fn load_media(
    path: &Path,
    engine_rate: u32,
    cancel: &AtomicBool,
) -> Result<(Media, MediaInfo), MediaError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let stop = AtomicBool::new(false);
    let mut refused = None;
    let decoded = cuebo_media::decode(path, &stop, &mut |block, channels, rate| {
        let channels = usize::from(channels.max(1));
        if rate == 0 || rate > MAX_FILE_RATE {
            refused = Some(format!("a sample rate of {rate} Hz is not supported"));
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let limit = MAX_TRACK_SECONDS as usize * rate as usize;
        if left.len() + block.len() / channels > limit {
            refused = Some(format!("longer than {} minutes", MAX_TRACK_SECONDS / 60));
            stop.store(true, Ordering::Relaxed);
            return;
        }
        for frame in block.chunks_exact(channels) {
            left.push(frame[0]);
            right.push(frame[if channels > 1 { 1 } else { 0 }]);
        }
        if cancel.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
        }
    });
    let info = match (decoded, refused) {
        (Err(MediaError::Cancelled), Some(reason)) => return Err(MediaError::Unsupported(reason)),
        (other, _) => other?,
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    if info.sample_rate != engine_rate {
        (left, right) = resample(left, right, info.sample_rate, engine_rate)?;
    }
    let media = Media {
        sample_rate: engine_rate,
        left: left.into_boxed_slice(),
        right: right.into_boxed_slice(),
    };
    Ok((media, info))
}

fn resample(
    left: Vec<f32>,
    right: Vec<f32>,
    from: u32,
    to: u32,
) -> Result<(Vec<f32>, Vec<f32>), MediaError> {
    let failed = |error: &dyn std::fmt::Display| MediaError::Decode(error.to_string());
    let frames = left.len();
    let wanted = ((frames as u128 * u128::from(to) * 2 + u128::from(from)) / (2 * u128::from(from)))
        as usize;
    let mut resampler = Fft::<f32>::new(from as usize, to as usize, 1024, 2, FixedSync::Input)
        .map_err(|e| failed(&e))?;
    let channels = [left, right];
    let input = SequentialSliceOfVecs::new(&channels, 2, frames).map_err(|e| failed(&e))?;
    let output = resampler
        .process_all(&input, frames, None)
        .map_err(|e| failed(&e))?;
    drop(channels);
    let data = output.take_data();
    let (mut left, mut right) = (Vec::with_capacity(wanted), Vec::with_capacity(wanted));
    for frame in data.as_chunks::<2>().0.iter().take(wanted) {
        left.push(frame[0]);
        right.push(frame[1]);
    }
    // process_all gives ceil(frames × ratio); the track is the rounded length.
    left.resize(wanted, 0.0);
    right.resize(wanted, 0.0);
    Ok((left, right))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    fn wav(
        name: &str,
        rate: u32,
        channels: u16,
        frames: usize,
        sample: impl Fn(usize, u16) -> i16,
    ) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cuebo-engine-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for frame in 0..frames {
            for channel in 0..channels {
                writer.write_sample(sample(frame, channel)).unwrap();
            }
        }
        writer.finalize().unwrap();
        path
    }

    fn load(path: &Path, rate: u32) -> Result<(Media, MediaInfo), MediaError> {
        load_media(path, rate, &AtomicBool::new(false))
    }

    fn f(sample: i16) -> f32 {
        f32::from(sample) / 32768.0
    }

    #[test]
    fn mono_plays_on_both_sides() {
        let value = |frame: usize, _| (frame as i16).wrapping_mul(37);
        let path = wav("mono.wav", 48_000, 1, 4800, value);
        let (media, info) = load(&path, 48_000).unwrap();
        assert_eq!(info.channels, 1);
        assert_eq!(media.left.len(), 4800);
        for frame in 0..4800 {
            assert_eq!(media.left[frame], f(value(frame, 0)));
            assert_eq!(media.right[frame], media.left[frame]);
        }
    }

    #[test]
    fn extra_channels_are_dropped() {
        let value = |frame: usize, channel: u16| (channel as i16 + 1) * 1000 + (frame % 100) as i16;
        let path = wav("six.wav", 48_000, 6, 2000, value);
        let (media, info) = load(&path, 48_000).unwrap();
        assert_eq!(info.channels, 6);
        for frame in 0..2000 {
            assert_eq!(media.left[frame], f(value(frame, 0)));
            assert_eq!(media.right[frame], f(value(frame, 1)));
        }
    }

    #[test]
    fn same_rate_is_not_resampled() {
        let value =
            |frame: usize, channel: u16| ((frame * 7919 + channel as usize * 13) % 60_000) as i16;
        let path = wav("same.wav", 44_100, 2, 10_000, value);
        let (media, info) = load(&path, 44_100).unwrap();
        assert_eq!(
            (media.sample_rate, info.sample_rate, info.frames),
            (44_100, 44_100, 10_000)
        );
        for frame in 0..10_000 {
            assert_eq!(media.left[frame], f(value(frame, 0)));
            assert_eq!(media.right[frame], f(value(frame, 1)));
        }
    }

    #[test]
    fn resampled_length_is_exact() {
        let up = wav("up.wav", 44_100, 2, 44_100, |_, _| 0);
        let (media, info) = load(&up, 48_000).unwrap();
        assert_eq!(
            (media.sample_rate, media.left.len(), media.right.len()),
            (48_000, 48_000, 48_000)
        );
        assert_eq!(info.frames, 44_100);
        let down = wav("down.wav", 48_000, 2, 48_000, |_, _| 0);
        assert_eq!(load(&down, 44_100).unwrap().0.left.len(), 44_100);
        let odd = wav("odd.wav", 44_100, 1, 1001, |_, _| 0);
        // 1001 × 48000 / 44100 = 1089.52…
        assert_eq!(load(&odd, 48_000).unwrap().0.left.len(), 1090);
    }

    #[test]
    fn resampling_keeps_time() {
        let path = wav("pulse.wav", 44_100, 1, 44_100, |frame, _| {
            if frame == 22_050 {
                30_000
            } else {
                0
            }
        });
        let (media, _) = load(&path, 48_000).unwrap();
        let peak = (0..media.left.len())
            .max_by(|&a, &b| media.left[a].abs().total_cmp(&media.left[b].abs()))
            .unwrap();
        assert!(peak.abs_diff(24_000) <= 1, "peak at {peak}");
    }

    #[test]
    fn resampling_keeps_pitch() {
        let sine = |frame: usize, _| {
            ((frame as f64 * 1000.0 * std::f64::consts::TAU / 44_100.0).sin() * 20_000.0) as i16
        };
        let path = wav("sine.wav", 44_100, 1, 3 * 44_100, sine);
        let (media, _) = load(&path, 48_000).unwrap();
        let second = &media.left[48_000..96_000];
        let crossings = second
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count();
        assert!(crossings.abs_diff(2000) <= 2, "{crossings} sign changes");
    }

    #[test]
    fn too_long_is_refused() {
        let rate = 1000;
        let frames = (MAX_TRACK_SECONDS as usize + 1) * rate as usize;
        let path = wav("long.wav", rate, 1, frames, |_, _| 0);
        assert!(matches!(
            load(&path, 48_000),
            Err(MediaError::Unsupported(_))
        ));
        let ok = wav(
            "ninety.wav",
            rate,
            1,
            MAX_TRACK_SECONDS as usize * rate as usize,
            |_, _| 0,
        );
        assert_eq!(
            load(&ok, rate).unwrap().0.left.len(),
            MAX_TRACK_SECONDS as usize * rate as usize
        );
    }

    #[test]
    fn an_absurd_sample_rate_is_refused() {
        // The length limit counts in the file's own rate, so that rate must be believable.
        let path = wav("fast.wav", 1_000_000, 1, 2000, |_, _| 0);
        assert!(matches!(
            load(&path, 48_000),
            Err(MediaError::Unsupported(_))
        ));
    }

    #[test]
    fn cancel_stops_the_load() {
        let path = wav("cancel.wav", 48_000, 2, 48_000, |_, _| 0);
        let cancel = AtomicBool::new(true);
        assert_eq!(
            load_media(&path, 48_000, &cancel).err(),
            Some(MediaError::Cancelled)
        );
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let path = std::env::temp_dir().join("cuebo-engine-no-such-file.wav");
        assert!(matches!(load(&path, 48_000), Err(MediaError::Io(_))));
    }
}
