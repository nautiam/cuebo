//! A track's music with its LTC written to a WAV file, as the engine would play them.

use std::fs::File;
use std::io::{BufWriter, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use cuebo_media::{MediaError, MediaInfo};

use crate::media::{music_channels, MusicLayout};
use timecode::ltc::{dbfs_to_amplitude, render_ltc};
use timecode::FrameRate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportLayout {
    LtcOnly,
    LtcLeft,
    LtcRight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportJob {
    pub media_path: PathBuf,
    /// The track's length in samples of the file, as the interface knows it; 0 when unknown.
    pub frames: u64,
    pub pre_roll_samples: u64,
    pub frame_rate: FrameRate,
    pub offset_frames: u64,
    /// Channels of the file that carry LTC, left out of the music.
    pub ltc_channels: Vec<u16>,
    pub layout: ExportLayout,
    pub ltc_level_dbfs: f32,
    pub out_path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportDone {
    pub sample_rate: u32,
    pub samples: u64,
}

#[derive(Debug, PartialEq)]
pub enum ExportError {
    Cancelled,
    /// The media file is not there.
    NotFound,
    Media(MediaError),
    Io(String),
    /// Past the 4 GB a WAV file's 32-bit sizes can hold.
    TooLarge,
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::Cancelled => f.write_str("cancelled"),
            ExportError::NotFound => f.write_str("the media file is not there"),
            ExportError::Media(error) => error.fmt(f),
            ExportError::Io(reason) => f.write_str(reason),
            ExportError::TooLarge => {
                f.write_str("the file would pass the 4 GB a WAV file can hold")
            }
        }
    }
}

impl std::error::Error for ExportError {}

/// Writes to a temporary file beside `job.out_path` and renames it once complete, so a cancel or
/// an error leaves nothing behind. `progress` gets 0 first and 1 once every sample is written;
/// a cancel after that comes too late.
pub fn export_audio(
    job: &ExportJob,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64),
) -> Result<ExportDone, ExportError> {
    export_with_sync(
        job,
        cancel,
        progress,
        SYNC_EVERY_BYTES,
        &mut |file, flush| match flush {
            Flush::Part => file.sync_data(),
            Flush::End => file.sync_all(),
        },
    )
}

// A show machine may record or save to the same disk: never leave much unwritten for it to wait on.
const SYNC_EVERY_BYTES: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flush {
    Part,
    End,
}

fn export_with_sync(
    job: &ExportJob,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64),
    sync_every: u64,
    sync: &mut dyn FnMut(&File, Flush) -> std::io::Result<()>,
) -> Result<ExportDone, ExportError> {
    // The decoder folds a missing file into its other read errors.
    if let Err(error) = std::fs::metadata(&job.media_path) {
        if error.kind() == std::io::ErrorKind::NotFound {
            return Err(ExportError::NotFound);
        }
    }
    let frames = job.pre_roll_samples.saturating_add(job.frames);
    if !fits_in_wav(frames, channels_of(job.layout)) {
        return Err(ExportError::TooLarge);
    }
    let folder = match job.out_path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let mut builder = tempfile::Builder::new();
    builder.prefix(".cuebo-export-").suffix(".part");
    // tempfile makes 0600 files; a saved WAV gets the umask like any other new file.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let temp = builder.tempfile_in(folder).map_err(io_error)?;
    let mut source = |stop: &AtomicBool, sink: &mut dyn FnMut(&[f32], u16, u32)| {
        cuebo_media::decode(&job.media_path, stop, sink)
    };
    let (done, _) = write_export(
        job,
        &mut source,
        BufWriter::new(Paced {
            file: temp.as_file(),
            every: sync_every,
            unsynced: 0,
            sync,
        }),
        cancel,
        progress,
    )?;
    if cancel.load(Ordering::Relaxed) {
        return Err(ExportError::Cancelled);
    }
    // The last flush cannot be cancelled, so it is not progress.
    progress(1.0);
    sync(temp.as_file(), Flush::End).map_err(io_error)?;
    temp.persist(&job.out_path)
        .map_err(|error| io_error(error.error))?;
    Ok(done)
}

/// Hands the file to `sync` every `every` bytes, so the disk takes the export a piece at a time.
struct Paced<'a> {
    file: &'a File,
    every: u64,
    unsynced: u64,
    sync: &'a mut dyn FnMut(&File, Flush) -> std::io::Result<()>,
}

impl Write for Paced<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.file.write(buf)?;
        self.unsynced += written as u64;
        if self.unsynced >= self.every {
            (self.sync)(self.file, Flush::Part)?;
            self.unsynced = 0;
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Paced<'_> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}

// The 24-bit header: RIFF, WAVEFORMATEXTENSIBLE and the data chunk's own header.
const WAV_HEADER_BYTES: u64 = 68;

pub fn wav_data_bytes(frames: u64, channels: u16) -> u64 {
    frames.saturating_mul(u64::from(channels) * 3)
}

// hound keeps the sizes in u32 and wraps past them without an error.
fn fits_in_wav(frames: u64, channels: u16) -> bool {
    wav_data_bytes(frames, channels).saturating_add(WAV_HEADER_BYTES) <= u64::from(u32::MAX)
}

fn channels_of(layout: ExportLayout) -> u16 {
    if layout == ExportLayout::LtcOnly {
        1
    } else {
        2
    }
}

fn io_error(error: impl ToString) -> ExportError {
    ExportError::Io(error.to_string())
}

type Source<'a> =
    dyn FnMut(&AtomicBool, &mut dyn FnMut(&[f32], u16, u32)) -> Result<MediaInfo, MediaError> + 'a;

const CHUNK: usize = 4_096;
// Progress below 1 until every sample is written, even when the length was underestimated.
const MAX_PROGRESS_BEFORE_DONE: f64 = 0.999;

struct Output<W: Write + Seek> {
    pending: Option<W>,
    wav: Option<hound::WavWriter<W>>,
    layout: ExportLayout,
    frame_rate: FrameRate,
    offset_frames: u64,
    ltc_channels: Vec<u16>,
    amplitude: f32,
    rate: u32,
    /// Engine position of the next sample: the pre-roll counts up from below zero.
    position: i64,
    ltc: Vec<f32>,
    largest: usize,
    /// Frames written so far, for a track longer than the interface said.
    written: u64,
}

impl<W: Write + Seek> Output<W> {
    fn start(&mut self, rate: u32) -> Result<(), ExportError> {
        let Some(out) = self.pending.take() else {
            return Ok(());
        };
        let spec = hound::WavSpec {
            channels: channels_of(self.layout),
            sample_rate: rate,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        self.wav = Some(hound::WavWriter::new(out, spec).map_err(io_error)?);
        self.rate = rate;
        while self.position < 0 {
            let frames = CHUNK.min(self.position.unsigned_abs() as usize);
            self.write(frames, |_| 0.0)?;
        }
        Ok(())
    }

    fn write(&mut self, frames: usize, music: impl Fn(usize) -> f32) -> Result<(), ExportError> {
        self.written += frames as u64;
        if !fits_in_wav(self.written, channels_of(self.layout)) {
            return Err(ExportError::TooLarge);
        }
        if self.ltc.len() < frames {
            self.ltc.resize(frames, 0.0);
            self.largest = self.largest.max(self.ltc.capacity());
        }
        let ltc = &mut self.ltc[..frames];
        render_ltc(
            ltc,
            self.position,
            self.offset_frames,
            self.rate,
            self.frame_rate,
            self.amplitude,
        );
        let wav = self.wav.as_mut().expect("started");
        for (i, &ltc) in ltc.iter().enumerate() {
            let (ltc, music) = (pcm24(ltc), pcm24(music(i)));
            match self.layout {
                ExportLayout::LtcOnly => wav.write_sample(ltc),
                ExportLayout::LtcLeft => {
                    wav.write_sample(ltc).and_then(|_| wav.write_sample(music))
                }
                ExportLayout::LtcRight => {
                    wav.write_sample(music).and_then(|_| wav.write_sample(ltc))
                }
            }
            .map_err(io_error)?;
        }
        self.position += frames as i64;
        Ok(())
    }

    fn music(&mut self, block: &[f32], channels: u16) -> Result<(), ExportError> {
        // The engine's music, mixed to mono as a Track Audio Mono channel plays it.
        let layout = music_channels(channels, &self.ltc_channels);
        let channels = usize::from(channels.max(1));
        for piece in block.chunks(CHUNK * channels) {
            self.write(piece.len() / channels, |i| {
                let frame = &piece[i * channels..];
                match layout {
                    MusicLayout::Stereo(l, r) => {
                        (frame[usize::from(l)] + frame[usize::from(r)]) / 2.0
                    }
                    MusicLayout::Mono(c) => frame[usize::from(c)],
                    MusicLayout::Silent => 0.0,
                }
            })?;
        }
        Ok(())
    }
}

fn pcm24(sample: f32) -> i32 {
    (sample * 8_388_608.0)
        .round()
        .clamp(-8_388_608.0, 8_388_607.0) as i32
}

/// Also reports the largest working buffer, in samples.
fn write_export<W: Write + Seek>(
    job: &ExportJob,
    source: &mut Source<'_>,
    out: W,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64),
) -> Result<(ExportDone, usize), ExportError> {
    let pre_roll = i64::try_from(job.pre_roll_samples).map_err(io_error)?;
    let mut output = Output {
        pending: Some(out),
        wav: None,
        layout: job.layout,
        frame_rate: job.frame_rate,
        offset_frames: job.offset_frames,
        ltc_channels: job.ltc_channels.clone(),
        amplitude: if job.ltc_level_dbfs.is_finite() {
            dbfs_to_amplitude(job.ltc_level_dbfs.min(0.0))
        } else {
            0.0
        },
        rate: 0,
        position: -pre_roll,
        ltc: Vec::new(),
        largest: 0,
        written: 0,
    };
    let total = job.pre_roll_samples + job.frames;
    let mut reported = 0.0;
    progress(reported);

    let stop = AtomicBool::new(false);
    let mut failure = None;
    let decoded = source(&stop, &mut |block, channels, rate| {
        if failure.is_some() || cancel.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let written = output
            .start(rate)
            .and_then(|_| output.music(block, channels));
        if let Err(error) = written {
            failure = Some(error);
            stop.store(true, Ordering::Relaxed);
            return;
        }
        if job.frames > 0 {
            let done = (output.position + pre_roll) as f64 / total as f64;
            let fraction = done.min(MAX_PROGRESS_BEFORE_DONE);
            if fraction > reported {
                reported = fraction;
                progress(fraction);
            }
        }
    });
    if let Some(error) = failure {
        return Err(error);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(ExportError::Cancelled);
    }
    let info = decoded.map_err(ExportError::Media)?;
    output.start(info.sample_rate)?;
    let samples = (output.position + pre_roll) as u64;
    let largest = output.largest;
    output
        .wav
        .take()
        .expect("started")
        .finalize()
        .map_err(io_error)?;
    Ok((
        ExportDone {
            sample_rate: output.rate,
            samples,
        },
        largest,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, SeekFrom};
    use timecode::ltc::LtcDecoder;
    use timecode::{frame_at_sample, wrap_frame, Timecode};

    const FULL_SCALE: f32 = 8_388_608.0;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/audio")
            .join(name)
    }

    fn stereo_wav(dir: &Path, rate: u32, frames: usize) -> PathBuf {
        let path = dir.join(format!("stereo-{rate}.wav"));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for frame in 0..frames {
            let t = frame as f32 / rate as f32;
            writer
                .write_sample((f32::sin(t * 440.0 * std::f32::consts::TAU) * 12_000.0) as i16)
                .unwrap();
            writer
                .write_sample(
                    (f32::sin(t * 97.0 * std::f32::consts::TAU) * 9_000.0 - 3_000.0) as i16,
                )
                .unwrap();
        }
        writer.finalize().unwrap();
        path
    }

    fn job(media: PathBuf, out: PathBuf, layout: ExportLayout) -> ExportJob {
        ExportJob {
            media_path: media,
            frames: 0,
            pre_roll_samples: 2 * 48_000,
            frame_rate: FrameRate::F30,
            offset_frames: 3600 * 30,
            ltc_channels: Vec::new(),
            layout,
            ltc_level_dbfs: -18.0,
            out_path: out,
        }
    }

    fn run(job: &ExportJob) -> ExportDone {
        export_audio(job, &AtomicBool::new(false), &mut |_| {}).unwrap()
    }

    struct Written {
        rate: u32,
        channels: Vec<Vec<i32>>,
    }

    fn read(path: &Path) -> Written {
        let mut reader = hound::WavReader::open(path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.bits_per_sample, 24);
        assert_eq!(spec.sample_format, hound::SampleFormat::Int);
        let count = usize::from(spec.channels);
        let mut channels = vec![Vec::new(); count];
        for (i, sample) in reader.samples::<i32>().enumerate() {
            channels[i % count].push(sample.unwrap());
        }
        Written {
            rate: spec.sample_rate,
            channels,
        }
    }

    /// The source decoded the way the engine reads it: interleaved, with its channel count.
    fn decoded(path: &Path) -> (Vec<f32>, usize, u32) {
        let mut samples = Vec::new();
        let mut layout = (0, 0);
        cuebo_media::decode(
            path,
            &AtomicBool::new(false),
            &mut |block, channels, rate| {
                samples.extend_from_slice(block);
                layout = (usize::from(channels), rate);
            },
        )
        .unwrap();
        (samples, layout.0, layout.1)
    }

    fn mono_mix(path: &Path) -> Vec<f32> {
        let (samples, channels, _) = decoded(path);
        samples
            .chunks_exact(channels)
            .map(|frame| {
                if channels == 1 {
                    frame[0]
                } else {
                    (frame[0] + frame[1]) / 2.0
                }
            })
            .collect()
    }

    fn to_i24(sample: f32) -> i32 {
        (sample * FULL_SCALE) as i32
    }

    fn ltc_frames(samples: &[i32], rate: u32) -> Vec<Timecode> {
        let ltc = samples.iter().map(|&s| s as f32 / FULL_SCALE);
        // Every LTC bit starts with a transition: a sample of the other level on each side lets
        // the decoder see the first and last bits.
        let first = ltc.clone().find(|s| s.abs() > 0.0).unwrap();
        let last = ltc.clone().rev().find(|s| s.abs() > 0.0).unwrap();
        let signal: Vec<f32> = std::iter::once(-first)
            .chain(ltc)
            .chain(std::iter::once(-last))
            .collect();
        LtcDecoder::new(rate)
            .push(&signal)
            .into_iter()
            .map(|frame| frame.timecode)
            .collect()
    }

    fn assert_consecutive(frames: &[Timecode], first: u64, last: u64, rate: FrameRate) {
        let numbers: Vec<u64> = frames
            .iter()
            .map(|tc| tc.to_frame_number(rate).unwrap())
            .collect();
        assert_eq!(numbers.first(), Some(&first), "first frame");
        assert_eq!(numbers.last(), Some(&last), "last frame");
        for pair in numbers.windows(2) {
            assert_eq!(
                pair[1],
                wrap_frame(pair[0] as i64 + 1, rate),
                "gap after {}",
                pair[0]
            );
        }
    }

    fn frame_of(tc: &str, rate: FrameRate) -> u64 {
        Timecode::parse(tc, rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap()
    }

    /// The frame that holds the last music sample.
    fn last_frame(job: &ExportJob, music: u64, rate: u32) -> u64 {
        let last = frame_at_sample(music as i64 - 1, rate, job.frame_rate);
        wrap_frame(job.offset_frames as i64 + last, job.frame_rate)
    }

    #[test]
    fn ltc_only_decodes_frame_by_frame() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("ltc.wav");
        let job = job(fixture("tone.wav"), out.clone(), ExportLayout::LtcOnly);
        let done = run(&job);
        assert_eq!(
            done,
            ExportDone {
                sample_rate: 48_000,
                samples: 2 * 48_000 + 48_000
            }
        );

        let written = read(&out);
        assert_eq!(written.channels.len(), 1);
        assert_eq!(written.channels[0].len(), 3 * 48_000);
        let frames = ltc_frames(&written.channels[0], 48_000);
        assert_consecutive(
            &frames,
            frame_of("00:59:58:00", FrameRate::F30),
            last_frame(&job, 48_000, 48_000),
            FrameRate::F30,
        );
    }

    #[test]
    fn ltc_matches_the_engine_sample_for_sample() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("ltc.wav");
        let mut job = job(fixture("tone.wav"), out.clone(), ExportLayout::LtcOnly);
        job.frame_rate = FrameRate::F2997Df;
        job.offset_frames = 12_345;
        job.pre_roll_samples = 7_777;
        job.ltc_level_dbfs = -6.0;
        run(&job);

        let written = read(&out);
        let mut engine = vec![0.0; 7_777 + 48_000];
        render_ltc(
            &mut engine,
            -7_777,
            12_345,
            48_000,
            FrameRate::F2997Df,
            dbfs_to_amplitude(-6.0),
        );
        assert_eq!(written.channels[0].len(), engine.len());
        for (i, (&got, &want)) in written.channels[0].iter().zip(&engine).enumerate() {
            assert!(
                (got - to_i24(want)).abs() <= 1,
                "sample {i}: {got} vs {}",
                to_i24(want)
            );
        }
    }

    #[test]
    fn left_and_right_put_ltc_on_the_named_side() {
        let dir = tempfile::tempdir().unwrap();
        let only = dir.path().join("only.wav");
        run(&job(
            fixture("tone.wav"),
            only.clone(),
            ExportLayout::LtcOnly,
        ));
        let ltc = read(&only).channels.remove(0);

        for (layout, ltc_side) in [(ExportLayout::LtcLeft, 0), (ExportLayout::LtcRight, 1)] {
            let out = dir.path().join(format!("{layout:?}.wav"));
            run(&job(fixture("tone.wav"), out.clone(), layout));
            let written = read(&out);
            assert_eq!(written.channels.len(), 2);
            assert_eq!(written.channels[ltc_side], ltc, "{layout:?}");
            assert_ne!(written.channels[1 - ltc_side], ltc, "{layout:?}");
        }
    }

    #[test]
    fn music_is_the_mono_mix() {
        let dir = tempfile::tempdir().unwrap();
        let media = stereo_wav(dir.path(), 48_000, 24_000);
        let out = dir.path().join("right.wav");
        run(&job(media.clone(), out.clone(), ExportLayout::LtcRight));

        let music = &read(&out).channels[0];
        let pre_roll = 2 * 48_000;
        assert!(music[..pre_roll].iter().all(|&s| s == 0), "silent pre-roll");
        let mix = mono_mix(&media);
        assert_eq!(music.len() - pre_roll, mix.len());
        for (i, (&got, &want)) in music[pre_roll..].iter().zip(&mix).enumerate() {
            assert!(
                (got - to_i24(want)).abs() <= 1,
                "sample {i}: {got} vs {}",
                to_i24(want)
            );
        }
    }

    // An MP3 usually starts with encoder padding that a decoder may drop or keep. The export reads
    // the file through the same `cuebo_media::decode` the engine plays from, so whatever it keeps
    // or drops, the music in the file is what the engine plays, and cues land where they sound.
    #[test]
    fn an_mp3_exports_the_music_the_engine_plays() {
        let dir = tempfile::tempdir().unwrap();
        let media = fixture("tone.mp3");
        let out = dir.path().join("mp3.wav");
        let job = job(media.clone(), out.clone(), ExportLayout::LtcLeft);
        let done = run(&job);

        let (_, _, rate) = decoded(&media);
        let mix = mono_mix(&media);
        assert!(!mix.is_empty(), "the decoder returned no music");
        let pre_roll = job.pre_roll_samples as usize;
        assert_eq!(done.sample_rate, rate);
        assert_eq!(done.samples as usize, pre_roll + mix.len());

        let written = read(&out);
        assert_eq!(written.rate, rate);
        let music = &written.channels[1];
        assert_eq!(music.len(), pre_roll + mix.len());
        assert!(music[..pre_roll].iter().all(|&s| s == 0), "silent pre-roll");
        for (i, (&got, &want)) in music[pre_roll..].iter().zip(&mix).enumerate() {
            assert!(
                (got - to_i24(want)).abs() <= 1,
                "sample {i}: {got} vs {}",
                to_i24(want)
            );
        }
    }

    #[test]
    fn an_mp3_export_starts_its_ltc_at_the_first_sample() {
        let dir = tempfile::tempdir().unwrap();
        let media = fixture("tone.mp3");
        let out = dir.path().join("mp3-ltc.wav");
        let job = job(media.clone(), out.clone(), ExportLayout::LtcLeft);
        run(&job);

        let (_, _, rate) = decoded(&media);
        let music = mono_mix(&media).len() as u64;
        let written = read(&out);
        let frames = ltc_frames(&written.channels[0], rate);
        // The first frame is the offset minus the pre-roll, as with a WAV file.
        assert_consecutive(
            &frames,
            frame_of("00:59:58:00", FrameRate::F30),
            last_frame(&job, music, rate),
            FrameRate::F30,
        );
        // And the first samples are the ones the engine renders from the start of the pre-roll.
        let pre_roll = job.pre_roll_samples as i64;
        let mut engine = vec![0.0; 4_800];
        render_ltc(
            &mut engine,
            -pre_roll,
            job.offset_frames,
            rate,
            job.frame_rate,
            dbfs_to_amplitude(job.ltc_level_dbfs),
        );
        for (i, (&got, &want)) in written.channels[0].iter().zip(&engine).enumerate() {
            assert!(
                (got - to_i24(want)).abs() <= 1,
                "sample {i}: {got} vs {}",
                to_i24(want)
            );
        }
    }

    #[test]
    fn export_leaves_the_ltc_channel_out_of_the_music() {
        let dir = tempfile::tempdir().unwrap();
        let media = stereo_wav(dir.path(), 48_000, 24_000);
        let (samples, channels, _) = decoded(&media);
        let left: Vec<f32> = samples
            .chunks_exact(channels)
            .map(|frame| frame[0])
            .collect();
        let out = dir.path().join("left.wav");
        let mut job = job(media, out.clone(), ExportLayout::LtcLeft);
        job.ltc_channels = vec![1];
        run(&job);

        let music = &read(&out).channels[1];
        let pre_roll = 2 * 48_000;
        assert_eq!(music.len() - pre_roll, left.len());
        for (i, (&got, &want)) in music[pre_roll..].iter().zip(&left).enumerate() {
            assert!(
                (got - to_i24(want)).abs() <= 1,
                "sample {i}: {got} vs {}",
                to_i24(want)
            );
        }

        job.ltc_channels = vec![0, 1];
        run(&job);
        assert!(
            read(&out).channels[1].iter().all(|&s| s == 0),
            "all LTC: silent"
        );
    }

    #[test]
    fn pre_roll_wraps_past_midnight() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("ltc.wav");
        let mut job = job(fixture("tone.wav"), out.clone(), ExportLayout::LtcLeft);
        job.offset_frames = frame_of("00:00:05:00", FrameRate::F30);
        job.pre_roll_samples = 10 * 48_000;
        run(&job);

        let frames = ltc_frames(&read(&out).channels[0], 48_000);
        assert_consecutive(
            &frames,
            frame_of("23:59:55:00", FrameRate::F30),
            last_frame(&job, 48_000, 48_000),
            FrameRate::F30,
        );
    }

    #[test]
    fn the_file_keeps_its_own_sample_rate() {
        let dir = tempfile::tempdir().unwrap();
        for rate in [44_100, 96_000] {
            let media = stereo_wav(dir.path(), rate, rate as usize / 2);
            let out = dir.path().join(format!("out-{rate}.wav"));
            let mut job = job(media.clone(), out.clone(), ExportLayout::LtcLeft);
            job.pre_roll_samples = u64::from(rate);
            let done = run(&job);
            assert_eq!(done.sample_rate, rate);
            assert_eq!(done.samples, u64::from(rate) + u64::from(rate) / 2);

            let written = read(&out);
            assert_eq!(written.rate, rate);
            let frames = ltc_frames(&written.channels[0], rate);
            assert_consecutive(
                &frames,
                frame_of("00:59:59:00", FrameRate::F30),
                last_frame(&job, u64::from(rate) / 2, rate),
                FrameRate::F30,
            );
            let mix = mono_mix(&media);
            assert_eq!(written.channels[1].len() - rate as usize, mix.len());
        }
    }

    #[test]
    fn a_mono_file_exports() {
        let dir = tempfile::tempdir().unwrap();
        let media = fixture("mono-44100.wav");
        let out = dir.path().join("mono.wav");
        let mut job = job(media.clone(), out.clone(), ExportLayout::LtcLeft);
        job.pre_roll_samples = 0;
        let done = run(&job);
        assert_eq!(
            done,
            ExportDone {
                sample_rate: 44_100,
                samples: 44_100
            }
        );

        let written = read(&out);
        let mix = mono_mix(&media);
        for (i, (&got, &want)) in written.channels[1].iter().zip(&mix).enumerate() {
            assert!((got - to_i24(want)).abs() <= 1, "sample {i}");
        }
    }

    fn files_in(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }

    #[test]
    fn cancel_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.wav");
        let cancel = AtomicBool::new(false);
        let mut reports = 0;
        let result = export_audio(
            &job(fixture("tone.wav"), out, ExportLayout::LtcLeft),
            &cancel,
            &mut |_| {
                reports += 1;
                cancel.store(true, Ordering::Relaxed);
            },
        );
        assert_eq!(result, Err(ExportError::Cancelled));
        assert!(reports >= 1);
        assert_eq!(files_in(dir.path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn an_unwritable_folder_is_an_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let not_a_folder = dir.path().join("file");
        std::fs::write(&not_a_folder, b"x").unwrap();
        let result = export_audio(
            &job(
                fixture("tone.wav"),
                not_a_folder.join("out.wav"),
                ExportLayout::LtcOnly,
            ),
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert!(matches!(result, Err(ExportError::Io(_))), "{result:?}");
        assert_eq!(files_in(dir.path()), vec![not_a_folder]);
    }

    #[test]
    fn a_wav_holds_up_to_4_gb() {
        assert_eq!(wav_data_bytes(10, 2), 60);
        for channels in [1, 2] {
            let most = (u64::from(u32::MAX) - WAV_HEADER_BYTES) / (3 * u64::from(channels));
            assert!(fits_in_wav(most, channels));
            assert!(!fits_in_wav(most + 1, channels));
        }
        assert!(!fits_in_wav(u64::MAX, 2));
    }

    #[test]
    fn writing_past_4_gb_stops_with_an_error() {
        let most = (u64::from(u32::MAX) - WAV_HEADER_BYTES) / 6;
        let mut output = Output {
            pending: Some(io::Cursor::new(Vec::new())),
            wav: None,
            layout: ExportLayout::LtcLeft,
            frame_rate: FrameRate::F30,
            offset_frames: 0,
            ltc_channels: Vec::new(),
            amplitude: 0.5,
            rate: 0,
            position: 0,
            ltc: Vec::new(),
            largest: 0,
            written: most - 10,
        };
        output.start(48_000).unwrap();
        assert_eq!(output.write(10, |_| 0.0), Ok(()));
        assert_eq!(output.write(1, |_| 0.0), Err(ExportError::TooLarge));
    }

    #[test]
    fn a_file_past_4_gb_is_refused_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = job(
            fixture("tone.wav"),
            dir.path().join("out.wav"),
            ExportLayout::LtcLeft,
        );
        // 192 kHz stereo for 63 minutes: 4.35 GB.
        job.frames = 192_000 * 63 * 60;
        let mut reports = 0;
        let result = export_audio(&job, &AtomicBool::new(false), &mut |_| reports += 1);
        assert_eq!(result, Err(ExportError::TooLarge));
        assert_eq!(reports, 0);
        assert_eq!(files_in(dir.path()), Vec::<PathBuf>::new());
    }

    #[cfg(unix)]
    #[test]
    fn the_file_gets_the_mode_of_any_new_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.wav");
        run(&job(
            fixture("tone.wav"),
            out.clone(),
            ExportLayout::LtcOnly,
        ));
        let plain = dir.path().join("plain");
        std::fs::File::create(&plain).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&out), mode(&plain));
    }

    #[test]
    fn a_missing_file_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let result = export_audio(
            &job(
                dir.path().join("gone.wav"),
                dir.path().join("out.wav"),
                ExportLayout::LtcOnly,
            ),
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(result, Err(ExportError::NotFound));
        assert_eq!(files_in(dir.path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn progress_ends_at_one() {
        let dir = tempfile::tempdir().unwrap();
        for frames in [0, 48_000, 10_000] {
            let mut job = job(
                fixture("tone.wav"),
                dir.path().join("out.wav"),
                ExportLayout::LtcLeft,
            );
            job.frames = frames;
            let mut reports = Vec::new();
            export_audio(&job, &AtomicBool::new(false), &mut |f| reports.push(f)).unwrap();
            assert!(reports.len() >= 2, "{frames}: {reports:?}");
            assert!(
                reports.windows(2).all(|w| w[0] < w[1]),
                "{frames}: {reports:?}"
            );
            assert_eq!(reports.first(), Some(&0.0));
            assert_eq!(reports.last(), Some(&1.0));
            assert!(reports[..reports.len() - 1].iter().all(|&f| f < 1.0));
        }
    }

    #[test]
    fn progress_reaches_one_before_the_file_is_flushed() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = job(
            fixture("tone.wav"),
            dir.path().join("out.wav"),
            ExportLayout::LtcLeft,
        );
        job.frames = 48_000;
        let reached = std::cell::Cell::new(false);
        let mut at_end = None;
        export_with_sync(
            &job,
            &AtomicBool::new(false),
            &mut |f| reached.set(reached.get() || f >= 1.0),
            SYNC_EVERY_BYTES,
            &mut |_, flush| {
                if flush == Flush::End {
                    at_end = Some(reached.get());
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(at_end, Some(true));
    }

    #[test]
    fn flushes_to_disk_in_pieces_while_writing() {
        const EVERY: u64 = 64 * 1024;
        // BufWriter hands its buffer on whole, so a piece can pass the threshold by that much.
        const SLACK: u64 = 8 * 1024;
        let dir = tempfile::tempdir().unwrap();
        let media = stereo_wav(dir.path(), 48_000, 48_000);
        let mut job = job(media, dir.path().join("out.wav"), ExportLayout::LtcLeft);
        job.frames = 48_000;
        let mut flushes = Vec::new();
        export_with_sync(
            &job,
            &AtomicBool::new(false),
            &mut |_| {},
            EVERY,
            &mut |file, flush| {
                flushes.push((flush, file.metadata()?.len()));
                Ok(())
            },
        )
        .unwrap();
        // 3 s at 6 bytes a frame: 864 000 bytes.
        let parts = flushes.iter().filter(|(f, _)| *f == Flush::Part).count();
        assert!(parts >= 10, "{flushes:?}");
        assert_eq!(flushes.last().map(|(f, _)| *f), Some(Flush::End));
        let mut synced = 0;
        for &(_, length) in &flushes {
            assert!(length - synced <= EVERY + SLACK, "{flushes:?}");
            synced = length;
        }
    }

    /// Discards what it is given but remembers how long it is, as hound seeks back to the header.
    #[derive(Default)]
    struct Discard {
        position: u64,
        length: u64,
    }

    impl Write for Discard {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.position += buf.len() as u64;
            self.length = self.length.max(self.position);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Seek for Discard {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.position = match to {
                SeekFrom::Start(at) => at,
                SeekFrom::End(back) => self.length.saturating_add_signed(back),
                SeekFrom::Current(by) => self.position.saturating_add_signed(by),
            };
            Ok(self.position)
        }
    }

    #[test]
    fn memory_does_not_grow_with_length() {
        const BLOCK: usize = 4_096;
        const RATE: u32 = 48_000;
        let total = u64::from(RATE) * 3600;
        let block = vec![0.25_f32; BLOCK * 2];
        let mut source = |cancel: &AtomicBool, sink: &mut dyn FnMut(&[f32], u16, u32)| {
            let mut sent = 0;
            while sent < total {
                if cancel.load(Ordering::Relaxed) {
                    return Err(MediaError::Cancelled);
                }
                let frames = BLOCK.min((total - sent) as usize);
                sink(&block[..frames * 2], 2, RATE);
                sent += frames as u64;
            }
            Ok(MediaInfo {
                sample_rate: RATE,
                channels: 2,
                frames: total,
            })
        };
        let mut job = job(PathBuf::new(), PathBuf::new(), ExportLayout::LtcLeft);
        job.frames = total;
        let mut out = Discard::default();
        let (done, largest) = write_export(
            &job,
            &mut source,
            &mut out,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(done.samples, total + 2 * u64::from(RATE));
        let data = done.samples * 2 * 3;
        assert!(
            out.length > data && out.length < data + 128,
            "{} bytes",
            out.length
        );
        assert!(largest <= 4 * BLOCK * 2, "largest buffer {largest} samples");
    }
}
