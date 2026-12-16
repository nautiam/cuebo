use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use cuebo_exchange::{ExchangeError, Table};
use cuebo_media::{MediaError, MediaInfo, Peaks};
use cuebo_project::{MediaStatus, Project, ProjectError, TemplateType};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};

use crate::audio::AudioHost;
use crate::settings::{self, Settings};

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
            ExchangeError::TooLarge => "tooLarge",
            ExchangeError::NotText => "notText",
            ExchangeError::Exists => "exists",
        };
        Self::new(code, error)
    }
}

impl From<MediaError> for CommandError {
    fn from(error: MediaError) -> Self {
        let code = match error {
            MediaError::Io(_) => "io",
            MediaError::Unsupported(_) => "unsupportedMedia",
            MediaError::Decode(_) => "decode",
            MediaError::Cancelled => "cancelled",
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
}

/// The folder automatic backups go to: the chosen one, or `Backups` in the app's data folder.
fn backup_dir(settings: &Settings, data_dir: &Path) -> PathBuf {
    match &settings.backup.folder {
        Some(folder) => PathBuf::from(folder),
        None => data_dir.join("Backups"),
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

fn run_backup(
    settings: &Settings,
    data_dir: &Path,
    name: &str,
    stamp: &str,
    project: &Project,
) -> Result<String, CommandError> {
    let dir = backup_dir(settings, data_dir);
    let written =
        cuebo_project::write_backup(&dir, name, stamp, project, keep_count(settings.backup.keep))?;
    Ok(written.to_string_lossy().into_owned())
}

/// Where backups are, or None when the settings do not say and the data folder is unknown: a
/// project must still open then, only without the means of telling a backup from a project.
fn known_backup_dir(settings: &Settings, data_dir: Option<&Path>) -> Option<PathBuf> {
    match (&settings.backup.folder, data_dir) {
        (Some(folder), _) => Some(PathBuf::from(folder)),
        (None, Some(data)) => Some(data.join("Backups")),
        (None, None) => None,
    }
}

fn open(path: &str, backup_dir: Option<&Path>) -> Result<OpenedProject, CommandError> {
    let loaded = cuebo_project::load(Path::new(path))?;
    Ok(OpenedProject {
        path: path.to_owned(),
        project: loaded.project,
        media: loaded.media,
        backup_of: backup_dir.and_then(|dir| backup_of(dir, Path::new(path))),
    })
}

/// Little-endian: u32 sample rate, u32 channels, u64 frames, u32 frames per bucket,
/// u32 bucket count, then that many f32 minima, then that many f32 maxima.
fn analysis_bytes(info: &MediaInfo, peaks: &Peaks) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(24 + peaks.min.len() * 8);
    bytes.extend_from_slice(&info.sample_rate.to_le_bytes());
    bytes.extend_from_slice(&u32::from(info.channels).to_le_bytes());
    bytes.extend_from_slice(&info.frames.to_le_bytes());
    bytes.extend_from_slice(&peaks.frames_per_bucket.to_le_bytes());
    bytes.extend_from_slice(&(peaks.min.len() as u32).to_le_bytes());
    for value in peaks.min.iter().chain(&peaks.max) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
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
    let dir = known_backup_dir(&current_settings(&app), data_dir(&app).ok().as_deref());
    open(&path, dir.as_deref())
}

#[tauri::command(async)]
pub fn project_backup(
    app: AppHandle,
    name: String,
    stamp: String,
    project: Project,
) -> Result<String, CommandError> {
    run_backup(
        &current_settings(&app),
        &data_dir(&app)?,
        &name,
        &stamp,
        &project,
    )
}

#[tauri::command(async)]
pub fn backup_folder(app: AppHandle) -> Result<String, CommandError> {
    let dir = backup_dir(&current_settings(&app), &data_dir(&app)?);
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn project_save(path: String, project: Project, create_new: bool) -> Result<(), CommandError> {
    let path = Path::new(&path);
    // The save dialog only confirmed the name as typed; the app added the extension afterwards.
    if create_new && path.symlink_metadata().is_ok() {
        return Err(CommandError::new("exists", "a file with this name exists"));
    }
    Ok(cuebo_project::save(path, &project)?)
}

#[tauri::command]
pub async fn media_analyze(path: String) -> Result<Response, CommandError> {
    let analysis = tauri::async_runtime::spawn_blocking(move || {
        let cancel = AtomicBool::new(false);
        cuebo_media::analyze(Path::new(&path), &cancel)
    })
    .await
    .map_err(|error| CommandError::new("decode", error))?;
    let (info, peaks) = analysis?;
    Ok(Response::new(analysis_bytes(&info, &peaks)))
}

#[tauri::command(async)]
pub fn table_read(path: String) -> Result<Table, CommandError> {
    Ok(cuebo_exchange::read_table(Path::new(&path))?)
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

#[tauri::command(async)]
pub fn settings_load(app: AppHandle) -> Settings {
    config_dir(&app)
        .map(|dir| settings::load(&dir))
        .unwrap_or_default()
}

#[tauri::command(async)]
pub fn settings_save(
    app: AppHandle,
    host: State<'_, AudioHost>,
    settings: Settings,
) -> Result<(), CommandError> {
    // The engine follows the settings even when the file cannot be written.
    host.apply_saved(&settings);
    settings::save(&config_dir(&app)?, &settings).map_err(|error| CommandError::new("io", error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn analysis_bytes_have_the_documented_layout() {
        let cancel = AtomicBool::new(false);
        let (info, peaks) = cuebo_media::analyze(&fixture("audio/tone.wav"), &cancel).unwrap();
        let bytes = analysis_bytes(&info, &peaks);
        assert_eq!(u32_at(&bytes, 0), 48000);
        assert_eq!(u32_at(&bytes, 4), 2);
        assert_eq!(u64::from_le_bytes(bytes[8..16].try_into().unwrap()), 48000);
        assert_eq!(u32_at(&bytes, 16), 256);
        assert_eq!(u32_at(&bytes, 20), 188);
        assert_eq!(bytes.len(), 24 + 188 * 8);
        let first_min = f32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let first_max = f32::from_le_bytes(bytes[24 + 188 * 4..28 + 188 * 4].try_into().unwrap());
        assert_eq!(first_min, peaks.min[0]);
        assert_eq!(first_max, peaks.max[0]);
        assert!(first_min < 0.0 && first_max > 0.0);
    }

    #[test]
    fn saving_as_a_new_file_refuses_to_replace_an_existing_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("show.cuebo");
        let project = cuebo_project::load(&fixture("project-v1.cuebo"))
            .unwrap()
            .project;
        std::fs::write(&path, b"someone else's show").unwrap();

        let refused = project_save(path.to_string_lossy().into(), project.clone(), true);
        assert_eq!(refused.unwrap_err().code, "exists");
        assert_eq!(std::fs::read(&path).unwrap(), b"someone else's show");

        let fresh = dir.path().join("new.cuebo");
        project_save(fresh.to_string_lossy().into(), project.clone(), true).unwrap();
        assert!(fresh.exists());
        project_save(path.to_string_lossy().into(), project, false).unwrap();
        assert_ne!(std::fs::read(&path).unwrap(), b"someone else's show");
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
        assert_eq!(code(MediaError::Decode("no audio".into())), "decode");
        assert_eq!(code(MediaError::Cancelled), "cancelled");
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
    fn the_folder_to_look_in_is_known_from_the_settings_even_without_the_data_folder() {
        let data = Path::new("/data/Cuebo");
        assert_eq!(
            known_backup_dir(&settings_with(Some("/mnt/safe"), 20), None),
            Some(PathBuf::from("/mnt/safe"))
        );
        assert_eq!(known_backup_dir(&settings_with(None, 20), None), None);
        assert_eq!(
            known_backup_dir(&settings_with(None, 20), Some(data)),
            Some(PathBuf::from("/data/Cuebo/Backups"))
        );
    }

    #[test]
    fn the_backup_folder_is_the_chosen_one_or_backups_in_the_data_folder() {
        let data = Path::new("/data/Cuebo");
        assert_eq!(
            backup_dir(&settings_with(None, 20), data),
            Path::new("/data/Cuebo/Backups")
        );
        assert_eq!(
            backup_dir(&settings_with(Some("/mnt/safe"), 20), data),
            Path::new("/mnt/safe")
        );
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
            let path = run_backup(&settings, data.path(), "Tour", &stamp, &project()).unwrap();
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
    fn with_no_chosen_folder_a_backup_goes_to_backups_in_the_data_folder() {
        let data = tempfile::tempdir().unwrap();
        let path = run_backup(
            &settings_with(None, 20),
            data.path(),
            "Tour",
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
            "2026-12-15 21.30.05",
            &project(),
        );
        assert_eq!(bad_name.unwrap_err().code, "invalidName");
        let bad_stamp = run_backup(&settings, data.path(), "Tour", "../x", &project());
        assert_eq!(bad_stamp.unwrap_err().code, "invalidName");
        // The folder is a file, so it cannot be made.
        let blocker = data.path().join("blocked");
        std::fs::write(&blocker, b"x").unwrap();
        let settings = settings_with(Some(blocker.to_str().unwrap()), 20);
        let unwritable = run_backup(
            &settings,
            data.path(),
            "Tour",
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
