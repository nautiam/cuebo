//! A track's music decoded once, at the engine's rate, to a file of raw samples.
//!
//! The file: a header (magic, format version, the key, frames, channels), zeros up to
//! `DATA_ALIGN`, then interleaved stereo f32, little-endian.

use std::fs::{self, File};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use crate::block_stream::BlockSource;
use crate::media::{music_channels, CacheFault, MediaError, MusicLayout, MAX_FILE_RATE};
use crate::stream::StreamConfig;

const MAGIC: &[u8; 8] = b"CUEBOPCM";
// Raise it whenever the decode or the resampling changes what a cache holds.
const FORMAT_VERSION: u32 = 2;
const CHANNELS: u32 = 2;
const FRAME_BYTES: u64 = 4 * CHANNELS as u64;
const DATA_ALIGN: u64 = 4096;
const WRITE_BUFFER: usize = 1 << 20;
// A live build writes all the time, so a temp file this old was left by one that died.
const STALE_TEMP: Duration = Duration::from_secs(600);
const CACHE_EXTENSION: &str = "pcm";
const TEMP_EXTENSION: &str = "tmp";

/// What the cache of a track depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheKey {
    path: PathBuf,
    size: u64,
    modified_ns: i128,
    ltc: Vec<u16>,
    rate: u32,
}

impl CacheKey {
    pub fn of(path: &Path, ltc: &[u16], rate: u32) -> Result<CacheKey, MediaError> {
        let io = |error: io::Error| MediaError::Io(error.to_string());
        let path = std::path::absolute(path).map_err(io)?;
        let meta = fs::metadata(&path).map_err(io)?;
        let modified_ns = match meta.modified().map_err(io)?.duration_since(UNIX_EPOCH) {
            Ok(after) => after.as_nanos() as i128,
            Err(before) => -(before.duration().as_nanos() as i128),
        };
        let mut ltc = ltc.to_vec();
        ltc.sort_unstable();
        ltc.dedup();
        Ok(CacheKey {
            path,
            size: meta.len(),
            modified_ns,
            ltc,
            rate,
        })
    }

    pub fn file_name(&self) -> String {
        // FNV-1a: a name that stays the same from one build of Cuebo to the next.
        let hash = self
            .bytes()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
            });
        format!("{hash:016x}.{CACHE_EXTENSION}")
    }

    fn bytes(&self) -> Vec<u8> {
        let path = self.path.as_os_str().as_encoded_bytes();
        let mut bytes = Vec::with_capacity(path.len() + 64);
        bytes.extend_from_slice(&(path.len() as u64).to_le_bytes());
        bytes.extend_from_slice(path);
        bytes.extend_from_slice(&self.size.to_le_bytes());
        bytes.extend_from_slice(&self.modified_ns.to_le_bytes());
        bytes.extend_from_slice(&(self.ltc.len() as u32).to_le_bytes());
        for channel in &self.ltc {
            bytes.extend_from_slice(&channel.to_le_bytes());
        }
        bytes.extend_from_slice(&self.rate.to_le_bytes());
        bytes
    }
}

struct Header {
    bytes: Vec<u8>,
    frames_at: usize,
    data_offset: u64,
}

impl Header {
    fn new(key: &CacheKey, frames: u64) -> Header {
        let key = key.bytes();
        let mut bytes = Vec::with_capacity(DATA_ALIGN as usize);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&key);
        let frames_at = bytes.len();
        bytes.extend_from_slice(&frames.to_le_bytes());
        bytes.extend_from_slice(&CHANNELS.to_le_bytes());
        let data_offset = (bytes.len() as u64).div_ceil(DATA_ALIGN) * DATA_ALIGN;
        bytes.resize(data_offset as usize, 0);
        Header {
            bytes,
            frames_at,
            data_offset,
        }
    }
}

/// An open cache: interleaved stereo f32.
#[derive(Debug)]
pub struct PcmCache {
    path: PathBuf,
    file: File,
    frames: u64,
    data_offset: u64,
}

impl PcmCache {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Fills `out` from frame `first` on, two samples a frame; fewer frames at the end.
    /// `scratch` is kept between calls, so that a reader that reuses it does not allocate.
    pub fn read_frames(
        &self,
        first: u64,
        out: &mut [f32],
        scratch: &mut Vec<u8>,
    ) -> io::Result<usize> {
        let wanted = (out.len() / CHANNELS as usize) as u64;
        let frames = wanted.min(self.frames.saturating_sub(first)) as usize;
        if frames == 0 {
            return Ok(0);
        }
        scratch.resize(frames * FRAME_BYTES as usize, 0);
        read_at(&self.file, scratch, self.data_offset + first * FRAME_BYTES)?;
        for (sample, le) in out.iter_mut().zip(scratch.as_chunks::<4>().0) {
            *sample = f32::from_le_bytes(*le);
        }
        Ok(frames)
    }
}

impl BlockSource for PcmCache {
    fn frames(&self) -> u64 {
        self.frames
    }

    fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize> {
        self.read_frames(first, out, scratch)
    }
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
}

#[cfg(windows)]
fn read_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match file.seek_read(buf, offset) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => {
                buf = &mut buf[read..];
                offset += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// About the size of the cache of `frames` frames.
pub fn bytes_for(frames: u64) -> u64 {
    frames
        .saturating_mul(FRAME_BYTES)
        .saturating_add(DATA_ALIGN)
}

/// The cache of `key`, if one was made whole; opening it marks it used.
pub fn open(dir: &Path, key: &CacheKey) -> Option<PcmCache> {
    if dir.as_os_str().is_empty() {
        return None;
    }
    let path = dir.join(key.file_name());
    let file = File::open(&path).ok()?;
    let expected = Header::new(key, 0);
    let mut header = vec![0u8; expected.bytes.len()];
    read_at(&file, &mut header, 0).ok()?;
    let frames_at = expected.frames_at;
    let frames = u64::from_le_bytes(header[frames_at..frames_at + 8].try_into().ok()?);
    if header != Header::new(key, frames).bytes {
        return None;
    }
    let length = frames
        .checked_mul(FRAME_BYTES)?
        .checked_add(expected.data_offset)?;
    if file.metadata().ok()?.len() != length {
        return None;
    }
    // The least used go first when the cache is over its cap.
    if let Ok(touch) = File::options().write(true).open(&path) {
        let _ = touch.set_modified(SystemTime::now());
    }
    Some(PcmCache {
        path,
        file,
        frames,
        data_offset: expected.data_offset,
    })
}

pub struct Build<'a> {
    pub cancel: &'a AtomicBool,
    /// Something plays: keep to `write_bytes_per_second`.
    pub throttled: &'a AtomicBool,
    pub progress: &'a mut (dyn FnMut(f32) + Send),
}

/// Decodes the source of `key` into its cache, and opens it.
pub fn build(
    config: &StreamConfig,
    key: &CacheKey,
    run: Build<'_>,
) -> Result<PcmCache, MediaError> {
    build_with(config, key, run, &mut |path| {
        let file = File::create_new(path)?;
        Ok(Box::new(BufWriter::with_capacity(WRITE_BUFFER, file)))
    })
}

trait CacheWriter: Write + Seek {}
impl<T: Write + Seek> CacheWriter for T {}

fn write_error(error: io::Error) -> MediaError {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => MediaError::CacheDiskFull,
        // FAT32 holds no file over 4 GiB, however much room it has.
        io::ErrorKind::FileTooLarge => MediaError::Cache(
            CacheFault::TooLarge,
            "the cache file is too large for the disk it is on".into(),
        ),
        _ => MediaError::Cache(
            CacheFault::Write,
            format!("the cache could not be written: {error}"),
        ),
    }
}

fn build_with(
    config: &StreamConfig,
    key: &CacheKey,
    run: Build<'_>,
    create: &mut dyn FnMut(&Path) -> io::Result<Box<dyn CacheWriter>>,
) -> Result<PcmCache, MediaError> {
    if !config.has_cache() {
        return Err(MediaError::Cache(
            CacheFault::Write,
            "there is no cache folder".into(),
        ));
    }
    if run.cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    let dir = &config.cache_dir;
    fs::create_dir_all(dir).map_err(write_error)?;
    let name = key.file_name();
    let (temp, writer) = create_temp(dir, &name, create)?;
    let cancel = run.cancel;
    let written = write_temp(config, key, run, writer, &temp).and_then(|()| {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        fs::rename(&temp, dir.join(&name)).map_err(write_error)
    });
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    open(dir, key).ok_or_else(|| {
        MediaError::Cache(
            CacheFault::Read,
            "the cache just made does not read back".into(),
        )
    })
}

/// A temp file only this build made, so that a failure removes nothing else.
fn create_temp(
    dir: &Path,
    name: &str,
    create: &mut dyn FnMut(&Path) -> io::Result<Box<dyn CacheWriter>>,
) -> Result<(PathBuf, Box<dyn CacheWriter>), MediaError> {
    static TEMPS: AtomicU64 = AtomicU64::new(0);
    // A pid used again after a restart may meet a temp file left before it.
    for _ in 0..1000 {
        let n = TEMPS.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(temp_name(name, std::process::id(), n));
        match create(&temp) {
            Ok(writer) => return Ok((temp, writer)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(write_error(error)),
        }
    }
    Err(MediaError::Cache(
        CacheFault::Write,
        "no name is free for a temp file in the cache".into(),
    ))
}

fn write_temp(
    config: &StreamConfig,
    key: &CacheKey,
    run: Build<'_>,
    writer: Box<dyn CacheWriter>,
    temp: &Path,
) -> Result<(), MediaError> {
    let header = Header::new(key, 0);
    let mut out = Output {
        writer,
        frames: 0,
        bytes: Vec::new(),
        pacer: Pacer::new(config.write_bytes_per_second),
        throttled: run.throttled,
    };
    out.writer.write_all(&header.bytes).map_err(write_error)?;

    let stop = AtomicBool::new(false);
    let mut refused = None;
    let mut failed: Option<MediaError> = None;
    let mut resampling: Option<Resampling> = None;
    let mut input_frames = 0u64;
    let mut reported = -1.0f32;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let progress = run.progress;
    let decoded =
        cuebo_media::decode_frames(&key.path, &stop, &mut |block, channels, rate, expected| {
            let layout = music_channels(channels, &key.ltc);
            let channels = usize::from(channels.max(1));
            if rate == 0 || rate > MAX_FILE_RATE {
                refused = Some(MediaError::Unsupported(format!(
                    "a sample rate of {rate} Hz is not supported"
                )));
                stop.store(true, Ordering::Relaxed);
                return;
            }
            let limit = (config.max_track_seconds * f64::from(rate)) as u64;
            let frames = (block.len() / channels) as u64;
            // The header's length refuses a long file before gigabytes are written for nothing.
            if input_frames + frames > limit || expected.is_some_and(|total| total > limit) {
                refused = Some(MediaError::TooLong {
                    limit_seconds: config.max_track_seconds.round() as u64,
                });
                stop.store(true, Ordering::Relaxed);
                return;
            }
            input_frames += frames;
            left.clear();
            right.clear();
            for frame in block.chunks_exact(channels) {
                let (l, r) = match layout {
                    MusicLayout::Stereo(l, r) => (frame[usize::from(l)], frame[usize::from(r)]),
                    MusicLayout::Mono(c) => (frame[usize::from(c)], frame[usize::from(c)]),
                    MusicLayout::Silent => (0.0, 0.0),
                };
                left.push(l);
                right.push(r);
            }
            let written = if rate == key.rate {
                out.write(&left, &right)
            } else {
                let stage = match &mut resampling {
                    Some(stage) => Ok(stage),
                    None => Resampling::new(rate, key.rate).map(|stage| resampling.insert(stage)),
                };
                stage.and_then(|stage| stage.push(&left, &right, &mut out))
            };
            if let Err(error) = written {
                failed = Some(error);
                stop.store(true, Ordering::Relaxed);
                return;
            }
            if let Some(total) = expected.filter(|&total| total > 0) {
                let done = (input_frames as f64 / total as f64).min(0.99) as f32;
                if done - reported >= 0.01 {
                    reported = done;
                    progress(done);
                }
            }
            if run.cancel.load(Ordering::Relaxed) {
                stop.store(true, Ordering::Relaxed);
            }
        });
    if let Some(error) = failed {
        return Err(error);
    }
    match (decoded, refused) {
        (Err(MediaError::Cancelled), Some(refusal)) => return Err(refusal),
        (other, _) => other?,
    };
    if run.cancel.load(Ordering::Relaxed) {
        return Err(MediaError::Cancelled);
    }
    if let Some(stage) = &mut resampling {
        stage.finish(input_frames, &mut out)?;
    }
    let frames = out.frames;
    let mut writer = out.writer;
    writer
        .seek(SeekFrom::Start(header.frames_at as u64))
        .and_then(|_| writer.write_all(&frames.to_le_bytes()))
        .and_then(|()| writer.flush())
        .map_err(write_error)?;
    drop(writer);
    // On disk before the name says it is whole.
    File::options()
        .write(true)
        .open(temp)
        .and_then(|file| file.sync_all())
        .map_err(write_error)?;
    progress(1.0);
    Ok(())
}

struct Output<'a> {
    writer: Box<dyn CacheWriter>,
    frames: u64,
    bytes: Vec<u8>,
    pacer: Pacer,
    throttled: &'a AtomicBool,
}

impl Output<'_> {
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), MediaError> {
        self.bytes.clear();
        for (l, r) in left.iter().zip(right) {
            self.bytes.extend_from_slice(&l.to_le_bytes());
            self.bytes.extend_from_slice(&r.to_le_bytes());
        }
        self.writer.write_all(&self.bytes).map_err(write_error)?;
        let before = self.frames * FRAME_BYTES;
        self.frames += left.len() as u64;
        self.pacer.wrote(
            before,
            self.frames * FRAME_BYTES,
            self.throttled.load(Ordering::Relaxed),
        );
        Ok(())
    }
}

struct Pacer {
    bytes_per_second: u64,
    since: Option<(Instant, u64)>,
}

impl Pacer {
    fn new(bytes_per_second: u64) -> Pacer {
        Pacer {
            bytes_per_second,
            since: None,
        }
    }

    fn wrote(&mut self, before: u64, total: u64, throttled: bool) {
        if !throttled || self.bytes_per_second == 0 {
            self.since = None;
            return;
        }
        let (start, base) = *self.since.get_or_insert((Instant::now(), before));
        let due = Duration::from_secs_f64((total - base) as f64 / self.bytes_per_second as f64);
        if let Some(early) = due.checked_sub(start.elapsed()) {
            std::thread::sleep(early);
        }
    }
}

/// The resampler of `load_media`, fed the decoder's blocks as they come.
struct Resampling {
    resampler: Fft<f32>,
    input: [Vec<f32>; 2],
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
    fn new(from: u32, to: u32) -> Result<Resampling, MediaError> {
        let resampler = Fft::<f32>::new(from as usize, to as usize, 1024, 2, FixedSync::Input)
            .map_err(|e| resample_error(&e))?;
        let delay = resampler.output_delay() as u64;
        let chunk_out = resampler.output_frames_max();
        Ok(Resampling {
            resampler,
            input: [Vec::new(), Vec::new()],
            block: vec![vec![0.0; chunk_out]; 2],
            from,
            to,
            made: 0,
            delay,
        })
    }

    fn push(&mut self, left: &[f32], right: &[f32], out: &mut Output) -> Result<(), MediaError> {
        self.input[0].extend_from_slice(left);
        self.input[1].extend_from_slice(right);
        while self.input[0].len() >= self.resampler.input_frames_next() {
            self.process(out, u64::MAX)?;
        }
        Ok(())
    }

    /// The rest, until the track is its rounded length after the resampler's delay.
    fn finish(&mut self, frames_in: u64, out: &mut Output) -> Result<(), MediaError> {
        let (from, to) = (u128::from(self.from), u128::from(self.to));
        let wanted = ((u128::from(frames_in) * to * 2 + from) / (2 * from)) as u64;
        while self.made < wanted + self.delay {
            self.process(out, wanted)?;
        }
        Ok(())
    }

    fn process(&mut self, out: &mut Output, wanted: u64) -> Result<(), MediaError> {
        let frames = self.input[0].len();
        let needed = self.resampler.input_frames_next();
        let indexing = Indexing {
            input_offset: 0,
            output_offset: 0,
            active_channels_mask: None,
            partial_len: (frames < needed).then_some(frames),
        };
        let chunk_out = self.block[0].len();
        let input =
            SequentialSliceOfVecs::new(&self.input, 2, frames).map_err(|e| resample_error(&e))?;
        let mut output = SequentialSliceOfVecs::new_mut(&mut self.block, 2, chunk_out)
            .map_err(|e| resample_error(&e))?;
        let (used, made) = self
            .resampler
            .process_into_buffer(&input, &mut output, Some(&indexing))
            .map_err(|e| resample_error(&e))?;
        for channel in &mut self.input {
            channel.drain(..used.min(frames));
        }
        let first = self.made;
        self.made += made as u64;
        // Skip the delay, and stop at the track's length.
        let start = self.delay.saturating_sub(first).min(made as u64) as usize;
        let end =
            (wanted.saturating_add(self.delay).saturating_sub(first)).min(made as u64) as usize;
        if start < end {
            out.write(&self.block[0][start..end], &self.block[1][start..end])?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    pub removed: u64,
    /// Files that should have gone and did not, held by another program.
    pub stuck: usize,
}

impl Evicted {
    pub fn into_result(self) -> io::Result<u64> {
        match self.stuck {
            0 => Ok(self.removed),
            1 => Err(io::Error::other("1 file in the cache could not be removed")),
            n => Err(io::Error::other(format!(
                "{n} files in the cache could not be removed"
            ))),
        }
    }
}

/// Removes the least used caches until the rest fit in `cap_bytes`, never one in `keep`, and
/// what a build that died left.
pub fn evict(dir: &Path, cap_bytes: u64, keep: &[&Path]) -> io::Result<Evicted> {
    evict_with(dir, cap_bytes, keep, &mut |path| fs::remove_file(path))
}

fn evict_with(
    dir: &Path,
    cap_bytes: u64,
    keep: &[&Path],
    remove: &mut dyn FnMut(&Path) -> io::Result<()>,
) -> io::Result<Evicted> {
    // A bare path would be the working folder.
    if dir.as_os_str().is_empty() {
        return Ok(Evicted::default());
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Evicted::default()),
        Err(error) => return Err(error),
    };
    let keep: Vec<_> = keep.iter().filter_map(|path| path.file_name()).collect();
    let now = SystemTime::now();
    let (mut removed, mut stuck) = (0, 0);
    let mut caches = Vec::new();
    // One file that is gone or held by another program does not stop the rest.
    // `map_while`: a listing that keeps failing must not keep the loop going.
    for entry in entries.map_while(Result::ok) {
        let name = entry.file_name();
        let Some(text) = name.to_str() else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(used) = meta.modified() else { continue };
        if !meta.is_file() {
            continue;
        }
        if is_cache_name(text) {
            caches.push((used, meta.len(), entry.path(), name));
        } else if let Some(pid) = temp_pid(text) {
            // Emptying is for a quit mid-build too: one app runs at a time, so its temp goes now.
            let stale =
                cap_bytes == 0 || now.duration_since(used).is_ok_and(|age| age >= STALE_TEMP);
            if stale && pid != std::process::id() && remove(&entry.path()).is_ok() {
                removed += meta.len();
            }
        }
    }
    caches.sort();
    let mut total: u64 = caches.iter().map(|(_, size, _, _)| size).sum();
    for (_, size, path, name) in caches {
        if total <= cap_bytes {
            break;
        }
        if keep.contains(&name.as_os_str()) {
            continue;
        }
        match remove(&path) {
            Ok(()) => removed += size,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                stuck += 1;
                continue;
            }
        }
        total -= size;
    }
    Ok(Evicted { removed, stuck })
}

fn is_hash(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_cache_name(name: &str) -> bool {
    name.strip_suffix(CACHE_EXTENSION)
        .and_then(|stem| stem.strip_suffix('.'))
        .is_some_and(is_hash)
}

fn temp_name(cache: &str, pid: u32, n: u64) -> String {
    format!("{cache}.{pid}-{n}.{TEMP_EXTENSION}")
}

/// The process that made a temp file of ours.
fn temp_pid(name: &str) -> Option<u32> {
    let rest = name.strip_suffix(TEMP_EXTENSION)?.strip_suffix('.')?;
    let (cache, rest) = rest.split_at_checked(16 + 1 + CACHE_EXTENSION.len())?;
    let (pid, n) = rest.strip_prefix('.')?.split_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    (is_cache_name(cache) && digits(n) && digits(pid)).then(|| pid.parse().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant, SystemTime};

    use crate::media::load_media;

    fn clear(dir: &Path, keep: &[&Path]) -> io::Result<Evicted> {
        evict(dir, 0, keep)
    }

    fn wav(
        dir: &Path,
        name: &str,
        rate: u32,
        channels: u16,
        frames: usize,
        sample: impl Fn(usize, u16) -> i16,
    ) -> PathBuf {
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

    fn value(frame: usize, channel: u16) -> i16 {
        ((frame * 7919 + usize::from(channel) * 13) % 60_000) as i16
    }

    fn f(sample: i16) -> f32 {
        f32::from(sample) / 32768.0
    }

    struct Dirs {
        _root: tempfile::TempDir,
        music: PathBuf,
        cache: PathBuf,
    }

    fn dirs() -> Dirs {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("music");
        let cache = root.path().join("cache");
        std::fs::create_dir_all(&music).unwrap();
        Dirs {
            music,
            cache,
            _root: root,
        }
    }

    fn config(cache: &Path) -> StreamConfig {
        StreamConfig {
            in_memory_max_seconds: 1.0,
            block_frames: 4096,
            ..StreamConfig::new(cache.to_path_buf())
        }
    }

    fn make(config: &StreamConfig, key: &CacheKey) -> Result<PcmCache, MediaError> {
        build(
            config,
            key,
            Build {
                cancel: &AtomicBool::new(false),
                throttled: &AtomicBool::new(false),
                progress: &mut |_| {},
            },
        )
    }

    fn read_all(cache: &PcmCache) -> (Vec<f32>, Vec<f32>) {
        let mut out = vec![0.0; cache.frames() as usize * 2];
        assert_eq!(
            cache.read_frames(0, &mut out, &mut Vec::new()).unwrap() as u64,
            cache.frames()
        );
        let left = out.iter().step_by(2).copied().collect();
        let right = out.iter().skip(1).step_by(2).copied().collect();
        (left, right)
    }

    fn files(dir: &Path) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn age(path: &Path, by: Duration) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - by).unwrap();
    }

    fn modified(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn a_cache_reads_back_every_sample_at_the_same_rate() {
        let dirs = dirs();
        let source = wav(&dirs.music, "ten.wav", 48_000, 2, 480_000, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let cache = make(&config, &key).unwrap();
        assert_eq!(cache.frames(), 480_000);
        assert_eq!(cache.path(), dirs.cache.join(key.file_name()));
        let (left, right) = read_all(&cache);
        for frame in 0..480_000 {
            assert_eq!(left[frame], f(value(frame, 0)), "{frame}");
            assert_eq!(right[frame], f(value(frame, 1)), "{frame}");
        }
        assert_eq!(files(&dirs.cache), [key.file_name()]);
    }

    #[test]
    fn a_resampled_cache_holds_what_load_media_gives_without_the_ltc() {
        let dirs = dirs();
        let source = wav(&dirs.music, "ltc.wav", 44_100, 2, 441_000, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[1], 48_000).unwrap();
        let (left, right) = read_all(&make(&config, &key).unwrap());
        let (media, _) = load_media(&source, &[1], 48_000, &AtomicBool::new(false)).unwrap();
        assert_eq!(left.len(), 480_000);
        assert!(left == *media.left, "the left differs");
        assert!(right == *media.right, "the right differs");
    }

    #[test]
    fn a_cache_resampled_down_holds_what_load_media_gives() {
        let dirs = dirs();
        let source = wav(&dirs.music, "down.wav", 48_000, 2, 480_000, value);
        let key = CacheKey::of(&source, &[], 44_100).unwrap();
        let (left, right) = read_all(&make(&config(&dirs.cache), &key).unwrap());
        let (media, _) = load_media(&source, &[], 44_100, &AtomicBool::new(false)).unwrap();
        assert_eq!(left.len(), 441_000);
        assert!(left == *media.left, "the left differs");
        assert!(right == *media.right, "the right differs");
    }

    #[test]
    fn read_frames_stops_at_the_end() {
        let dirs = dirs();
        let source = wav(&dirs.music, "short.wav", 48_000, 1, 1000, value);
        let cache = make(
            &config(&dirs.cache),
            &CacheKey::of(&source, &[], 48_000).unwrap(),
        )
        .unwrap();
        let mut out = vec![9.0; 200];
        assert_eq!(
            cache.read_frames(950, &mut out, &mut Vec::new()).unwrap(),
            50
        );
        assert_eq!(out[0], f(value(950, 0)));
        assert_eq!(out[1], out[0]);
        assert_eq!(out[100], 9.0);
        assert_eq!(
            cache.read_frames(1000, &mut out, &mut Vec::new()).unwrap(),
            0
        );
    }

    #[test]
    fn a_cache_opens_again_until_what_it_depends_on_changes() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 48_000, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        make(&config, &key).unwrap();
        assert_eq!(open(&dirs.cache, &key).unwrap().frames(), 48_000);
        assert!(open(&dirs.cache, &CacheKey::of(&source, &[1], 48_000).unwrap()).is_none());
        assert!(open(&dirs.cache, &CacheKey::of(&source, &[], 44_100).unwrap()).is_none());
        age(&source, Duration::from_secs(60));
        let touched = CacheKey::of(&source, &[], 48_000).unwrap();
        assert_ne!(touched, key);
        assert!(open(&dirs.cache, &touched).is_none());
        // Made again for the new key, it reads as before.
        let again = make(&config, &touched).unwrap();
        assert_eq!(read_all(&again).0[100], f(value(100, 0)));
    }

    #[test]
    fn a_key_holds_the_absolute_path_and_the_ltc_channels_in_order() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 100, value);
        let a = CacheKey::of(&source, &[3, 1, 3], 48_000).unwrap();
        let b = CacheKey::of(&source, &[1, 3], 48_000).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.file_name(), b.file_name());
        assert!(a.path.is_absolute());
        assert!(a.file_name().ends_with(".pcm"));
        assert!(matches!(
            CacheKey::of(&dirs.music.join("gone.wav"), &[], 48_000),
            Err(MediaError::Io(_))
        ));
    }

    #[test]
    fn a_damaged_cache_is_no_cache() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 48_000, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let path = make(&config, &key).unwrap().path().to_path_buf();
        let whole = std::fs::read(&path).unwrap();
        let damage = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut bytes = whole.clone();
            change(&mut bytes);
            std::fs::write(&path, &bytes).unwrap();
            open(&dirs.cache, &key).is_some()
        };
        assert!(damage(&|_| {}));
        assert!(!damage(&|bytes| bytes[0] ^= 1), "the magic");
        assert!(!damage(&|bytes| bytes[20] ^= 1), "the key");
        assert!(
            !damage(&|bytes| bytes.truncate(bytes.len() - 8)),
            "too short"
        );
        assert!(
            !damage(&|bytes| bytes.extend_from_slice(&[0; 8])),
            "too long"
        );
        assert!(!damage(&|bytes| bytes.truncate(10)), "no header");
        let frames_at = Header::new(&key, 0).frames_at;
        assert!(
            !damage(&|bytes| bytes[frames_at..frames_at + 8]
                .copy_from_slice(&(u64::MAX / 4).to_le_bytes())),
            "a huge length"
        );
    }

    struct FailAfter {
        file: File,
        left: usize,
        kind: io::ErrorKind,
    }

    impl Write for FailAfter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() > self.left {
                return Err(io::Error::new(self.kind, "the fake disk is full"));
            }
            self.left -= buf.len();
            self.file.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    impl Seek for FailAfter {
        fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
            self.file.seek(to)
        }
    }

    fn fail_after(
        config: &StreamConfig,
        key: &CacheKey,
        bytes: usize,
        kind: io::ErrorKind,
    ) -> Result<PcmCache, MediaError> {
        build_with(
            config,
            key,
            Build {
                cancel: &AtomicBool::new(false),
                throttled: &AtomicBool::new(false),
                progress: &mut |_| {},
            },
            &mut |path| {
                Ok(Box::new(FailAfter {
                    file: File::create_new(path)?,
                    left: bytes,
                    kind,
                }))
            },
        )
    }

    #[test]
    fn a_write_that_fails_part_way_leaves_no_temp_file_and_says_the_disk_is_full() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 96_000, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let error = fail_after(&config, &key, 200_000, io::ErrorKind::StorageFull).unwrap_err();
        assert_eq!(error, MediaError::CacheDiskFull);
        assert_eq!(error.to_string(), "not enough disk space for the cache");
        assert_eq!(files(&dirs.cache), Vec::<String>::new());
        assert!(open(&dirs.cache, &key).is_none());
        // Another failure says what it was, and leaves nothing either.
        let other = fail_after(&config, &key, 200_000, io::ErrorKind::PermissionDenied);
        assert!(
            matches!(&other, Err(MediaError::Cache(CacheFault::Write, why))
                if why.starts_with("the cache could not be written: ")),
            "{other:?}"
        );
        assert_eq!(files(&dirs.cache), Vec::<String>::new());
    }

    #[test]
    fn a_cancelled_build_leaves_no_temp_file() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 480_000, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        let result = build(
            &config,
            &key,
            Build {
                cancel: &cancel,
                throttled: &AtomicBool::new(false),
                progress: &mut |progress| {
                    seen.push(progress);
                    if progress > 0.2 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                },
            },
        );
        assert_eq!(result.err(), Some(MediaError::Cancelled));
        assert!(seen.iter().all(|&p| p < 0.5), "{seen:?}");
        assert_eq!(files(&dirs.cache), Vec::<String>::new());
    }

    #[test]
    fn progress_climbs_to_one() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 44_100, 2, 441_000, value);
        let mut seen = Vec::new();
        build(
            &config(&dirs.cache),
            &CacheKey::of(&source, &[], 48_000).unwrap(),
            Build {
                cancel: &AtomicBool::new(false),
                throttled: &AtomicBool::new(false),
                progress: &mut |progress| seen.push(progress),
            },
        )
        .unwrap();
        assert_eq!(seen.last(), Some(&1.0));
        assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "{seen:?}");
        assert!(seen.iter().any(|&p| p > 0.3 && p < 0.7), "{seen:?}");
        assert!(seen.len() <= 102, "{} calls", seen.len());
    }

    #[test]
    fn a_track_longer_than_the_limit_is_refused() {
        let dirs = dirs();
        let config = StreamConfig {
            max_track_seconds: 20.0,
            ..config(&dirs.cache)
        };
        let long = wav(&dirs.music, "long.wav", 1000, 1, 21_000, |_, _| 0);
        let refused = make(&config, &CacheKey::of(&long, &[], 1000).unwrap());
        match refused {
            Err(error @ MediaError::TooLong { limit_seconds: 20 }) => {
                assert_eq!(error.to_string(), "longer than 20 seconds")
            }
            other => panic!("{:?}", other.err()),
        }
        assert_eq!(files(&dirs.cache), Vec::<String>::new());
        let ok = wav(&dirs.music, "twenty.wav", 1000, 1, 20_000, |_, _| 0);
        assert_eq!(
            make(&config, &CacheKey::of(&ok, &[], 1000).unwrap())
                .unwrap()
                .frames(),
            20_000
        );
    }

    #[test]
    fn a_throttled_build_keeps_to_its_write_rate() {
        let dirs = dirs();
        // 64 000 bytes of samples at 128 000 bytes a second.
        let source = wav(&dirs.music, "song.wav", 8000, 2, 8000, value);
        let config = StreamConfig {
            write_bytes_per_second: 128_000,
            ..config(&dirs.cache)
        };
        let key = CacheKey::of(&source, &[], 8000).unwrap();
        let start = Instant::now();
        build(
            &config,
            &key,
            Build {
                cancel: &AtomicBool::new(false),
                throttled: &AtomicBool::new(true),
                progress: &mut |_| {},
            },
        )
        .unwrap();
        let took = start.elapsed();
        assert!(took >= Duration::from_millis(450), "{took:?}");
    }

    #[test]
    fn opening_a_cache_marks_it_used() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 4800, value);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let path = make(&config(&dirs.cache), &key)
            .unwrap()
            .path()
            .to_path_buf();
        age(&path, Duration::from_secs(3600));
        let old = modified(&path);
        open(&dirs.cache, &key).unwrap();
        assert!(modified(&path) > old + Duration::from_secs(3000));
    }

    fn blob(dir: &Path, name: &str, bytes: usize, old: Duration) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, vec![0u8; bytes]).unwrap();
        age(&path, old);
        path
    }

    fn cache_name(n: u8) -> String {
        format!("{:016x}.{CACHE_EXTENSION}", u64::from(n) * 0x1111)
    }

    fn temp_name(n: u8, pid: u32) -> String {
        let name = format!("{}.{pid}-7.{TEMP_EXTENSION}", cache_name(n));
        assert_eq!(name, super::temp_name(&cache_name(n), pid, 7));
        assert_eq!(temp_pid(&name), Some(pid));
        name
    }

    #[test]
    fn eviction_removes_the_least_used_first_and_never_a_track_held() {
        let dirs = dirs();
        let hour = Duration::from_secs(3600);
        let [a, b, c, d] = [1, 2, 3, 4].map(cache_name);
        let held = blob(&dirs.cache, &a, 1000, 4 * hour);
        blob(&dirs.cache, &b, 1000, 3 * hour);
        blob(&dirs.cache, &c, 1000, 2 * hour);
        blob(&dirs.cache, &d, 1000, hour);
        let (dead, live) = (temp_name(5, 1), temp_name(6, 1));
        blob(&dirs.cache, &dead, 500, hour);
        blob(&dirs.cache, &live, 300, Duration::ZERO);
        assert_eq!(evict(&dirs.cache, 2000, &[&held]).unwrap().removed, 2500);
        let mut left = vec![a.clone(), d.clone(), live.clone()];
        left.sort();
        assert_eq!(files(&dirs.cache), left);
        assert_eq!(evict(&dirs.cache, 2000, &[]).unwrap().removed, 0);
        // Held by name, however the folder is written.
        let other_spelling = dirs.cache.join("..").join("cache").join(&d);
        assert_eq!(
            clear(&dirs.cache, &[&other_spelling]).unwrap().removed,
            1300
        );
        assert_eq!(files(&dirs.cache), [d]);
        assert_eq!(evict(&dirs.music.join("none"), 0, &[]).unwrap().removed, 0);
    }

    #[test]
    fn eviction_leaves_files_that_are_not_cuebos() {
        let dirs = dirs();
        let old = Duration::from_secs(7200);
        for name in [
            "song.pcm",
            "0123456789ABCDEF.pcm",
            "0123456789abcdef.pcm.bak",
            "notes.tmp",
            "x.pcm.1-0.tmp",
            "0123456789abcdef.pcm.one-0.tmp",
        ] {
            blob(&dirs.cache, name, 100, old);
        }
        assert_eq!(clear(&dirs.cache, &[]).unwrap().removed, 0);
        assert_eq!(files(&dirs.cache).len(), 6);
    }

    #[test]
    fn clearing_removes_a_temp_file_another_run_left_at_any_age() {
        let dirs = dirs();
        let left = temp_name(1, std::process::id().wrapping_add(1));
        blob(&dirs.cache, &left, 100, Duration::ZERO);
        assert_eq!(evict(&dirs.cache, 1000, &[]).unwrap().removed, 0);
        assert_eq!(clear(&dirs.cache, &[]).unwrap().removed, 100);
        assert!(files(&dirs.cache).is_empty());
    }

    #[test]
    fn eviction_never_removes_a_temp_file_of_this_process() {
        let dirs = dirs();
        let old = Duration::from_secs(7200);
        let ours = temp_name(1, std::process::id());
        let theirs = temp_name(2, std::process::id().wrapping_add(1));
        blob(&dirs.cache, &ours, 100, old);
        blob(&dirs.cache, &theirs, 100, old);
        assert_eq!(clear(&dirs.cache, &[]).unwrap().removed, 100);
        assert_eq!(files(&dirs.cache), [ours]);
    }

    #[test]
    fn a_file_that_will_not_go_does_not_stop_the_rest() {
        let dirs = dirs();
        let hour = Duration::from_secs(3600);
        let [a, b, c] = [1, 2, 3].map(cache_name);
        let stuck = blob(&dirs.cache, &a, 1000, 3 * hour);
        let gone = blob(&dirs.cache, &b, 1000, 2 * hour);
        blob(&dirs.cache, &c, 1000, hour);
        let removed = evict_with(&dirs.cache, 0, &[], &mut |path| {
            if path == stuck {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            if path == gone {
                std::fs::remove_file(path)?;
                return Err(io::ErrorKind::NotFound.into());
            }
            std::fs::remove_file(path)
        })
        .unwrap();
        assert_eq!(
            removed,
            Evicted {
                removed: 1000,
                stuck: 1
            }
        );
        assert_eq!(files(&dirs.cache), [a]);
        // Said, so that clearing does not look done when it was not.
        let said = removed.into_result().unwrap_err().to_string();
        assert!(said.contains("1 file"), "{said}");
        assert_eq!(
            Evicted {
                removed: 7,
                stuck: 0
            }
            .into_result()
            .unwrap(),
            7
        );
    }

    #[test]
    fn the_pacer_counts_the_first_write() {
        let mut pacer = Pacer::new(128_000);
        let start = Instant::now();
        pacer.wrote(0, 64_000, true);
        let took = start.elapsed();
        assert!(took >= Duration::from_millis(495), "{took:?}");
        // Not throttled: no wait.
        let start = Instant::now();
        pacer.wrote(64_000, 128_000, false);
        assert!(start.elapsed() < Duration::from_millis(100));
    }

    struct Counted {
        file: File,
        count: std::rc::Rc<std::cell::Cell<u64>>,
    }

    impl Write for Counted {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let written = self.file.write(buf)?;
            self.count.set(self.count.get() + written as u64);
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    impl Seek for Counted {
        fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
            self.file.seek(to)
        }
    }

    #[test]
    fn a_track_whose_header_is_too_long_is_refused_before_a_sample_is_written() {
        let dirs = dirs();
        let config = StreamConfig {
            max_track_seconds: 20.0,
            ..config(&dirs.cache)
        };
        let long = wav(&dirs.music, "long.wav", 1000, 1, 60_000, |_, _| 0);
        let key = CacheKey::of(&long, &[], 1000).unwrap();
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let counted = count.clone();
        let refused = build_with(
            &config,
            &key,
            Build {
                cancel: &AtomicBool::new(false),
                throttled: &AtomicBool::new(false),
                progress: &mut |_| {},
            },
            &mut |path| {
                Ok(Box::new(Counted {
                    file: File::create_new(path)?,
                    count: counted.clone(),
                }))
            },
        );
        assert!(
            matches!(refused, Err(MediaError::TooLong { limit_seconds: 20 })),
            "{refused:?}"
        );
        assert!(
            count.get() <= Header::new(&key, 0).data_offset,
            "{} bytes",
            count.get()
        );
        assert_eq!(files(&dirs.cache), Vec::<String>::new());
    }

    fn build_into(
        config: &StreamConfig,
        key: &CacheKey,
        create: &mut dyn FnMut(&Path) -> io::Result<Box<dyn CacheWriter>>,
    ) -> Result<PcmCache, MediaError> {
        let run = Build {
            cancel: &AtomicBool::new(false),
            throttled: &AtomicBool::new(false),
            progress: &mut |_| {},
        };
        build_with(config, key, run, create)
    }

    #[test]
    fn a_cache_that_cannot_be_made_or_read_back_says_which() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 4800, value);
        let config = config(&dirs.cache);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let taken = build_into(&config, &key, &mut |_| {
            Err(io::ErrorKind::AlreadyExists.into())
        });
        assert_eq!(
            taken.err(),
            Some(MediaError::Cache(
                CacheFault::Write,
                "no name is free for a temp file in the cache".into()
            ))
        );
        // What is written goes nowhere: the file renamed into place is empty.
        let lost = build_into(&config, &key, &mut |path| {
            File::create_new(path)?;
            Ok(Box::new(io::Cursor::new(Vec::new())))
        });
        assert_eq!(
            lost.err(),
            Some(MediaError::Cache(
                CacheFault::Read,
                "the cache just made does not read back".into()
            ))
        );
    }

    #[test]
    fn an_absurd_sample_rate_is_refused_before_the_cache() {
        let dirs = dirs();
        let source = wav(&dirs.music, "fast.wav", 1_000_000, 1, 2000, value);
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        assert_eq!(
            make(&config(&dirs.cache), &key).err(),
            Some(MediaError::Unsupported(
                "a sample rate of 1000000 Hz is not supported".into()
            ))
        );
    }

    #[test]
    fn an_engine_without_a_cache_folder_makes_no_cache() {
        let dirs = dirs();
        let source = wav(&dirs.music, "song.wav", 48_000, 2, 4800, value);
        let memory_only = StreamConfig::in_memory_only();
        assert!(!memory_only.has_cache());
        assert!(StreamConfig::new(dirs.cache.clone()).has_cache());
        let key = CacheKey::of(&source, &[], 48_000).unwrap();
        let made = make(&memory_only, &key);
        assert_eq!(
            made.err(),
            Some(MediaError::Cache(
                CacheFault::Write,
                "there is no cache folder".into()
            ))
        );
        // A bare path is never taken for the working folder.
        let here = std::env::current_dir().unwrap();
        let real = make(&config(&dirs.cache), &key).unwrap();
        std::fs::copy(real.path(), here.join(key.file_name())).unwrap();
        let opened = open(Path::new(""), &key).is_some();
        let cleared = clear(Path::new(""), &[]);
        let left = here.join(key.file_name()).exists();
        std::fs::remove_file(here.join(key.file_name())).unwrap();
        assert!(!opened);
        assert_eq!(cleared.unwrap(), Evicted::default());
        assert!(left, "the working folder was cleared");
    }

    #[test]
    fn write_errors_name_what_happened() {
        let error = |kind: io::ErrorKind| write_error(io::Error::from(kind));
        assert_eq!(error(io::ErrorKind::StorageFull), MediaError::CacheDiskFull);
        assert_eq!(
            error(io::ErrorKind::QuotaExceeded),
            MediaError::CacheDiskFull
        );
        assert_eq!(
            error(io::ErrorKind::FileTooLarge),
            MediaError::Cache(
                CacheFault::TooLarge,
                "the cache file is too large for the disk it is on".into()
            )
        );
        assert!(matches!(
            error(io::ErrorKind::PermissionDenied),
            MediaError::Cache(CacheFault::Write, _)
        ));
    }

    fn high_water_kb() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
        line.split_whitespace().nth(1)?.parse().ok()
    }

    /// `CUEBO_CACHE_MINUTES=95 cargo test --release -p cuebo-engine measure_a_long_build --
    /// --ignored --nocapture`, alone, so that no other test adds to the high water mark.
    #[test]
    #[ignore]
    fn measure_a_long_build() {
        let minutes: usize = std::env::var("CUEBO_CACHE_MINUTES")
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(95);
        let dirs = dirs();
        let source = wav(
            &dirs.music,
            "long.wav",
            44_100,
            2,
            minutes * 60 * 44_100,
            value,
        );
        let before = high_water_kb();
        let start = Instant::now();
        let config = StreamConfig::new(dirs.cache.clone());
        let cache = make(&config, &CacheKey::of(&source, &[], 48_000).unwrap()).unwrap();
        let took = start.elapsed();
        assert_eq!(cache.frames(), (minutes * 60 * 48_000) as u64);
        println!(
            "{minutes} min 44.1 → 48 kHz: built in {took:.2?} ({:.0}× real time); \
             VmHWM {before:?} kB before, {:?} kB after",
            (minutes * 60) as f64 / took.as_secs_f64(),
            high_water_kb()
        );
    }
}
