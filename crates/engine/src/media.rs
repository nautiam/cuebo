//! The music of a track, decoded whole into memory at the engine's sample rate.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Indexing, Resampler};

pub use cuebo_media::{music_channels, CacheFault, MediaError, MediaInfo, MusicLayout};

/// Longer tracks are refused.
pub const MAX_TRACK_SECONDS: u64 = 14_400;
/// Longer tracks play from a cache on disk; decoding into memory refuses them.
pub const MEMORY_TRACK_SECONDS: u64 = 5_400;
// The length limit counts in the file's own rate, so a file may not claim more than this.
pub(crate) const MAX_FILE_RATE: u32 = 384_000;

/// Two channels of the same length at the engine's rate; a mono file is on both.
pub struct Media {
    pub sample_rate: u32,
    pub left: Box<[f32]>,
    pub right: Box<[f32]>,
}

/// Decodes `path` and resamples it to `engine_rate`, leaving the `ltc` channels out of the
/// music. `MediaInfo` describes the file itself.
pub fn load_media(
    path: &Path,
    ltc: &[u16],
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
        let layout = music_channels(channels, ltc);
        let channels = usize::from(channels.max(1));
        if rate == 0 || rate > MAX_FILE_RATE {
            refused = Some(MediaError::Unsupported(format!(
                "a sample rate of {rate} Hz is not supported"
            )));
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let limit = MEMORY_TRACK_SECONDS as usize * rate as usize;
        if left.len() + block.len() / channels > limit {
            refused = Some(MediaError::TooLong {
                limit_seconds: MEMORY_TRACK_SECONDS,
            });
            stop.store(true, Ordering::Relaxed);
            return;
        }
        for frame in block.chunks_exact(channels) {
            let (l, r) = match layout {
                MusicLayout::Stereo(l, r) => (frame[usize::from(l)], frame[usize::from(r)]),
                MusicLayout::Mono(c) => (frame[usize::from(c)], frame[usize::from(c)]),
                MusicLayout::Silent => (0.0, 0.0),
            };
            left.push(l);
            right.push(r);
        }
        if cancel.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
        }
    });
    let info = match (decoded, refused) {
        (Err(MediaError::Cancelled), Some(refusal)) => return Err(refusal),
        (other, _) => other?,
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    if info.sample_rate != engine_rate {
        (left, right) = resample(left, right, info.sample_rate, engine_rate, cancel)?;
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
    cancel: &AtomicBool,
) -> Result<(Vec<f32>, Vec<f32>), MediaError> {
    const PIECE: usize = 1 << 14;
    let mut stage = Resampling::new(from, to)?;
    let frames = left.len() as u64;
    let wanted = stage.wanted(frames) as usize;
    let (mut out_left, mut out_right) = (Vec::with_capacity(wanted), Vec::with_capacity(wanted));
    let mut keep = |l: &[f32], r: &[f32]| {
        out_left.extend_from_slice(l);
        out_right.extend_from_slice(r);
        Ok(())
    };
    // Piece by piece, so that a cancel stops it part way.
    for (l, r) in left.chunks(PIECE).zip(right.chunks(PIECE)) {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        stage.push(l, r, &mut keep)?;
    }
    stage.finish(frames, &mut keep)?;
    Ok((out_left, out_right))
}

/// The one resampler of the music, in memory or in a cache: the two must play the same bits.
pub(crate) struct Resampling {
    resampler: Fft<f32>,
    input: [Vec<f32>; 2],
    /// Input frames already resampled: drained once a push, not every chunk.
    read: usize,
    block: Vec<Vec<f32>>,
    from: u32,
    to: u32,
    /// Frames out so far, the resampler's delay included.
    made: u64,
    delay: u64,
}

fn resample_error(error: &dyn std::fmt::Display) -> MediaError {
    MediaError::Decode(error.to_string())
}

impl Resampling {
    pub(crate) fn new(from: u32, to: u32) -> Result<Resampling, MediaError> {
        let resampler = Fft::<f32>::new(from as usize, to as usize, 1024, 2, FixedSync::Input)
            .map_err(|e| resample_error(&e))?;
        let delay = resampler.output_delay() as u64;
        let chunk_out = resampler.output_frames_max();
        Ok(Resampling {
            resampler,
            input: [Vec::new(), Vec::new()],
            read: 0,
            block: vec![vec![0.0; chunk_out]; 2],
            from,
            to,
            made: 0,
            delay,
        })
    }

    /// The track's length out: `frames_in` at the new rate, rounded.
    fn wanted(&self, frames_in: u64) -> u64 {
        let (from, to) = (u128::from(self.from), u128::from(self.to));
        ((u128::from(frames_in) * to * 2 + from) / (2 * from)) as u64
    }

    pub(crate) fn push(
        &mut self,
        left: &[f32],
        right: &[f32],
        out: &mut impl FnMut(&[f32], &[f32]) -> Result<(), MediaError>,
    ) -> Result<(), MediaError> {
        self.input[0].extend_from_slice(left);
        self.input[1].extend_from_slice(right);
        while self.input[0].len() - self.read >= self.resampler.input_frames_next() {
            self.process(out, u64::MAX)?;
        }
        self.drain_read();
        Ok(())
    }

    fn drain_read(&mut self) {
        for channel in &mut self.input {
            channel.drain(..self.read);
        }
        self.read = 0;
    }

    /// The rest, until the track is its rounded length after the resampler's delay.
    pub(crate) fn finish(
        &mut self,
        frames_in: u64,
        out: &mut impl FnMut(&[f32], &[f32]) -> Result<(), MediaError>,
    ) -> Result<(), MediaError> {
        let wanted = self.wanted(frames_in);
        while self.made < wanted + self.delay {
            self.process(out, wanted)?;
        }
        self.drain_read();
        Ok(())
    }

    fn process(
        &mut self,
        out: &mut impl FnMut(&[f32], &[f32]) -> Result<(), MediaError>,
        wanted: u64,
    ) -> Result<(), MediaError> {
        let total = self.input[0].len();
        let frames = total - self.read;
        let needed = self.resampler.input_frames_next();
        let indexing = Indexing {
            input_offset: self.read,
            output_offset: 0,
            active_channels_mask: None,
            partial_len: (frames < needed).then_some(frames),
        };
        let chunk_out = self.block[0].len();
        let input =
            SequentialSliceOfVecs::new(&self.input, 2, total).map_err(|e| resample_error(&e))?;
        let mut output = SequentialSliceOfVecs::new_mut(&mut self.block, 2, chunk_out)
            .map_err(|e| resample_error(&e))?;
        let (used, made) = self
            .resampler
            .process_into_buffer(&input, &mut output, Some(&indexing))
            .map_err(|e| resample_error(&e))?;
        self.read += used.min(frames);
        let first = self.made;
        self.made += made as u64;
        // Skip the delay, and stop at the track's length.
        let start = self.delay.saturating_sub(first).min(made as u64) as usize;
        let end =
            (wanted.saturating_add(self.delay).saturating_sub(first)).min(made as u64) as usize;
        if start < end {
            out(&self.block[0][start..end], &self.block[1][start..end])?;
        }
        Ok(())
    }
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
        load_media(path, &[], rate, &AtomicBool::new(false))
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
        let frames = (MEMORY_TRACK_SECONDS as usize + 1) * rate as usize;
        let path = wav("long.wav", rate, 1, frames, |_, _| 0);
        assert_eq!(
            load(&path, 48_000).err(),
            Some(MediaError::TooLong {
                limit_seconds: MEMORY_TRACK_SECONDS
            })
        );
        let ok = wav(
            "ninety.wav",
            rate,
            1,
            MEMORY_TRACK_SECONDS as usize * rate as usize,
            |_, _| 0,
        );
        assert_eq!(
            load(&ok, rate).unwrap().0.left.len(),
            MEMORY_TRACK_SECONDS as usize * rate as usize
        );
    }

    #[test]
    fn an_absurd_sample_rate_is_refused() {
        // The length limit counts in the file's own rate, so that rate must be believable.
        let path = wav("fast.wav", 1_000_000, 1, 2000, |_, _| 0);
        assert_eq!(
            load(&path, 48_000).err(),
            Some(MediaError::Unsupported(
                "a sample rate of 1000000 Hz is not supported".into()
            ))
        );
    }

    #[test]
    fn cancel_stops_the_load() {
        let path = wav("cancel.wav", 48_000, 2, 48_000, |_, _| 0);
        let cancel = AtomicBool::new(true);
        assert_eq!(
            load_media(&path, &[], 48_000, &cancel).err(),
            Some(MediaError::Cancelled)
        );
    }

    #[test]
    fn cancel_stops_resampling() {
        let path = wav("resample-cancel.wav", 44_100, 2, 60 * 44_100, |frame, _| {
            (frame % 1000) as i16
        });
        let (media, _) = load(&path, 44_100).unwrap();
        // A flag set only after the resampling ended proves nothing: then try again.
        for _ in 0..5 {
            let cancel = std::sync::Arc::new(AtomicBool::new(false));
            let setter = {
                let cancel = cancel.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    cancel.store(true, Ordering::Relaxed);
                    std::time::Instant::now()
                })
            };
            let result = resample(
                media.left.to_vec(),
                media.right.to_vec(),
                44_100,
                48_000,
                &cancel,
            );
            let returned = std::time::Instant::now();
            let set_at = setter.join().unwrap();
            if result.is_ok() && returned < set_at {
                continue;
            }
            assert!(matches!(result, Err(MediaError::Cancelled)));
            let late = returned.saturating_duration_since(set_at);
            assert!(late < std::time::Duration::from_millis(200), "{late:?}");
            return;
        }
        panic!("the flag was never set while resampling ran");
    }

    fn ltc_samples(rate: u32, frames: usize) -> Vec<i16> {
        let mut ltc = vec![0.0f32; frames];
        timecode::ltc::render_ltc(&mut ltc, 0, 108_000, rate, timecode::FrameRate::F30, 0.5);
        ltc.iter().map(|value| (value * 32767.0) as i16).collect()
    }

    fn sine(frame: usize) -> i16 {
        ((frame as f64 * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 12_000.0) as i16
    }

    #[test]
    fn load_media_with_ltc_on_the_right_plays_the_left_on_both_sides() {
        let ltc = ltc_samples(48_000, 9600);
        let path = wav("ltc-right.wav", 48_000, 2, 9600, |frame, channel| {
            if channel == 0 {
                sine(frame)
            } else {
                ltc[frame]
            }
        });
        let (media, info) = load_media(&path, &[1], 48_000, &AtomicBool::new(false)).unwrap();
        assert_eq!(info.channels, 2);
        assert_eq!(media.left.len(), 9600);
        for frame in 0..9600 {
            assert_eq!(media.left[frame], f(sine(frame)), "{frame}");
            assert_eq!(media.right[frame], media.left[frame], "{frame}");
        }
        let (stereo, _) = load(&path, 48_000).unwrap();
        assert_eq!(stereo.right[100], f(ltc[100]));
    }

    #[test]
    fn a_mono_file_that_is_all_ltc_plays_silence_of_the_same_length() {
        let ltc = ltc_samples(44_100, 44_100);
        let path = wav("ltc-only.wav", 44_100, 1, 44_100, |frame, _| ltc[frame]);
        for (rate, frames) in [(44_100, 44_100), (48_000, 48_000)] {
            let (media, info) = load_media(&path, &[0], rate, &AtomicBool::new(false)).unwrap();
            assert_eq!((info.channels, info.frames), (1, 44_100));
            assert_eq!((media.left.len(), media.right.len()), (frames, frames));
            assert!(media
                .left
                .iter()
                .chain(media.right.iter())
                .all(|v| *v == 0.0));
        }
    }

    #[test]
    fn an_ltc_channel_the_file_lacks_is_ignored() {
        let value = |frame: usize, channel: u16| (channel as i16 + 1) * 1000 + (frame % 100) as i16;
        let path = wav("relinked.wav", 48_000, 2, 2000, value);
        let (media, _) = load_media(&path, &[2, 7], 48_000, &AtomicBool::new(false)).unwrap();
        for frame in 0..2000 {
            assert_eq!(media.left[frame], f(value(frame, 0)));
            assert_eq!(media.right[frame], f(value(frame, 1)));
        }
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let path = std::env::temp_dir().join("cuebo-engine-no-such-file.wav");
        assert!(matches!(load(&path, 48_000), Err(MediaError::Io(_))));
    }
}
