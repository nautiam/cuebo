use std::fmt;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::elst::{audio_edit_at, Edit};

// Silence for an edit's delay goes to the sink in blocks of this many frames.
const SILENCE_FRAMES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaInfo {
    pub sample_rate: u32,
    pub channels: u16,
    /// Frames actually decoded, which for a damaged file is less than its header claims.
    pub frames: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MediaError {
    Io(String),
    Unsupported(String),
    Decode(String),
    /// No audio track, or one that holds no audio.
    NoAudio,
    Cancelled,
    CacheDiskFull,
    TooLong {
        limit_seconds: u64,
    },
    /// Longer than can be held in memory, and the file gives no length to cache it by.
    NoLength {
        limit_seconds: u64,
    },
    Cache(CacheFault, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheFault {
    Read,
    TooLarge,
    Write,
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MediaError::Io(reason)
            | MediaError::Unsupported(reason)
            | MediaError::Decode(reason)
            | MediaError::Cache(_, reason) => f.write_str(reason),
            MediaError::NoAudio => f.write_str("the file contains no audio"),
            MediaError::Cancelled => f.write_str("cancelled"),
            MediaError::CacheDiskFull => f.write_str("not enough disk space for the cache"),
            MediaError::TooLong { limit_seconds } => {
                write!(f, "longer than {}", duration_text(*limit_seconds))
            }
            MediaError::NoLength { limit_seconds } => write!(
                f,
                "the file does not give its length and is longer than {}: save it again as FLAC",
                duration_text(*limit_seconds)
            ),
        }
    }
}

fn duration_text(seconds: u64) -> String {
    let (count, unit) = if seconds.is_multiple_of(3600) {
        (seconds / 3600, "hour")
    } else if seconds.is_multiple_of(60) {
        (seconds / 60, "minute")
    } else {
        (seconds, "second")
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}

impl std::error::Error for MediaError {}

/// Decodes the whole file, handing each block of interleaved f32 samples to `sink` along with
/// the channel count and the sample rate.
pub fn decode(
    path: &Path,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(&[f32], u16, u32),
) -> Result<MediaInfo, MediaError> {
    decode_frames(path, cancel, &mut |block, channels, rate, _| {
        sink(block, channels, rate)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: Option<u64>,
}

/// What the header says, without decoding.
pub fn probe(path: &Path) -> Result<Probe, MediaError> {
    let format = open_format(path)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(MediaError::NoAudio)?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(MediaError::NoAudio)?;
    let unknown = || MediaError::Unsupported("the file does not say its rate or channels".into());
    let edit = edit_of(path, format.as_ref(), params.sample_rate);
    Ok(Probe {
        sample_rate: params.sample_rate.ok_or_else(unknown)?,
        channels: params.channels.as_ref().ok_or_else(unknown)?.count() as u16,
        frames: track.num_frames.map(|frames| edited_length(frames, edit)),
    })
}

/// A damaged or missing edit list leaves the sound as symphonia decodes it.
pub(crate) fn edit_of(path: &Path, format: &dyn FormatReader, rate: Option<u32>) -> Edit {
    let Some(rate) = rate.filter(|_| format.format_info().short_name == "isomp4") else {
        return Edit::default();
    };
    File::open(path)
        .ok()
        .and_then(|mut file| audio_edit_at(&mut file, rate).ok().flatten())
        .unwrap_or_default()
}

fn edited_length(frames: u64, edit: Edit) -> u64 {
    frames
        .saturating_sub(edit.skip_frames)
        .saturating_add(edit.delay_frames)
}

pub(crate) fn open_format(path: &Path) -> Result<Box<dyn FormatReader>, MediaError> {
    let file = File::open(path).map_err(|error| MediaError::Io(error.to_string()))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        hint.with_extension(extension);
    }
    symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| MediaError::Unsupported(error.to_string()))
}

/// A block as `decode` gives it, then the length the file's header gives, if any: a guess for a
/// damaged file.
pub type FramesSink<'a> = dyn FnMut(&[f32], u16, u32, Option<u64>) + 'a;

/// As `decode`, with the length the header gives.
pub fn decode_frames(
    path: &Path,
    cancel: &AtomicBool,
    sink: &mut FramesSink<'_>,
) -> Result<MediaInfo, MediaError> {
    let unsupported = |error: Error| MediaError::Unsupported(error.to_string());
    let mut format = open_format(path)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(MediaError::NoAudio)?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(MediaError::NoAudio)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(unsupported)?;
    let track_id = track.id;
    let edit = edit_of(path, format.as_ref(), params.sample_rate);
    let expected = track.num_frames.map(|frames| edited_length(frames, edit));
    let mut skip = edit.skip_frames;
    let mut delay = edit.delay_frames;

    let mut layout: Option<(u32, u16)> = None;
    // Packets that would not decode: with no audio at all, the file is damaged, not silent.
    let mut undecoded = false;
    let mut frames = 0u64;
    let mut samples: Vec<f32> = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        // A read error mid-file (a cut-off download) ends the audio; what came before stands.
        let Ok(Some(packet)) = format.next_packet() else {
            break;
        };
        if packet.track_id != track_id {
            continue;
        }
        let buffer = match decoder.decode(&packet) {
            Ok(buffer) => buffer,
            Err(Error::DecodeError(_)) => {
                undecoded = true;
                continue;
            }
            Err(Error::IoError(_)) => break,
            Err(error) => return Err(MediaError::Decode(error.to_string())),
        };
        if buffer.frames() == 0 {
            continue;
        }
        let spec = buffer.spec();
        let block_layout = (spec.rate(), spec.channels().count() as u16);
        match layout {
            None => layout = Some(block_layout),
            Some(first) if first != block_layout => {
                return Err(MediaError::Unsupported(
                    "sample rate or channel count changes inside the file".into(),
                ));
            }
            Some(_) => {}
        }
        samples.resize(buffer.samples_interleaved(), 0.0);
        buffer.copy_to_slice_interleaved(&mut samples);
        let channels = usize::from(block_layout.1);
        let dropped = skip.min(buffer.frames() as u64);
        skip -= dropped;
        let block = &samples[dropped as usize * channels..];
        if block.is_empty() {
            continue;
        }
        if delay > 0 {
            let silence = vec![0.0; SILENCE_FRAMES.min(delay as usize) * channels];
            while delay > 0 {
                if cancel.load(Ordering::Relaxed) {
                    return Err(MediaError::Cancelled);
                }
                let run = (delay as usize).min(SILENCE_FRAMES);
                sink(
                    &silence[..run * channels],
                    block_layout.1,
                    block_layout.0,
                    expected,
                );
                delay -= run as u64;
                frames += run as u64;
            }
        }
        sink(block, block_layout.1, block_layout.0, expected);
        frames += (block.len() / channels) as u64;
    }

    match layout {
        Some((sample_rate, channels)) => Ok(MediaInfo {
            sample_rate,
            channels,
            frames,
        }),
        None if undecoded => Err(MediaError::Decode(
            "no packet of the audio track could be decoded".into(),
        )),
        None => Err(MediaError::NoAudio),
    }
}
