use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use tempfile::NamedTempFile;

use crate::model::{validate, MediaSlot, Project, ProjectError};
use crate::paths::{existing, relative_to, resolve_media};

pub const SCHEMA_VERSION: u32 = 1;
const FORMAT: &str = "cuebo-project";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaStatus {
    pub track_id: String,
    pub slot: MediaSlot,
    pub resolved_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub project: Project,
    /// One entry per media slot in use.
    pub media: Vec<MediaStatus>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOut<'a> {
    format: &'a str,
    schema_version: u32,
    #[serde(flatten)]
    project: &'a Project,
}

fn io_error(error: std::io::Error) -> ProjectError {
    ProjectError::Io(error.to_string())
}

fn project_dir(path: &Path) -> Result<PathBuf, ProjectError> {
    let absolute = std::path::absolute(path).map_err(io_error)?;
    match absolute.parent() {
        Some(dir) => Ok(dir.to_path_buf()),
        None => Err(ProjectError::Io(format!(
            "{} has no folder",
            path.display()
        ))),
    }
}

pub fn load(path: &Path) -> Result<Loaded, ProjectError> {
    let bytes = fs::read(path).map_err(io_error)?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let value: Value = serde_json::from_slice(bytes).map_err(|_| ProjectError::NotAProject)?;
    if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(ProjectError::NotAProject);
    }
    let version = value
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .filter(|version| *version >= 1)
        .ok_or_else(|| {
            ProjectError::Invalid("schemaVersion must be a positive whole number".into())
        })?;
    if version > SCHEMA_VERSION as u64 {
        return Err(ProjectError::NewerVersion {
            found: u32::try_from(version).unwrap_or(u32::MAX),
        });
    }
    let mut project: Project =
        serde_json::from_value(value).map_err(|error| ProjectError::Invalid(error.to_string()))?;
    validate(&project)?;

    let dir = project_dir(path)?;
    let mut media = Vec::new();
    for track in &mut project.tracks {
        for (slot, entry) in track.media.iter_mut() {
            let Some(media_ref) = entry else { continue };
            let resolved_path = resolve_media(&dir, media_ref);
            // Keep the absolute path current so the next save can rebuild the relative one.
            if let Some(found) = resolved_path.as_deref().and_then(Path::to_str) {
                media_ref.absolute_path = found.to_string();
            }
            media.push(MediaStatus {
                track_id: track.id.clone(),
                slot,
                resolved_path,
            });
        }
    }
    Ok(Loaded { project, media })
}

pub fn save(path: &Path, project: &Project) -> Result<(), ProjectError> {
    validate(project)?;
    let dir = project_dir(path)?;

    let mut project = project.clone();
    for track in &mut project.tracks {
        for (_, entry) in track.media.iter_mut() {
            let Some(media_ref) = entry else { continue };
            // Media that cannot be found keeps its old relative path: it is the best lead left.
            if let Some(found) = existing(&dir, &media_ref.absolute_path) {
                media_ref.relative_path = relative_to(&dir, &found);
            }
        }
    }

    let file = FileOut {
        format: FORMAT,
        schema_version: SCHEMA_VERSION,
        project: &project,
    };
    let mut text = serde_json::to_string_pretty(&file)
        .map_err(|error| ProjectError::Invalid(error.to_string()))?;
    text.push('\n');

    write_atomic(path, text.as_bytes(), false)
}

/// Writes beside the target and renames over it, so a failed write never damages the old file.
/// With `create_new` a file already at `path` is left alone and the call fails with `Exists`.
pub(crate) fn write_atomic(
    path: &Path,
    bytes: &[u8],
    create_new: bool,
) -> Result<(), ProjectError> {
    let dir = project_dir(path)?;
    let mut temp = NamedTempFile::new_in(&dir).map_err(io_error)?;
    temp.write_all(bytes).map_err(io_error)?;
    temp.as_file().sync_all().map_err(io_error)?;
    keep_mode(temp.path(), path)?;
    if create_new {
        temp.persist_noclobber(path).map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                ProjectError::Exists
            } else {
                io_error(error.error)
            }
        })?;
    } else {
        temp.persist(path).map_err(|error| io_error(error.error))?;
    }
    Ok(())
}

// Temp files are created private (0600); a project file should be as readable as any document.
#[cfg(unix)]
fn keep_mode(temp: &Path, target: &Path) -> Result<(), ProjectError> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = match fs::metadata(target) {
        Ok(metadata) => metadata.permissions(),
        Err(_) => fs::Permissions::from_mode(0o644),
    };
    fs::set_permissions(temp, permissions).map_err(io_error)
}

#[cfg(not(unix))]
fn keep_mode(_temp: &Path, _target: &Path) -> Result<(), ProjectError> {
    Ok(())
}
