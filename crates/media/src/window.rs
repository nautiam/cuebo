//! The mono mix of a stretch of a file, sample by sample, for the deepest zooms of the waveform.
//!
//! A window is read by seeking, so a long file is not decoded from its start. Lossy decoders
//! need the packets before a seek point to settle, so reading starts `PREROLL_FRAMES` early.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::{Error, SeekErrorKind};
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::units::{TimeBase, Timestamp};

use crate::decode::{open_format, MediaError};
use crate::peaks::{Mix, Peaks};

pub const MAX_WINDOW_FRAMES: u64 = 1 << 20;
/// Measured on the fixtures: MP3 and AAC differ for one or two packets after a seek.
pub const PREROLL_FRAMES: u64 = 8192;

#[derive(Clone, Debug, PartialEq)]
pub enum WindowError {
    Media(MediaError),
    TooLong,
    /// The first bucket that differs from the peaks.
    Mismatch(usize),
    /// No whole bucket of the peaks lies inside the window.
    Unchecked,
    /// The decoded frames skip from this one on.
    Gap(u64),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WindowError::Media(error) => error.fmt(f),
            WindowError::TooLong => write!(f, "a window holds at most {MAX_WINDOW_FRAMES} frames"),
            WindowError::Mismatch(bucket) => {
                write!(f, "the window differs from the waveform at bucket {bucket}")
            }
            WindowError::Unchecked => f.write_str("the window is too short to be checked"),
            WindowError::Gap(frame) => write!(f, "the decoded sound skips at frame {frame}"),
        }
    }
}

impl std::error::Error for WindowError {}

impl From<MediaError> for WindowError {
    fn from(error: MediaError) -> Self {
        WindowError::Media(error)
    }
}

/// What an edit list does to the start of the sound: `skip_frames` decoded frames are dropped
/// and `delay_frames` of silence come first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edit {
    pub skip_frames: u64,
    pub delay_frames: u64,
}

// The decode applies no edit list yet; once it does, the same edit goes here.
fn edit_of(_path: &Path, _format: &dyn FormatReader) -> Edit {
    Edit::default()
}

/// Kept open, so that a long file's seek index is built once.
pub struct WindowReader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    params: AudioCodecParameters,
    track_id: u32,
    time_base: Option<TimeBase>,
    rate: u64,
    exclude: Vec<u16>,
    edit: Edit,
    decoded: u64,
}

impl WindowReader {
    pub fn open(path: &Path, exclude: &[u16]) -> Result<WindowReader, MediaError> {
        let format = open_format(path)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| MediaError::Unsupported("no audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| MediaError::Unsupported("no audio track".into()))?
            .clone();
        let decoder = new_decoder(&params)?;
        let (track_id, time_base) = (track.id, track.time_base);
        let rate = params
            .sample_rate
            .filter(|rate| *rate > 0)
            .ok_or_else(|| MediaError::Unsupported("the file does not say its rate".into()))?;
        let rate = u64::from(rate);
        let edit = edit_of(path, format.as_ref());
        Ok(WindowReader {
            format,
            decoder,
            params,
            track_id,
            time_base,
            rate,
            exclude: exclude.to_vec(),
            edit,
            decoded: 0,
        })
    }

    pub fn decoded_frames(&self) -> u64 {
        self.decoded
    }

    /// Shorter than asked when the sound ends first, where `decode` ends it.
    pub fn read(
        &mut self,
        start: u64,
        frames: u64,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, WindowError> {
        if frames > MAX_WINDOW_FRAMES {
            return Err(WindowError::TooLong);
        }
        self.decoded = 0;
        // A read queued behind another one may be cancelled before its seek.
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled.into());
        }
        let mut out = Vec::with_capacity(frames as usize);
        let end = start.saturating_add(frames);
        let delay = self.edit.delay_frames;
        while (out.len() as u64) < frames && start + (out.len() as u64) < delay {
            out.push(0.0);
        }
        if out.len() as u64 == frames {
            return Ok(out);
        }
        // From here on, positions are frames of the decoder, before the edit.
        let from = start + out.len() as u64 - delay + self.edit.skip_frames;
        let to = end - delay + self.edit.skip_frames;
        if !self.seek(from.saturating_sub(PREROLL_FRAMES))? {
            return Ok(out);
        }
        let mut samples: Vec<f32> = Vec::new();
        let mut mix: Option<(usize, Mix)> = None;
        let mut next = from;
        while next < to {
            if cancel.load(Ordering::Relaxed) {
                return Err(MediaError::Cancelled.into());
            }
            // As in `decode`: a read error ends the sound, so it ends the window too.
            let Ok(Some(packet)) = self.format.next_packet() else {
                break;
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let (pts, trim) = (packet.pts.get(), packet.trim_start.get());
            let valid = self.frames_of(packet.dur.get());
            let placed = |units: i64| u64::try_from(units).ok().map(|units| self.frames_of(units));
            let (plain, after_trim) = (placed(pts), placed(pts.saturating_add_unsigned(trim)));
            let buffer = match self.decoder.decode(&packet) {
                Ok(buffer) => buffer,
                Err(Error::DecodeError(_)) => continue,
                Err(Error::IoError(_)) => break,
                Err(error) => return Err(MediaError::Decode(error.to_string()).into()),
            };
            let count = buffer.frames() as u64;
            self.decoded += count;
            // MP3 and Vorbis drop the delay `trim_start` names; AAC and FLAC hand it over.
            let trimmed = trim > 0 && count <= valid;
            let Some(at) = (if trimmed { after_trim } else { plain }) else {
                continue;
            };
            if count == 0 {
                continue;
            }
            if at + count <= next {
                continue;
            }
            if at > next {
                return Err(WindowError::Gap(next));
            }
            let channels = buffer.spec().channels().count();
            samples.resize(buffer.samples_interleaved(), 0.0);
            buffer.copy_to_slice_interleaved(&mut samples);
            if mix.as_ref().is_none_or(|(of, _)| *of != channels) {
                mix = Some((channels, Mix::new(channels as u16, &self.exclude)));
            }
            let Some((_, mix)) = &mix else { continue };
            let skip = (next - at) as usize;
            let take = ((to - next) as usize).min(count as usize - skip);
            for frame in samples.chunks_exact(channels).skip(skip).take(take) {
                out.push(mix.of(frame));
            }
            next += take as u64;
        }
        Ok(out)
    }

    /// False past the end of the sound.
    fn seek(&mut self, frame: u64) -> Result<bool, MediaError> {
        let to = SeekTo::Timestamp {
            ts: self.timestamp_of(frame),
            track_id: self.track_id,
        };
        match self.format.seek(SeekMode::Accurate, to) {
            Ok(_) => {}
            Err(Error::SeekError(SeekErrorKind::OutOfRange)) => return Ok(false),
            Err(error) => return Err(MediaError::Decode(error.to_string())),
        }
        // `reset` leaves some of an AAC decoder's state: a new one decodes as `decode` does.
        self.decoder = new_decoder(&self.params)?;
        Ok(true)
    }

    fn frames_of(&self, units: u64) -> u64 {
        let Some(base) = self.time_base else {
            return units;
        };
        let (numer, denom) = (u128::from(base.numer.get()), u128::from(base.denom.get()));
        // To the nearest: a time base of 1/90000 does not fall on frames of 44.1 kHz.
        ((u128::from(units) * numer * u128::from(self.rate) + denom / 2) / denom) as u64
    }

    fn timestamp_of(&self, frame: u64) -> Timestamp {
        let Some(base) = self.time_base else {
            return Timestamp::new(frame as i64);
        };
        let (numer, denom) = (u128::from(base.numer.get()), u128::from(base.denom.get()));
        Timestamp::new((u128::from(frame) * denom / (numer * u128::from(self.rate))) as i64)
    }
}

fn new_decoder(params: &AudioCodecParameters) -> Result<Box<dyn AudioDecoder>, MediaError> {
    symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|error: Error| MediaError::Unsupported(error.to_string()))
}

pub fn read_window(
    path: &Path,
    exclude: &[u16],
    start: u64,
    frames: u64,
    cancel: &AtomicBool,
) -> Result<Vec<f32>, WindowError> {
    WindowReader::open(path, exclude)?.read(start, frames, cancel)
}

/// Each whole bucket of `peaks` in the window must have the same lowest and highest value, to
/// the bit. Only the extremes are compared: silence, a steady tone, or a shift much smaller than
/// a bucket can pass misplaced. It catches an encoder delay or a wrong seek in real music.
pub fn check_window(start: u64, samples: &[f32], peaks: &Peaks) -> Result<(), WindowError> {
    let size = u64::from(peaks.frames_per_bucket.max(1));
    let first = start.div_ceil(size);
    let last = start.saturating_add(samples.len() as u64) / size;
    if first >= last {
        return Err(WindowError::Unchecked);
    }
    for bucket in first..last {
        let index = bucket as usize;
        let (Some(&low), Some(&high)) = (peaks.min.get(index), peaks.max.get(index)) else {
            return Err(WindowError::Mismatch(index));
        };
        let from = (bucket * size - start) as usize;
        let values = &samples[from..from + size as usize];
        let min = values.iter().copied().fold(f32::MAX, f32::min);
        let max = values.iter().copied().fold(f32::MIN, f32::max);
        if min.to_bits() != low.to_bits() || max.to_bits() != high.to_bits() {
            return Err(WindowError::Mismatch(index));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tone() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/audio/tone.wav")
    }

    #[test]
    fn an_edit_puts_its_silence_first_and_skips_the_frames_it_drops() {
        let go = AtomicBool::new(false);
        let plain = read_window(&tone(), &[], 0, 4_000, &go).unwrap();
        let mut reader = WindowReader::open(&tone(), &[]).unwrap();
        reader.edit = Edit {
            skip_frames: 100,
            delay_frames: 50,
        };
        let edited = reader.read(0, 1_000, &go).unwrap();
        assert!(edited[..50].iter().all(|value| *value == 0.0));
        assert_eq!(edited[50..], plain[100..1_050]);
        let later = reader.read(2_000, 1_000, &go).unwrap();
        assert_eq!(later, plain[2_050..3_050]);
        let across = reader.read(30, 40, &go).unwrap();
        assert!(across[..20].iter().all(|value| *value == 0.0));
        assert_eq!(across[20..], plain[100..120]);
    }
}
