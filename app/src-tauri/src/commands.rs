use std::path::Path;
use std::sync::atomic::AtomicBool;

use cuebo_exchange::{ExchangeError, Table};
use cuebo_media::{MediaError, MediaInfo, Peaks};
use cuebo_project::{MediaStatus, Project, ProjectError, TemplateType};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager};

use crate::settings::{self, Settings};

/// `code` is one of the interface's BackendErrorCode values.
#[derive(Debug, PartialEq, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl CommandError {
    fn new(code: &str, message: impl ToString) -> Self {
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
}

fn open(path: &str) -> Result<OpenedProject, CommandError> {
    let loaded = cuebo_project::load(Path::new(path))?;
    Ok(OpenedProject {
        path: path.to_owned(),
        project: loaded.project,
        media: loaded.media,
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

fn config_dir(app: &AppHandle) -> Result<std::path::PathBuf, CommandError> {
    app.path()
        .app_config_dir()
        .map_err(|error| CommandError::new("io", error))
}

fn templates_dir(app: &AppHandle) -> Result<std::path::PathBuf, CommandError> {
    app.path()
        .document_dir()
        .map(|dir| dir.join("Cuebo").join("Templates"))
        .map_err(|error| CommandError::new("io", error))
}

// `async` keeps file access off the main thread, where a slow disk would freeze the window.
#[tauri::command(async)]
pub fn project_open(path: String) -> Result<OpenedProject, CommandError> {
    open(&path)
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
pub fn settings_save(app: AppHandle, settings: Settings) -> Result<(), CommandError> {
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
        let opened = open(path.to_str().unwrap()).unwrap();
        let json = serde_json::to_value(&opened).unwrap();
        assert_eq!(json["path"], path.to_str().unwrap());
        assert_eq!(json["project"]["tracks"][0]["name"], "Mở màn");
        assert_eq!(json["project"]["tracks"][0]["frameRate"], "30");
        let media = json["media"].as_array().unwrap();
        assert!(!media.is_empty());
        assert_eq!(media[0]["trackId"], json["project"]["tracks"][0]["id"]);
        assert_eq!(media[0]["slot"], "main");
        assert!(media[0].get("resolvedPath").is_some());
    }

    #[test]
    fn opening_what_is_not_a_project_reports_its_code() {
        let error = open(fixture("audio/tone.wav").to_str().unwrap()).unwrap_err();
        assert_eq!(error.code, "notAProject");
        let missing = open(fixture("no-such.cuebo").to_str().unwrap()).unwrap_err();
        assert_eq!(missing.code, "io");
    }
}
