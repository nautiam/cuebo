use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cuebo_exchange::{ExchangeError, Table};
use cuebo_media::{
    FileStamp, LtcHint, LtcReport, MediaError, MediaInfo, Peaks, WindowError, WindowReader,
};
use cuebo_project::{MediaStatus, Project, ProjectError, TemplateType};
use serde::{Deserialize, Serialize};
use tauri::http::HeaderMap;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, State};
use timecode::ltc::scan::{suggest_offset, MeasuredRate};
use timecode::FrameRate;

use crate::audio::rate_label;

use crate::audio::AudioHost;
use crate::osc_in;
use crate::settings::{self, Settings};
use crate::video::window::VideoPlace;
use crate::video::VideoTable;

/// `code` is one of the interface's BackendErrorCode values.
#[derive(Debug, PartialEq, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl CommandError {
    pub(crate) fn new(code: &str, message: impl ToString) -> Self {
        Self {
            code: code.into(),
            message: message.to_string(),
        }
    }
}

impl From<ProjectError> for CommandError {
    fn from(error: ProjectError) -> Self {
        let code = match error {
            ProjectError::Io(_) => "io",
            ProjectError::NotAProject => "notAProject",
            ProjectError::NewerVersion { .. } => "newerVersion",
            ProjectError::Invalid(_) => "invalid",
            ProjectError::InvalidName => "invalidName",
            ProjectError::Exists => "exists",
            ProjectError::NotATemplate => "notATemplate",
        };
        Self::new(code, error)
    }
}

impl From<ExchangeError> for CommandError {
    fn from(error: ExchangeError) -> Self {
        let code = match error {
            ExchangeError::Io(_) => "io",
            ExchangeError::NotFound => "notFound",
            ExchangeError::TooLarge => "tooLarge",
            ExchangeError::NotText => "notText",
            ExchangeError::Exists => "exists",
        };
        Self::new(code, error)
    }
}

impl From<WindowError> for CommandError {
    fn from(error: WindowError) -> Self {
        match error {
            WindowError::Media(error) => error.into(),
            WindowError::TooLong => Self::new("invalid", error),
            _ => Self::new("decode", error),
        }
    }
}

impl From<MediaError> for CommandError {
    fn from(error: MediaError) -> Self {
        let code = match error {
            MediaError::Io(_) | MediaError::Cache(..) => "io",
            MediaError::Unsupported(_)
            | MediaError::TooLong { .. }
            | MediaError::NoLength { .. } => "unsupportedMedia",
            MediaError::Decode(_) => "decode",
            MediaError::NoAudio => "noAudio",
            MediaError::Cancelled => "cancelled",
            // The page shows the message; a code of its own would need one there too.
            MediaError::CacheDiskFull => "io",
        };
        Self::new(code, error)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedProject {
    pub path: String,
    pub project: Project,
    pub media: Vec<MediaStatus>,
    /// The project's name when the file is one of its automatic backups.
    pub backup_of: Option<String>,
    /// None when it could not be read: the next save then checks nothing.
    pub stamp: Option<String>,
}

/// The folder automatic backups go to: the chosen one, or `Backups` in the app's data folder.
/// None when the settings do not say and the data folder is unknown: a project must still open
/// then, only without the means of telling a backup from a project.
fn backup_dir(settings: &Settings, data_dir: Option<&Path>) -> Option<PathBuf> {
    match (&settings.backup.folder, data_dir) {
        (Some(folder), _) => Some(PathBuf::from(folder)),
        (None, Some(data)) => Some(data.join("Backups")),
        (None, None) => None,
    }
}

/// The name of the project a file is a backup of, when it is one in `backup_dir`.
fn backup_of(backup_dir: &Path, file: &Path) -> Option<String> {
    if !cuebo_project::is_backup(backup_dir, file) {
        return None;
    }
    let stem = file.file_stem()?.to_str()?;
    cuebo_project::backup_origin(stem).map(str::to_owned)
}

/// A count of backups to keep from the settings' `u32`, at least one.
fn keep_count(keep: u32) -> usize {
    usize::try_from(keep).unwrap_or(usize::MAX).max(1)
}

/// `path` is the project's file, if it has one: its backups are kept apart from another of the
/// same name.
fn run_backup(
    settings: &Settings,
    data_dir: &Path,
    name: &str,
    path: Option<&str>,
    stamp: &str,
    project: &Project,
) -> Result<String, CommandError> {
    // Always Some with the data folder known.
    let dir = backup_dir(settings, Some(data_dir)).unwrap_or_default();
    let name = match path {
        // Checked whole, before the name is cut to make room for the digits.
        Some(path) => {
            cuebo_project::safe_file_stem(name)?;
            let real = std::fs::canonicalize(path).map_or_else(
                |_| path.to_owned(),
                |real| real.to_string_lossy().into_owned(),
            );
            cuebo_project::backup_name(name, &real)
        }
        None => name.to_owned(),
    };
    let written = cuebo_project::write_backup(
        &dir,
        &name,
        stamp,
        project,
        keep_count(settings.backup.keep),
    )?;
    Ok(written.to_string_lossy().into_owned())
}

// shortcut: mtime+len, đổi sang so nội dung nếu thấy ổ mạng báo mtime sai; so rồi mới ghi,
// không nguyên tử: một lần ghi chen vào giữa vẫn lọt; lưu mà không đọc lại được dấu thì
// các lần lưu sau không được kiểm.
fn file_stamp(path: &Path) -> std::io::Result<String> {
    let metadata = std::fs::metadata(path)?;
    let nanos = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    Ok(format!("{}:{nanos}", metadata.len()))
}

fn open(path: &str, backup_dir: Option<&Path>) -> Result<OpenedProject, CommandError> {
    // Taken before reading: a write in between then shows as a change, never as none.
    let stamp = file_stamp(Path::new(path)).ok();
    let loaded = cuebo_project::load(Path::new(path))?;
    Ok(OpenedProject {
        path: path.to_owned(),
        project: loaded.project,
        media: loaded.media,
        backup_of: backup_dir.and_then(|dir| backup_of(dir, Path::new(path))),
        stamp,
    })
}

const NO_HINT: u16 = u16::MAX;
const HINT_TAIL_BYTES: usize = 15;

/// Little-endian: u32 sample rate, u32 channels, u64 frames, u32 frames per bucket,
/// u32 bucket count, then that many f32 minima, then that many f32 maxima. Then the LTC hint:
/// u16 channel (0xFFFF for none), u64 frame of the timecode at sample 0 (0 at a rate Cuebo lacks),
/// u8 rate (0 other, 1 = 24, 2 = 25, 3 = 29.97 DF, 4 = 30), u32 measured fps × 1000. Then, to the
/// end, the stamp of the file read as ASCII; nothing when the disk could not be asked.
fn analysis_bytes(
    info: &MediaInfo,
    peaks: &Peaks,
    hint: Option<&LtcHint>,
    stamp: Option<FileStamp>,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(24 + peaks.min.len() * 8 + HINT_TAIL_BYTES);
    bytes.extend_from_slice(&info.sample_rate.to_le_bytes());
    bytes.extend_from_slice(&u32::from(info.channels).to_le_bytes());
    bytes.extend_from_slice(&info.frames.to_le_bytes());
    bytes.extend_from_slice(&peaks.frames_per_bucket.to_le_bytes());
    bytes.extend_from_slice(&(peaks.min.len() as u32).to_le_bytes());
    for value in peaks.min.iter().chain(&peaks.max) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let (channel, frame, rate, fps_milli) = match hint {
        None => (NO_HINT, 0, 0, 0),
        Some(hint) => {
            let frame = hint.at_sample_zero.unwrap_or(0);
            (hint.channel, frame, rate_code(hint.rate), hint.fps_milli)
        }
    };
    bytes.extend_from_slice(&channel.to_le_bytes());
    bytes.extend_from_slice(&frame.to_le_bytes());
    bytes.push(rate);
    bytes.extend_from_slice(&fps_milli.to_le_bytes());
    if let Some(stamp) = stamp {
        bytes.extend_from_slice(stamp.to_string().as_bytes());
    }
    bytes
}

fn rate_code(rate: MeasuredRate) -> u8 {
    match rate {
        MeasuredRate::Known(FrameRate::F24) => 1,
        MeasuredRate::Known(FrameRate::F25) => 2,
        MeasuredRate::Known(FrameRate::F2997Df) => 3,
        MeasuredRate::Known(FrameRate::F30) => 4,
        MeasuredRate::Other { .. } => 0,
    }
}

/// The labels of the project file.
const MAX_SENT_RUNS: usize = 64;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LtcReportDto {
    sample_rate: u32,
    channels: u16,
    complete: bool,
    found: Vec<FoundLtcDto>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct FoundLtcDto {
    channel: u16,
    /// None at a rate Cuebo does not have.
    rate: Option<&'static str>,
    measured_fps: f64,
    drop_frame: bool,
    frames: u64,
    /// Also set when only the first `MAX_SENT_RUNS` runs are sent.
    truncated: bool,
    runs: Vec<LtcRunDto>,
    suggestion: Option<SuggestionDto>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct LtcRunDto {
    start_sample: u64,
    timecode: String,
    frames: u64,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SuggestionDto {
    offset_frames: u64,
    phase_samples: i32,
    consistent: bool,
    jumps: Vec<u64>,
}

fn report_dto(report: &LtcReport) -> LtcReportDto {
    let sample_rate = report.info.sample_rate;
    let found = report
        .channels
        .iter()
        .map(|found| {
            let (rate, drop_frame) = match found.rate {
                MeasuredRate::Known(rate) => (Some(rate), rate.is_drop_frame()),
                MeasuredRate::Other { drop_frame, .. } => (None, drop_frame),
            };
            FoundLtcDto {
                channel: found.channel,
                rate: rate.map(rate_label),
                measured_fps: f64::from(found.fps_milli) / 1000.0,
                drop_frame,
                frames: found.frames,
                truncated: found.truncated || found.runs.len() > MAX_SENT_RUNS,
                runs: found
                    .runs
                    .iter()
                    .take(MAX_SENT_RUNS)
                    .map(|run| {
                        let tc = run.first;
                        let mark = if run.drop_frame { ';' } else { ':' };
                        LtcRunDto {
                            start_sample: run.start_sample,
                            timecode: format!(
                                "{:02}:{:02}:{:02}{mark}{:02}",
                                tc.hours, tc.minutes, tc.seconds, tc.frames
                            ),
                            frames: run.frames,
                        }
                    })
                    .collect(),
                suggestion: rate.map(|rate| {
                    let offset = suggest_offset(found, sample_rate, rate);
                    SuggestionDto {
                        offset_frames: offset.offset_frames,
                        phase_samples: offset.phase_samples,
                        consistent: offset.consistent,
                        jumps: offset.jumps,
                    }
                }),
            }
        })
        .collect();
    LtcReportDto {
        sample_rate,
        channels: report.info.channels,
        complete: report.complete,
        found,
    }
}

pub(crate) fn config_dir(app: &AppHandle) -> Result<std::path::PathBuf, CommandError> {
    app.path()
        .app_config_dir()
        .map_err(|error| CommandError::new("io", error))
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, CommandError> {
    app.path()
        .app_data_dir()
        .map_err(|error| CommandError::new("io", error))
}

// The folder comes from the settings on this side, never from the page.
fn current_settings(app: &AppHandle) -> Settings {
    config_dir(app)
        .map(|dir| settings::load(&dir))
        .unwrap_or_default()
}

fn templates_dir(app: &AppHandle) -> Result<std::path::PathBuf, CommandError> {
    app.path()
        .document_dir()
        .map(|dir| dir.join("Cuebo").join("Templates"))
        .map_err(|error| CommandError::new("io", error))
}

// `async` keeps file access off the main thread, where a slow disk would freeze the window.
#[tauri::command(async)]
pub fn project_open(app: AppHandle, path: String) -> Result<OpenedProject, CommandError> {
    let dir = backup_dir(&current_settings(&app), data_dir(&app).ok().as_deref());
    let opened = open(&path, dir.as_deref())?;
    app.state::<VideoTable>().clear();
    Ok(opened)
}

// A project comes as raw JSON bytes, its names in percent-encoded headers. As named arguments
// it was stringified key by key on the page and parsed into a Value on the main thread here.
const PATH_HEADER: &str = "cuebo-path";
const CREATE_NEW_HEADER: &str = "cuebo-create-new";
const NAME_HEADER: &str = "cuebo-name";
const STAMP_HEADER: &str = "cuebo-stamp";
const KEY_HEADER: &str = "cuebo-key";
const EXPECTED_STAMP_HEADER: &str = "cuebo-expected-stamp";

/// The bytes of `encodeURIComponent`'s output, or None when it is not that.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes.get(at + 1..at + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

// The page sees these as before, when Tauri refused the named arguments: code "io".
fn bad_argument(command: &str, argument: &str, problem: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "io",
        format!("invalid args `{argument}` for command `{command}`: {problem}"),
    )
}

fn header(command: &str, headers: &HeaderMap, name: &str) -> Result<String, CommandError> {
    let value = headers
        .get(name)
        .ok_or_else(|| bad_argument(command, name, "missing header"))?;
    value
        .to_str()
        .ok()
        .and_then(percent_decode)
        .ok_or_else(|| bad_argument(command, name, "not percent-encoded UTF-8"))
}

fn project_from(command: &str, body: &InvokeBody) -> Result<Project, CommandError> {
    let invalid = |error: serde_json::Error| bad_argument(command, "project", error);
    match body {
        InvokeBody::Raw(bytes) => serde_json::from_slice(bytes).map_err(invalid),
        // Tauri's postMessage fallback sends a Uint8Array as an array of numbers.
        InvokeBody::Json(value) => {
            let bytes = Vec::<u8>::deserialize(value).map_err(invalid)?;
            serde_json::from_slice(&bytes).map_err(invalid)
        }
    }
}

fn save_request(
    headers: &HeaderMap,
    body: &InvokeBody,
) -> Result<(String, bool, Project, Option<String>), CommandError> {
    const COMMAND: &str = "project_save";
    let path = header(COMMAND, headers, PATH_HEADER)?;
    let create_new = match header(COMMAND, headers, CREATE_NEW_HEADER)?.as_str() {
        "true" => true,
        "false" => false,
        other => return Err(bad_argument(COMMAND, CREATE_NEW_HEADER, other)),
    };
    let expected_stamp = headers
        .contains_key(EXPECTED_STAMP_HEADER)
        .then(|| header(COMMAND, headers, EXPECTED_STAMP_HEADER))
        .transpose()?;
    Ok((
        path,
        create_new,
        project_from(COMMAND, body)?,
        expected_stamp,
    ))
}

fn backup_request(
    headers: &HeaderMap,
    body: &InvokeBody,
) -> Result<(String, Option<String>, String, Project), CommandError> {
    const COMMAND: &str = "project_backup";
    let name = header(COMMAND, headers, NAME_HEADER)?;
    let key = headers
        .contains_key(KEY_HEADER)
        .then(|| header(COMMAND, headers, KEY_HEADER))
        .transpose()?;
    let stamp = header(COMMAND, headers, STAMP_HEADER)?;
    Ok((name, key, stamp, project_from(COMMAND, body)?))
}

#[tauri::command(async)]
pub fn project_backup(app: AppHandle, request: Request<'_>) -> Result<String, CommandError> {
    let (name, key, stamp, project) = backup_request(request.headers(), request.body())?;
    run_backup(
        &current_settings(&app),
        &data_dir(&app)?,
        &name,
        key.as_deref(),
        &stamp,
        &project,
    )
}

#[tauri::command(async)]
pub fn backup_folder(app: AppHandle) -> Result<String, CommandError> {
    let dir = backup_dir(&current_settings(&app), Some(&data_dir(&app)?)).unwrap_or_default();
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn project_save(request: Request<'_>) -> Result<Option<String>, CommandError> {
    let (path, create_new, project, expected_stamp) =
        save_request(request.headers(), request.body())?;
    save_project(&path, &project, create_new, expected_stamp.as_deref())
}

/// A file that no longer has `expected_stamp` is left alone; one that is gone is written, as
/// there is nothing left to lose. The file is saved even when its new stamp cannot be read.
fn save_project(
    path: &str,
    project: &Project,
    create_new: bool,
    expected_stamp: Option<&str>,
) -> Result<Option<String>, CommandError> {
    let path = Path::new(path);
    // The save dialog only confirmed the name as typed; the app added the extension afterwards.
    if create_new && path.symlink_metadata().is_ok() {
        return Err(CommandError::new("exists", "a file with this name exists"));
    }
    if let Some(expected) = expected_stamp {
        match file_stamp(path) {
            Ok(stamp) if stamp != expected => {
                return Err(CommandError::new(
                    "changed",
                    "the file was changed by another program",
                ));
            }
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(CommandError::new("io", error));
            }
            _ => {}
        }
    }
    cuebo_project::save(path, project)?;
    Ok(file_stamp(path).ok())
}

#[tauri::command]
pub async fn media_analyze(
    path: String,
    exclude_channels: Option<Vec<u16>>,
    analysis_id: u32,
    analyses: State<'_, Analyses>,
) -> Result<Response, CommandError> {
    let cancel = analyses.flag(analysis_id);
    let analysis = tauri::async_runtime::spawn_blocking(move || {
        let exclude = exclude_channels.unwrap_or_default();
        let path = Path::new(&path);
        // Before the read: a file changed during it is then taken for an older version.
        let stamp = FileStamp::of(path).ok();
        analyze_media(path, &exclude, &cancel).map(|read| (read, stamp))
    })
    .await
    .map_err(|error| CommandError::new("decode", error));
    analyses.done(analysis_id);
    let ((info, peaks, hint), stamp) = analysis??;
    Ok(Response::new(analysis_bytes(
        &info,
        &peaks,
        hint.as_ref(),
        stamp,
    )))
}

/// A video whose sound cannot be read is reported as an unreadable file, not as an audio format.
fn analyze_media(
    path: &Path,
    exclude: &[u16],
    cancel: &AtomicBool,
) -> Result<(MediaInfo, Peaks, Option<LtcHint>), CommandError> {
    let unreadable = |reason: String| CommandError::new("decode", reason);
    if !crate::video::is_video(path) {
        return Ok(cuebo_media::analyze(path, exclude, cancel)?);
    }
    // symphonia has no webm reader, and its probe could take an mp3 sync word inside one.
    let webm = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("webm"));
    if webm {
        return Err(unreadable(
            "Cuebo does not read the sound of a webm file".into(),
        ));
    }
    cuebo_media::analyze(path, exclude, cancel).map_err(|error| match error {
        MediaError::Unsupported(reason) => unreadable(reason),
        error => error.into(),
    })
}

#[tauri::command]
pub fn media_analyze_cancel(analysis_id: u32, analyses: State<'_, Analyses>) {
    analyses.cancel(analysis_id);
}

/// Past this many flags, those of cancelled reads are dropped.
const MAX_CANCEL_FLAGS: usize = 64;

/// Cancel flags of the reads of one kind, by the id the interface gave each.
pub struct Cancels<Of>(Mutex<HashMap<u32, Arc<AtomicBool>>>, PhantomData<Of>);

pub enum LtcScan {}
pub enum Analysis {}
pub enum Window {}
pub type LtcScans = Cancels<LtcScan>;
pub type Analyses = Cancels<Analysis>;

impl<Of> Default for Cancels<Of> {
    fn default() -> Self {
        Self(Mutex::default(), PhantomData)
    }
}

impl<Of> Cancels<Of> {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    // A cancel may come before its scan has begun, so either side makes the flag.
    fn flag(&self, id: u32) -> Arc<AtomicBool> {
        let mut map = self.map();
        if map.len() >= MAX_CANCEL_FLAGS {
            map.retain(|_, flag| !flag.load(Ordering::Relaxed));
        }
        map.entry(id).or_default().clone()
    }

    fn cancel(&self, id: u32) {
        self.flag(id).store(true, Ordering::Relaxed);
    }

    fn done(&self, id: u32) {
        self.map().remove(&id);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.map().len()
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.map().is_empty()
    }
}

#[tauri::command]
pub async fn media_scan_ltc(
    path: String,
    scan_id: u32,
    scans: State<'_, LtcScans>,
) -> Result<LtcReportDto, CommandError> {
    let cancel = scans.flag(scan_id);
    let report = tauri::async_runtime::spawn_blocking(move || {
        cuebo_media::scan_ltc(Path::new(&path), &cancel)
    })
    .await
    .map_err(|error| CommandError::new("decode", error));
    scans.done(scan_id);
    Ok(report_dto(&report??))
}

#[tauri::command]
pub fn media_scan_ltc_cancel(scan_id: u32, scans: State<'_, LtcScans>) {
    scans.cancel(scan_id);
}

struct OpenWindow {
    path: String,
    exclude: Vec<u16>,
    reader: WindowReader,
}

/// The reader of the file last read from stays open: an MP3 without a seek table is walked
/// through once to find where its frames are.
#[derive(Default)]
pub struct MediaWindows {
    flags: Cancels<Window>,
    open: Arc<Mutex<Option<OpenWindow>>>,
}

fn read_samples(
    open: &Mutex<Option<OpenWindow>>,
    path: String,
    exclude: Vec<u16>,
    start: u64,
    frames: u64,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, CommandError> {
    let mut open = open.lock().unwrap_or_else(|e| e.into_inner());
    let reusable = open
        .as_ref()
        .is_some_and(|window| window.path == path && window.exclude == exclude);
    if !reusable {
        *open = None;
        let reader = WindowReader::open(Path::new(&path), &exclude)?;
        *open = Some(OpenWindow {
            path,
            exclude,
            reader,
        });
    }
    let Some(window) = open.as_mut() else {
        return Err(CommandError::new("decode", "no reader"));
    };
    let samples = match window.reader.read(start, frames, cancel) {
        Ok(samples) => samples,
        // Every read seeks first, so a cancelled one leaves the reader fit to use; the page
        // cancels a read whenever the view moves.
        Err(WindowError::Media(MediaError::Cancelled)) => return Err(MediaError::Cancelled.into()),
        Err(error) => {
            *open = None;
            return Err(error.into());
        }
    };
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(bytes)
}

/// Mono f32 samples, little-endian, mixed as the waveform is; fewer when the file ends first.
#[tauri::command]
pub async fn media_window(
    path: String,
    exclude_channels: Option<Vec<u16>>,
    start_frame: u64,
    frames: u64,
    window_id: u32,
    windows: State<'_, MediaWindows>,
) -> Result<Response, CommandError> {
    let cancel = windows.flags.flag(window_id);
    let open = windows.open.clone();
    let exclude = exclude_channels.unwrap_or_default();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        read_samples(&open, path, exclude, start_frame, frames, &cancel)
    })
    .await
    .map_err(|error| CommandError::new("decode", error));
    windows.flags.done(window_id);
    Ok(Response::new(bytes??))
}

#[tauri::command]
pub fn media_window_cancel(window_id: u32, windows: State<'_, MediaWindows>) {
    windows.flags.cancel(window_id);
}

#[tauri::command(async)]
pub fn table_read(path: String) -> Result<Table, CommandError> {
    Ok(cuebo_exchange::read_table(Path::new(&path))?)
}

#[tauri::command(async)]
pub fn text_read(path: String) -> Result<String, CommandError> {
    Ok(cuebo_exchange::read_text(Path::new(&path))?)
}

#[tauri::command(async)]
pub fn table_write(
    path: String,
    table: Table,
    bom: bool,
    create_new: bool,
) -> Result<(), CommandError> {
    Ok(cuebo_exchange::write_table(
        Path::new(&path),
        &table,
        bom,
        create_new,
    )?)
}

#[tauri::command(async)]
pub fn text_write(path: String, text: String, create_new: bool) -> Result<(), CommandError> {
    Ok(cuebo_exchange::write_text(
        Path::new(&path),
        &text,
        create_new,
    )?)
}

#[tauri::command(async)]
pub fn templates_list(app: AppHandle) -> Result<Vec<String>, CommandError> {
    Ok(cuebo_project::list_templates(&templates_dir(&app)?))
}

#[tauri::command(async)]
pub fn template_load(app: AppHandle, name: String) -> Result<Vec<TemplateType>, CommandError> {
    Ok(cuebo_project::load_template(&templates_dir(&app)?, &name)?)
}

#[tauri::command(async)]
pub fn template_save(
    app: AppHandle,
    name: String,
    types: Vec<TemplateType>,
    create_new: bool,
) -> Result<(), CommandError> {
    let dir = templates_dir(&app)?;
    Ok(cuebo_project::save_template(
        &dir, &name, &types, create_new,
    )?)
}

/// Set while the page runs on defaults because the file could not be read.
static SETTINGS_UNREAD: AtomicBool = AtomicBool::new(false);

/// Read at start and by the page: while the file could not be read, nothing writes it.
pub(crate) fn read_settings(app: &AppHandle) -> std::io::Result<Settings> {
    let read = match config_dir(app) {
        Ok(dir) => settings::read(&dir),
        Err(_) => Ok(Settings::default()),
    };
    SETTINGS_UNREAD.store(read.is_err(), Ordering::Relaxed);
    read
}

pub(crate) fn settings_unread() -> bool {
    SETTINGS_UNREAD.load(Ordering::Relaxed)
}

#[tauri::command(async)]
pub fn settings_load(app: AppHandle) -> Result<Settings, CommandError> {
    let mut settings = read_settings(&app).map_err(|error| CommandError::new("io", error))?;
    settings.video.window = app.state::<VideoPlace>().lock().clone();
    Ok(settings)
}

#[tauri::command(async)]
pub fn settings_save(
    app: AppHandle,
    host: State<'_, AudioHost>,
    settings: Settings,
) -> Result<(), CommandError> {
    // Refused whole: a save that makes Cuebo hear its own messages changes nothing.
    settings::check_osc(&settings, &osc_in::interface_address)
        .map_err(|why| CommandError::new("invalid", why))?;
    if settings.mtc_loops_back() {
        return Err(CommandError::new(
            "invalid",
            "MTC in and MTC out cannot use the same MIDI port",
        ));
    }
    // The engine follows the settings even when the file cannot be written.
    saved_with_place(
        &app.state::<VideoPlace>(),
        || host.apply_saved(&settings),
        |settings| write_settings(&config_dir(&app)?, settings, settings_unread()),
    )
}

/// Not over a file that could not be read when the page loaded: it may be readable by now, and
/// the page holds the defaults, not what is in it.
fn write_settings(dir: &Path, settings: &Settings, unread: bool) -> Result<(), CommandError> {
    if unread {
        return Err(CommandError::new(
            "io",
            "the settings file could not be read, so it is not written over",
        ));
    }
    settings::save(dir, settings).map_err(|error| CommandError::new("io", error))
}

/// The video window's place is the shell's: the page's copy may be older. It is read after the
/// engine follows, which may wait, so the window can move meanwhile without waiting for this save.
fn saved_with_place<T>(
    place: &VideoPlace,
    apply: impl FnOnce() -> Settings,
    write: impl FnOnce(&Settings) -> T,
) -> T {
    let _saving = settings::saving();
    let settings = apply();
    let settings = Settings {
        video: settings::Video {
            window: place.lock().clone(),
            ..settings.video
        },
        ..settings
    };
    write(&settings)
}

/// Off the engine's thread, and under the lock of every save.
pub fn learn_ids(app: &AppHandle, open: &[String]) {
    let Some(host) = app.try_state::<AudioHost>() else {
        return;
    };
    let _saving = settings::saving();
    if !host.learn_ids(open) {
        return;
    }
    let Some(learnt) = host.applied() else {
        return;
    };
    let saved = config_dir(app).and_then(|dir| {
        settings::save_ids(&dir, &learnt.audio_output)
            .map_err(|error| CommandError::new("io", error))
    });
    if let Err(error) = saved {
        crate::log::line(format_args!(
            "Cuebo could not save the ids of its devices: {}",
            error.message
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_leaves_the_video_place_free_while_the_engine_follows() {
        let place = VideoPlace::default();
        saved_with_place(
            &place,
            || {
                assert!(place.0.try_lock().is_ok());
                Settings::default()
            },
            |_| (),
        );
    }

    #[test]
    fn a_save_writes_the_place_the_window_moved_to_while_the_engine_followed() {
        let place = VideoPlace::default();
        let x = saved_with_place(
            &place,
            || {
                if let Ok(mut moved) = place.0.try_lock() {
                    moved.x = Some(7);
                }
                Settings::default()
            },
            |settings| settings.video.window.x,
        );
        assert_eq!(x, Some(7));
    }

    #[test]
    fn a_save_follows_and_writes_under_the_lock_of_every_save() {
        saved_with_place(
            &VideoPlace::default(),
            || {
                assert!(settings::SAVING.try_lock().is_err());
                Settings::default()
            },
            |_| assert!(settings::SAVING.try_lock().is_err()),
        );
    }
    use std::path::PathBuf;
    use timecode::ltc::scan::{ChannelLtc, LtcRun};
    use timecode::Timecode;

    #[test]
    fn an_ltc_scan_sees_its_cancel_even_one_sent_before_it_began() {
        let scans = LtcScans::default();
        let flag = scans.flag(1);
        assert!(!flag.load(Ordering::Relaxed));
        scans.cancel(1);
        assert!(flag.load(Ordering::Relaxed));
        assert!(!scans.flag(2).load(Ordering::Relaxed));

        scans.cancel(3);
        assert!(scans.flag(3).load(Ordering::Relaxed));
        scans.done(3);
        scans.done(1);
        scans.done(2);
        assert!(scans.is_empty());
    }

    #[test]
    fn cancels_of_scans_that_ended_do_not_pile_up() {
        let scans = LtcScans::default();
        for id in 0..10 * MAX_CANCEL_FLAGS as u32 {
            scans.cancel(id);
        }
        assert!(scans.len() <= MAX_CANCEL_FLAGS);
    }

    fn samples_of(bytes: &[u8]) -> Vec<f32> {
        let (fours, _) = bytes.as_chunks::<4>();
        fours.iter().map(|four| f32::from_le_bytes(*four)).collect()
    }

    #[test]
    fn a_window_keeps_its_reader_for_the_same_file_and_channels() {
        let open = Mutex::new(None);
        let go = AtomicBool::new(false);
        let dir = std::env::temp_dir().join(format!("cuebo-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("tone.wav");
        std::fs::copy(fixture("audio/tone.wav"), &copy).unwrap();
        let path = || copy.to_string_lossy().into_owned();
        let first = read_samples(&open, path(), vec![], 9_000, 512, &go).unwrap();
        // Only the reader kept open can still read a file that is gone.
        std::fs::remove_file(&copy).unwrap();
        let again = read_samples(&open, path(), vec![], 9_000, 512, &go).unwrap();
        assert_eq!(first.len(), 512 * 4);
        assert_eq!(first, again);
        let other = read_samples(&open, path(), vec![1], 9_000, 512, &go);
        assert_eq!(other.unwrap_err().code, "io");
        std::fs::remove_dir_all(&dir).unwrap();

        let tone = fixture("audio/tone.wav").to_string_lossy().into_owned();
        let left = read_samples(&open, tone, vec![1], 9_000, 512, &go).unwrap();
        assert_eq!(open.lock().unwrap().as_ref().unwrap().exclude, vec![1]);

        let (_, peaks, _) = cuebo_media::analyze(&fixture("audio/tone.wav"), &[1], &go).unwrap();
        assert_eq!(
            cuebo_media::check_window(9_000, &samples_of(&left), &peaks),
            Ok(())
        );
    }

    #[test]
    fn a_cancelled_window_keeps_its_reader_and_one_that_fails_drops_it() {
        let open = Mutex::new(None);
        let path = fixture("audio/tone.wav").to_string_lossy().into_owned();
        let stop = AtomicBool::new(true);
        let error = read_samples(&open, path.clone(), vec![], 0, 512, &stop).unwrap_err();
        assert_eq!(error.code, "cancelled");
        assert!(open.lock().unwrap().is_some());
        let too_long = cuebo_media::MAX_WINDOW_FRAMES + 1;
        let error = read_samples(&open, path, vec![], 0, too_long, &stop).unwrap_err();
        assert_eq!(error.code, "invalid");
        assert!(open.lock().unwrap().is_none());
        let missing = read_samples(&open, "/no/such.wav".into(), vec![], 0, 512, &stop);
        assert_eq!(missing.unwrap_err().code, "io");
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    fn analyzed(path: &Path) -> Result<(MediaInfo, Peaks, Option<LtcHint>), CommandError> {
        analyze_media(path, &[], &AtomicBool::new(false))
    }

    #[test]
    fn the_sound_of_a_video_is_analyzed() {
        let dir = tempfile::TempDir::new().unwrap();
        for extension in ["mp4", "m4v", "mov", "MP4"] {
            let path = dir.path().join(format!("clip.{extension}"));
            std::fs::copy(fixture("video/elst-1024.mp4"), &path).unwrap();
            let (info, peaks, _) = analyzed(&path).unwrap();
            assert_eq!(
                (info.sample_rate, info.channels),
                (48_000, 2),
                "{extension}"
            );
            // The burst at 1 s, in the bucket of frame 48000.
            let loudest = (0..peaks.max.len())
                .max_by(|a, b| peaks.max[*a].total_cmp(&peaks.max[*b]))
                .unwrap();
            assert_eq!(loudest, 48_000 / 256, "{extension}");
        }
    }

    #[test]
    fn a_cancelled_analysis_gives_cancelled_and_no_result() {
        let analyses = Analyses::default();
        let flag = analyses.flag(7);
        analyses.cancel(7);
        for name in ["audio/tone.wav", "video/elst-1024.mp4"] {
            let error = analyze_media(&fixture(name), &[], &flag).unwrap_err();
            assert_eq!(error.code, "cancelled", "{name}");
        }
        analyses.done(7);
        assert!(analyses.is_empty());
    }

    #[test]
    fn a_video_without_readable_sound_is_unreadable() {
        // An mp3 under a webm name: symphonia would read it, Cuebo does not read webm sound.
        let dir = tempfile::TempDir::new().unwrap();
        for name in ["clip.webm", "CLIP.WEBM"] {
            let path = dir.path().join(name);
            std::fs::copy(fixture("audio/tone.mp3"), &path).unwrap();
            assert_eq!(analyzed(&path).unwrap_err().code, "decode", "{name}");
        }
    }

    #[test]
    fn a_file_without_sound_says_so() {
        for name in ["video/no-audio.mp4", "audio/no-frames.wav"] {
            assert_eq!(
                analyzed(&fixture(name)).unwrap_err().code,
                "noAudio",
                "{name}"
            );
        }
        assert_eq!(
            analyzed(&fixture("audio/damaged.m4a")).unwrap_err().code,
            "decode"
        );
    }

    #[test]
    fn an_audio_file_keeps_its_errors() {
        assert_eq!(
            analyzed(&fixture("audio/fake.wav")).unwrap_err().code,
            "unsupportedMedia"
        );
        assert_eq!(analyzed(&fixture("audio/nope.wav")).unwrap_err().code, "io");
    }

    #[test]
    fn analysis_bytes_have_the_documented_layout() {
        let cancel = AtomicBool::new(false);
        let (info, peaks, hint) =
            cuebo_media::analyze(&fixture("audio/tone.wav"), &[], &cancel).unwrap();
        assert_eq!(hint, None);
        let bytes = analysis_bytes(&info, &peaks, None, None);
        assert_eq!(u32_at(&bytes, 0), 48000);
        assert_eq!(u32_at(&bytes, 4), 2);
        assert_eq!(u64::from_le_bytes(bytes[8..16].try_into().unwrap()), 48000);
        assert_eq!(u32_at(&bytes, 16), 256);
        assert_eq!(u32_at(&bytes, 20), 188);
        assert_eq!(bytes.len(), 24 + 188 * 8 + HINT_TAIL_BYTES);
        let first_min = f32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let first_max = f32::from_le_bytes(bytes[24 + 188 * 4..28 + 188 * 4].try_into().unwrap());
        assert_eq!(first_min, peaks.min[0]);
        assert_eq!(first_max, peaks.max[0]);
        assert!(first_min < 0.0 && first_max > 0.0);
    }

    fn tail(bytes: &[u8]) -> (u16, u64, u8, u32) {
        let at = bytes.len() - HINT_TAIL_BYTES;
        (
            u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()),
            u64::from_le_bytes(bytes[at + 2..at + 10].try_into().unwrap()),
            bytes[at + 10],
            u32::from_le_bytes(bytes[at + 11..at + 15].try_into().unwrap()),
        )
    }

    #[test]
    fn analysis_bytes_carry_the_ltc_hint_tail() {
        let info = MediaInfo {
            sample_rate: 48_000,
            channels: 2,
            frames: 512,
        };
        let peaks = Peaks {
            frames_per_bucket: 256,
            min: vec![-0.5, -0.25],
            max: vec![0.5, 0.25],
        };
        let known = LtcHint {
            channel: 1,
            at_sample_zero: Some(90_000),
            drop_frame: false,
            rate: MeasuredRate::Known(FrameRate::F25),
            fps_milli: 25_000,
        };
        let bytes = analysis_bytes(&info, &peaks, Some(&known), None);
        assert_eq!(bytes.len(), 24 + 2 * 8 + HINT_TAIL_BYTES);
        assert_eq!(tail(&bytes), (1, 90_000, 2, 25_000));

        let other = LtcHint {
            rate: MeasuredRate::Other {
                fps_milli: 23_976,
                drop_frame: false,
            },
            at_sample_zero: None,
            fps_milli: 23_976,
            ..known
        };
        assert_eq!(
            tail(&analysis_bytes(&info, &peaks, Some(&other), None)),
            (1, 0, 0, 23_976)
        );
        assert_eq!(
            tail(&analysis_bytes(&info, &peaks, None, None)),
            (u16::MAX, 0, 0, 0)
        );
        for (rate, code) in [
            (FrameRate::F24, 1),
            (FrameRate::F25, 2),
            (FrameRate::F2997Df, 3),
            (FrameRate::F30, 4),
        ] {
            assert_eq!(rate_code(MeasuredRate::Known(rate)), code);
        }
        let stamp = FileStamp {
            size: 7,
            modified_ns: -1,
        };
        let stamped = analysis_bytes(&info, &peaks, Some(&known), Some(stamp));
        assert_eq!(stamped[..bytes.len()], bytes);
        assert_eq!(&stamped[bytes.len()..], b"7@-1");
    }

    fn found(channel: u16, rate: MeasuredRate, fps_milli: u32, runs: Vec<LtcRun>) -> ChannelLtc {
        ChannelLtc {
            channel,
            frames: runs.iter().map(|run| run.frames).sum(),
            runs,
            truncated: false,
            rate,
            fps_milli,
        }
    }

    #[test]
    fn the_scan_report_names_its_fields_as_the_interface_does() {
        let run = |first: &str, rate: FrameRate, start_sample: u64, frames: u64| LtcRun {
            start_sample,
            end_sample: start_sample + frames * 1920,
            first: Timecode::parse(first, rate).unwrap(),
            drop_frame: rate.is_drop_frame(),
            frames,
        };
        let report = LtcReport {
            info: MediaInfo {
                sample_rate: 48_000,
                channels: 2,
                frames: 480_000,
            },
            channels: vec![
                found(
                    1,
                    MeasuredRate::Known(FrameRate::F25),
                    25_000,
                    vec![run("01:00:00:00", FrameRate::F25, 0, 250)],
                ),
                found(
                    0,
                    MeasuredRate::Known(FrameRate::F2997Df),
                    29_970,
                    vec![run("00:00:59;20", FrameRate::F2997Df, 0, 30)],
                ),
                found(
                    0,
                    MeasuredRate::Other {
                        fps_milli: 23_976,
                        drop_frame: false,
                    },
                    23_976,
                    (0..70)
                        .map(|i| run("02:00:00:00", FrameRate::F24, i * 100_000, 30))
                        .collect(),
                ),
            ],
            complete: true,
        };
        let json = serde_json::to_value(report_dto(&report)).unwrap();
        assert_eq!(json["sampleRate"], 48_000);
        assert_eq!(json["channels"], 2);
        assert_eq!(json["complete"], true);

        let first = &json["found"][0];
        assert_eq!(first["channel"], 1);
        assert_eq!(first["rate"], "25");
        assert_eq!(first["measuredFps"], 25.0);
        assert_eq!(first["dropFrame"], false);
        assert_eq!(first["frames"], 250);
        assert_eq!(first["truncated"], false);
        assert_eq!(
            first["runs"],
            serde_json::json!([{ "startSample": 0, "timecode": "01:00:00:00", "frames": 250 }])
        );
        let suggestion = &first["suggestion"];
        assert_eq!(suggestion["offsetFrames"], 90_000);
        assert_eq!(suggestion["phaseSamples"], 0);
        assert_eq!(suggestion["consistent"], true);
        assert_eq!(suggestion["jumps"], serde_json::json!([]));

        let drop = &json["found"][1];
        assert_eq!(drop["rate"], "29.97");
        assert_eq!(drop["dropFrame"], true);
        assert_eq!(drop["runs"][0]["timecode"], "00:00:59;20");

        let other = &json["found"][2];
        assert_eq!(other["rate"], serde_json::Value::Null);
        assert_eq!(other["measuredFps"], 23.976);
        assert_eq!(other["suggestion"], serde_json::Value::Null);
        assert_eq!(other["runs"].as_array().unwrap().len(), MAX_SENT_RUNS);
        assert_eq!(other["truncated"], true);
    }

    #[test]
    fn saving_as_a_new_file_refuses_to_replace_an_existing_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        let project = cuebo_project::load(&fixture("project-v1.cuebo"))
            .unwrap()
            .project;
        std::fs::write(&path, b"someone else's show").unwrap();

        let refused = save_project(&path.to_string_lossy(), &project, true, None);
        assert_eq!(refused.unwrap_err().code, "exists");
        assert_eq!(std::fs::read(&path).unwrap(), b"someone else's show");

        let fresh = dir.path().join("new.cuebo");
        save_project(&fresh.to_string_lossy(), &project, true, None).unwrap();
        assert!(fresh.exists());
        save_project(&path.to_string_lossy(), &project, false, None).unwrap();
        assert_ne!(std::fs::read(&path).unwrap(), b"someone else's show");
    }

    fn save_over(
        path: &Path,
        expected_stamp: Option<&str>,
    ) -> Result<Option<String>, CommandError> {
        save_project(&path.to_string_lossy(), &project(), false, expected_stamp)
    }

    #[test]
    fn save_refuses_when_mtime_changed_same_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        let stamp = save_over(&path, None).unwrap().unwrap();
        let theirs = vec![b'x'; std::fs::read(&path).unwrap().len()];
        std::fs::write(&path, &theirs).unwrap();
        let later = std::fs::metadata(&path).unwrap().modified().unwrap()
            + std::time::Duration::from_secs(3600);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(later).unwrap();
        drop(file);

        assert_eq!(save_over(&path, Some(&stamp)).unwrap_err().code, "changed");
        assert_eq!(std::fs::read(&path).unwrap(), theirs);
    }

    #[test]
    fn save_refuses_when_file_changed_since_stamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        let stamp = save_over(&path, None).unwrap().unwrap();
        std::fs::write(&path, b"someone else's show").unwrap();

        assert_eq!(save_over(&path, Some(&stamp)).unwrap_err().code, "changed");
        assert_eq!(std::fs::read(&path).unwrap(), b"someone else's show");
    }

    #[test]
    fn save_without_expected_stamp_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        std::fs::write(&path, b"someone else's show").unwrap();

        save_over(&path, None).unwrap();
        assert!(cuebo_project::load(&path).is_ok());
    }

    #[test]
    fn save_when_file_gone_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        let stamp = save_over(&path, None).unwrap().unwrap();
        std::fs::remove_file(&path).unwrap();

        save_over(&path, Some(&stamp)).unwrap();
        assert!(cuebo_project::load(&path).is_ok());
    }

    #[test]
    fn save_returns_new_stamp_matching_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        let first = save_over(&path, None).unwrap().unwrap();
        assert_eq!(first, file_stamp(&path).unwrap());
        assert_eq!(
            open(&path.to_string_lossy(), None).unwrap().stamp,
            Some(first.clone())
        );

        let second = save_over(&path, Some(&first)).unwrap();
        assert_eq!(second, file_stamp(&path).ok());
    }

    fn headers(pairs: &[(&str, &str)]) -> tauri::http::HeaderMap {
        let mut map = tauri::http::HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                tauri::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                tauri::http::HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn bytes(project: &Project) -> InvokeBody {
        InvokeBody::Raw(serde_json::to_vec(project).unwrap())
    }

    #[test]
    fn header_values_are_decoded_as_the_page_encodes_them() {
        // encodeURIComponent of each name, as the page sends it.
        for (sent, name) in [
            (
                "%2FNh%E1%BA%A1c%2F%C4%90%C3%AAm%20di%E1%BB%85n%201.cuebo",
                "/Nhạc/Đêm diễn 1.cuebo",
            ),
            (
                "C%3A%5CUsers%5CT%C3%BA%5CShow%202026.cuebo",
                "C:\\Users\\Tú\\Show 2026.cuebo",
            ),
            ("2026-12-15%2021.30.05", "2026-12-15 21.30.05"),
            ("plain", "plain"),
        ] {
            assert_eq!(percent_decode(sent).as_deref(), Some(name), "{sent}");
        }
        for broken in ["%", "%E", "%zz", "%+1", "%FF", "%C4"] {
            assert_eq!(percent_decode(broken), None, "{broken}");
        }
    }

    #[test]
    fn a_project_sent_as_bytes_is_saved_under_a_unicode_path() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Nhạc Đêm diễn");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("Show số 1.cuebo");
        let project = project();
        let sent = headers(&[
            ("cuebo-path", &encode(&path.to_string_lossy())),
            ("cuebo-create-new", "true"),
        ]);

        let (name, create_new, got, expected_stamp) =
            save_request(&sent, &bytes(&project)).unwrap();
        assert_eq!(Path::new(&name), path);
        assert!(create_new);
        assert_eq!(got, project);
        assert_eq!(expected_stamp, None);
        save_project(&name, &got, create_new, None).unwrap();
        // Media paths are rebuilt from the new folder; the rest comes back as sent.
        let saved = cuebo_project::load(&path).unwrap().project;
        assert_eq!(
            (saved.cues, saved.cue_types),
            (project.cues.clone(), project.cue_types.clone())
        );

        let replace = headers(&[
            ("cuebo-path", &encode(&path.to_string_lossy())),
            ("cuebo-create-new", "false"),
            ("cuebo-expected-stamp", "12%3A34"),
        ]);
        let replacing = save_request(&replace, &bytes(&project)).unwrap();
        assert!(!replacing.1);
        assert_eq!(replacing.3.as_deref(), Some("12:34"));
    }

    #[test]
    fn bytes_sent_as_a_json_array_are_read_too() {
        // Tauri's postMessage fallback turns the page's Uint8Array into an array of numbers.
        let project = Project::default();
        let numbers: Vec<serde_json::Value> = serde_json::to_vec(&project)
            .unwrap()
            .into_iter()
            .map(serde_json::Value::from)
            .collect();
        let sent = headers(&[("cuebo-path", "%2Fa.cuebo"), ("cuebo-create-new", "false")]);
        let body = InvokeBody::Json(serde_json::Value::Array(numbers));
        assert_eq!(save_request(&sent, &body).unwrap().2, project);
    }

    #[test]
    fn a_save_without_its_path_or_with_a_broken_project_is_an_io_error_as_before() {
        let project = Project::default();
        let path = ("cuebo-path", "%2Fa.cuebo");
        let create = ("cuebo-create-new", "false");
        for (sent, body) in [
            (headers(&[create]), bytes(&project)),
            (headers(&[path]), bytes(&project)),
            (headers(&[("cuebo-path", "%FF"), create]), bytes(&project)),
            (
                headers(&[path, ("cuebo-create-new", "maybe")]),
                bytes(&project),
            ),
            (
                headers(&[path, create]),
                InvokeBody::Raw(b"{\"tracks\":".to_vec()),
            ),
            (headers(&[path, create]), InvokeBody::Raw(b"[]".to_vec())),
            (
                headers(&[path, create]),
                InvokeBody::Json(serde_json::json!({})),
            ),
        ] {
            let error = save_request(&sent, &body).unwrap_err();
            assert_eq!(error.code, "io", "{}", error.message);
            assert!(error.message.contains("project_save"), "{}", error.message);
        }
    }

    #[test]
    fn settings_that_could_not_be_read_when_the_page_loaded_are_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, r#"{"language":"vi"}"#).unwrap();
        let error = write_settings(dir.path(), &Settings::default(), true).unwrap_err();
        assert_eq!(error.code, "io");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"language":"vi"}"#
        );
        write_settings(dir.path(), &Settings::default(), false).unwrap();
        assert_ne!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"language":"vi"}"#
        );
    }

    #[test]
    fn a_backup_takes_its_name_and_time_from_headers() {
        let project = project();
        let sent = headers(&[
            ("cuebo-name", &encode("Đêm diễn")),
            ("cuebo-stamp", &encode("2026-12-15 21.30.05")),
        ]);
        let (name, key, stamp, got) = backup_request(&sent, &bytes(&project)).unwrap();
        assert_eq!(
            (name.as_str(), key, stamp.as_str()),
            ("Đêm diễn", None, "2026-12-15 21.30.05")
        );
        assert_eq!(got, project);
        let with_key = headers(&[
            ("cuebo-name", "a"),
            ("cuebo-key", &encode("/Đêm/a.cuebo")),
            ("cuebo-stamp", &encode("2026-12-15 21.30.05")),
        ]);
        let (_, key, ..) = backup_request(&with_key, &bytes(&project)).unwrap();
        assert_eq!(key.as_deref(), Some("/Đêm/a.cuebo"));
        let error = backup_request(&headers(&[("cuebo-name", "a")]), &bytes(&project)).unwrap_err();
        assert_eq!(error.code, "io");
        assert!(error.message.contains("stamp"), "{}", error.message);
    }

    /// encodeURIComponent: every byte but A-Z a-z 0-9 - _ . ! ~ * ' ( ) as %XX.
    fn encode(text: &str) -> String {
        text.bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
                    char::from(byte).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect()
    }

    #[test]
    fn project_errors_map_to_their_codes() {
        let code = |error: ProjectError| CommandError::from(error).code;
        assert_eq!(code(ProjectError::Io("gone".into())), "io");
        assert_eq!(code(ProjectError::NotAProject), "notAProject");
        assert_eq!(
            code(ProjectError::NewerVersion { found: 2 }),
            "newerVersion"
        );
        assert_eq!(code(ProjectError::Invalid("bad cue".into())), "invalid");
        assert_eq!(code(ProjectError::InvalidName), "invalidName");
        assert_eq!(code(ProjectError::Exists), "exists");
        assert_eq!(code(ProjectError::NotATemplate), "notATemplate");
        let table = |error: ExchangeError| CommandError::from(error).code;
        assert_eq!(table(ExchangeError::Io("gone".into())), "io");
        assert_eq!(table(ExchangeError::TooLarge), "tooLarge");
        assert_eq!(table(ExchangeError::NotText), "notText");
        assert_eq!(table(ExchangeError::Exists), "exists");
        assert_eq!(table(ExchangeError::NotFound), "notFound");
        let error = CommandError::from(ProjectError::NewerVersion { found: 2 });
        assert_eq!(
            serde_json::to_value(&error).unwrap(),
            serde_json::json!({
                "code": "newerVersion",
                "message": "made by a newer version of Cuebo (file format 2)"
            })
        );
    }

    #[test]
    fn media_errors_map_to_their_codes() {
        let code = |error: MediaError| CommandError::from(error).code;
        assert_eq!(code(MediaError::Io("gone".into())), "io");
        assert_eq!(
            code(MediaError::Unsupported("midi".into())),
            "unsupportedMedia"
        );
        assert_eq!(code(MediaError::Decode("bad packet".into())), "decode");
        assert_eq!(code(MediaError::NoAudio), "noAudio");
        assert_eq!(code(MediaError::Cancelled), "cancelled");
        assert_eq!(
            code(MediaError::TooLong { limit_seconds: 60 }),
            "unsupportedMedia"
        );
        assert_eq!(
            code(MediaError::NoLength { limit_seconds: 60 }),
            "unsupportedMedia"
        );
        assert_eq!(
            code(MediaError::Cache(
                cuebo_media::CacheFault::Write,
                "x".into()
            )),
            "io"
        );
        let full = CommandError::from(MediaError::CacheDiskFull);
        assert_eq!(
            (full.code.as_str(), full.message.as_str()),
            ("io", "not enough disk space for the cache")
        );
    }

    #[test]
    fn an_opened_project_names_its_fields_as_the_interface_does() {
        let path = fixture("project-v1.cuebo");
        let opened = open(path.to_str().unwrap(), Some(Path::new("/no/backups"))).unwrap();
        let json = serde_json::to_value(&opened).unwrap();
        assert_eq!(json["path"], path.to_str().unwrap());
        assert_eq!(json["project"]["tracks"][0]["name"], "Mở màn");
        assert_eq!(json["project"]["tracks"][0]["frameRate"], "30");
        let media = json["media"].as_array().unwrap();
        assert!(!media.is_empty());
        assert_eq!(media[0]["trackId"], json["project"]["tracks"][0]["id"]);
        assert_eq!(media[0]["slot"], "main");
        assert!(media[0].get("resolvedPath").is_some());
        assert!(json["backupOf"].is_null());
    }

    fn settings_with(folder: Option<&str>, keep: u32) -> Settings {
        let mut settings = Settings::default();
        settings.backup.folder = folder.map(str::to_owned);
        settings.backup.keep = keep;
        settings
    }

    fn project() -> Project {
        cuebo_project::load(&fixture("project-v1.cuebo"))
            .unwrap()
            .project
    }

    #[test]
    fn a_table_from_the_page_needs_no_encoding_flag_and_one_to_the_page_carries_it() {
        let sent: Table =
            serde_json::from_str(r#"{ "delimiter": "tab", "rows": [["a", "b"]] }"#).unwrap();
        assert!(!sent.legacy_encoding);
        let read = Table {
            legacy_encoding: true,
            ..sent
        };
        let json = serde_json::to_value(&read).unwrap();
        assert_eq!(json["legacyEncoding"], true);
        assert_eq!(json["delimiter"], "tab");
    }

    #[test]
    fn a_project_opens_when_the_data_folder_is_unknown() {
        let opened = open(fixture("project-v1.cuebo").to_str().unwrap(), None).unwrap();
        assert_eq!(opened.backup_of, None);
        assert_eq!(opened.project.tracks[0].name, "Mở màn");
    }

    #[test]
    fn the_backup_folder_is_the_chosen_one_or_backups_in_the_data_folder() {
        let data = Path::new("/data/Cuebo");
        let chosen = settings_with(Some("/mnt/safe"), 20);
        let unset = settings_with(None, 20);
        assert_eq!(
            backup_dir(&chosen, Some(data)),
            Some(PathBuf::from("/mnt/safe"))
        );
        assert_eq!(
            backup_dir(&unset, Some(data)),
            Some(PathBuf::from("/data/Cuebo/Backups"))
        );
        // Known from the settings even without the data folder.
        assert_eq!(backup_dir(&chosen, None), Some(PathBuf::from("/mnt/safe")));
        assert_eq!(backup_dir(&unset, None), None);
    }

    #[test]
    fn a_file_opened_from_the_backup_folder_names_the_project_it_came_from() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("Tour 2026-12-15 21.30.05.cuebo");
        let elsewhere = tempfile::tempdir().unwrap();
        let copy = elsewhere.path().join("Tour 2026-12-15 21.30.05.cuebo");
        for path in [&backup, &copy] {
            cuebo_project::save(path, &project()).unwrap();
        }
        let opened = open(backup.to_str().unwrap(), Some(dir.path())).unwrap();
        assert_eq!(opened.backup_of.as_deref(), Some("Tour"));
        assert_eq!(serde_json::to_value(&opened).unwrap()["backupOf"], "Tour");
        // The same name in another folder is an ordinary project, and so is another name here.
        let copied = open(copy.to_str().unwrap(), Some(dir.path())).unwrap();
        assert_eq!(copied.backup_of, None);
        let plain = dir.path().join("Tour.cuebo");
        cuebo_project::save(&plain, &project()).unwrap();
        assert_eq!(
            open(plain.to_str().unwrap(), Some(dir.path()))
                .unwrap()
                .backup_of,
            None
        );
    }

    #[test]
    fn a_backup_goes_where_the_settings_say_and_keeps_that_many() {
        let data = tempfile::tempdir().unwrap();
        let chosen = tempfile::tempdir().unwrap();
        let settings = settings_with(Some(chosen.path().to_str().unwrap()), 2);
        for second in ["01", "02", "03"] {
            let stamp = format!("2026-12-15 21.30.{second}");
            let path =
                run_backup(&settings, data.path(), "Tour", None, &stamp, &project()).unwrap();
            assert_eq!(
                Path::new(&path),
                chosen.path().join(format!("Tour {stamp}.cuebo"))
            );
        }
        let mut names: Vec<String> = std::fs::read_dir(chosen.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Tour 2026-12-15 21.30.02.cuebo",
                "Tour 2026-12-15 21.30.03.cuebo"
            ]
        );
        assert!(!data.path().join("Backups").exists());
    }

    #[test]
    fn backups_of_two_projects_of_one_file_name_are_kept_apart() {
        let data = tempfile::tempdir().unwrap();
        let shows = tempfile::tempdir().unwrap();
        let settings = settings_with(None, 1);
        let mut written = Vec::new();
        for tour in ["tourA", "tourB"] {
            std::fs::create_dir(shows.path().join(tour)).unwrap();
            let file = shows.path().join(tour).join("Show.cuebo");
            std::fs::write(&file, b"{}").unwrap();
            // Opened by a path that is not the file's own spelling, the project is the same.
            let opened = shows
                .path()
                .join(tour)
                .join("..")
                .join(tour)
                .join("Show.cuebo");
            for stamp in ["2026-12-15 21.30.01", "2026-12-15 21.30.02"] {
                let path = run_backup(
                    &settings,
                    data.path(),
                    "Show",
                    Some(opened.to_str().unwrap()),
                    stamp,
                    &project(),
                )
                .unwrap();
                written.push(path);
            }
            let real = std::fs::canonicalize(&file).unwrap();
            let name = cuebo_project::backup_name("Show", real.to_str().unwrap());
            assert!(written
                .last()
                .unwrap()
                .ends_with(&format!("{name} 2026-12-15 21.30.02.cuebo")));
        }
        assert_eq!(
            std::fs::read_dir(data.path().join("Backups"))
                .unwrap()
                .count(),
            2
        );
        let opened = Path::new(written.last().unwrap());
        let dir = data.path().join("Backups");
        assert_eq!(backup_of(&dir, opened).as_deref(), Some("Show"));
    }

    #[test]
    fn a_copy_of_a_backup_keeps_the_backups_of_its_project_named_before() {
        let data = tempfile::tempdir().unwrap();
        let dir = data.path().join("Backups");
        std::fs::create_dir(&dir).unwrap();
        let old: Vec<_> = ["01", "02", "03"]
            .map(|second| dir.join(format!("Show 2026-12-15 21.30.{second}.cuebo")))
            .into();
        for file in &old {
            std::fs::write(file, b"{}").unwrap();
        }
        let opened = old[2].to_str().unwrap();
        for second in ["04", "05", "06"] {
            let stamp = format!("2026-12-15 21.30.{second}");
            run_backup(
                &settings_with(None, 1),
                data.path(),
                "Show",
                Some(opened),
                &stamp,
                &project(),
            )
            .unwrap();
        }
        assert!(old.iter().all(|file| file.is_file()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
    }

    #[test]
    fn with_no_chosen_folder_a_backup_goes_to_backups_in_the_data_folder() {
        let data = tempfile::tempdir().unwrap();
        let path = run_backup(
            &settings_with(None, 20),
            data.path(),
            "Tour",
            None,
            "2026-12-15 21.30.05",
            &project(),
        )
        .unwrap();
        assert!(Path::new(&path).starts_with(data.path().join("Backups")));
        assert!(Path::new(&path).exists());
    }

    #[test]
    fn a_keep_beyond_what_the_machine_counts_is_still_a_count() {
        assert_eq!(keep_count(0), 1);
        assert_eq!(keep_count(20), 20);
        assert_eq!(keep_count(u32::MAX), u32::MAX as usize);
    }

    #[test]
    fn a_backup_that_cannot_be_made_reports_its_code() {
        let data = tempfile::tempdir().unwrap();
        let settings = settings_with(None, 20);
        let bad_name = run_backup(
            &settings,
            data.path(),
            "a/b",
            None,
            "2026-12-15 21.30.05",
            &project(),
        );
        assert_eq!(bad_name.unwrap_err().code, "invalidName");
        // Too long as sent, even though it would be cut to make room for the digits.
        let long = "x".repeat(81);
        let long = run_backup(
            &settings,
            data.path(),
            &long,
            Some("/x.cuebo"),
            "2026-12-15 21.30.05",
            &project(),
        );
        assert_eq!(long.unwrap_err().code, "invalidName");
        let bad_stamp = run_backup(&settings, data.path(), "Tour", None, "../x", &project());
        assert_eq!(bad_stamp.unwrap_err().code, "invalidName");
        // The folder is a file, so it cannot be made.
        let blocker = data.path().join("blocked");
        std::fs::write(&blocker, b"x").unwrap();
        let settings = settings_with(Some(blocker.to_str().unwrap()), 20);
        let unwritable = run_backup(
            &settings,
            data.path(),
            "Tour",
            None,
            "2026-12-15 21.30.05",
            &project(),
        );
        assert_eq!(unwritable.unwrap_err().code, "io");
    }

    #[test]
    fn opening_what_is_not_a_project_reports_its_code() {
        let none = Some(Path::new("/no/backups"));
        let error = open(fixture("audio/tone.wav").to_str().unwrap(), none).unwrap_err();
        assert_eq!(error.code, "notAProject");
        let missing = open(fixture("no-such.cuebo").to_str().unwrap(), none).unwrap_err();
        assert_eq!(missing.code, "io");
    }
}
