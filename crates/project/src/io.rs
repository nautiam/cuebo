use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use tempfile::NamedTempFile;

use crate::model::{validate, MediaSlot, Project, ProjectError};
use crate::paths::{existing, relative_to, resolve_media};

pub const SCHEMA_VERSION: u32 = 5;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EndOfTrack, Track, Trigger, TriggerKind};

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
    }

    fn raw(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    fn written(text: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("show.cuebo");
        fs::write(&path, text).unwrap();
        (dir, path)
    }

    #[test]
    fn a_version_1_file_opens_with_no_end_of_track() {
        let loaded = load(&fixture("project-v1.cuebo")).unwrap();
        assert!(!loaded.project.tracks.is_empty());
        assert!(loaded
            .project
            .tracks
            .iter()
            .all(|track| track.end_of_track.is_none()));
    }

    #[test]
    fn save_writes_end_of_track() {
        let project = load(&fixture("project-v1.cuebo")).unwrap().project;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("show.cuebo");
        save(&path, &project).unwrap();
        let json = raw(&path);
        assert_eq!(json["schemaVersion"], SCHEMA_VERSION);
        for track in json["tracks"].as_array().unwrap() {
            assert_eq!(track.get("endOfTrack"), Some(&Value::Null));
        }
    }

    #[test]
    fn end_of_track_round_trips() {
        let mut project = load(&fixture("project-v1.cuebo")).unwrap().project;
        let template = project.tracks[0].clone();
        project.cues.clear();
        let values = [
            Some(EndOfTrack::Stop),
            Some(EndOfTrack::PlayNext),
            Some(EndOfTrack::Advance),
            None,
        ];
        project.tracks = values
            .iter()
            .enumerate()
            .map(|(i, value)| Track {
                id: format!("t{i}"),
                end_of_track: *value,
                ..template.clone()
            })
            .collect();
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("show.cuebo");
        save(&path, &project).unwrap();
        let back = load(&path).unwrap().project;
        let read: Vec<_> = back.tracks.iter().map(|track| track.end_of_track).collect();
        assert_eq!(read, values);
        assert_eq!(raw(&path)["tracks"][1]["endOfTrack"], "playNext");
    }

    #[test]
    fn an_unknown_end_of_track_is_invalid() {
        let mut json = raw(&fixture("project-v1.cuebo"));
        json["schemaVersion"] = 2.into();
        json["tracks"][0]["endOfTrack"] = "loop".into();
        let (_dir, path) = written(&json.to_string());
        assert!(matches!(load(&path), Err(ProjectError::Invalid(_))));
    }

    #[test]
    fn a_version_2_file_opens_with_no_triggers() {
        let loaded = load(&fixture("project-v2.cuebo")).unwrap();
        assert!(!loaded.project.cues.is_empty());
        assert!(loaded.project.cues.iter().all(|cue| cue.trigger.is_none()));
    }

    #[test]
    fn save_writes_the_current_version_and_null_triggers() {
        let project = load(&fixture("project-v2.cuebo")).unwrap().project;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("show.cuebo");
        save(&path, &project).unwrap();
        let json = raw(&path);
        assert_eq!(json["schemaVersion"], 5);
        for cue in json["cues"].as_array().unwrap() {
            assert_eq!(cue.get("trigger"), Some(&Value::Null));
        }
    }

    fn without_absolute_paths(mut json: Value) -> Value {
        for track in json["tracks"].as_array_mut().unwrap() {
            for slot in track["media"].as_object_mut().unwrap().values_mut() {
                if let Some(media) = slot.as_object_mut() {
                    media.remove("absolutePath");
                }
            }
        }
        json
    }

    #[test]
    fn a_v3_file_opens_with_no_ltc_channels() {
        let path = fixture("project-v3.cuebo");
        assert_eq!(raw(&path)["schemaVersion"], 3);
        let loaded = load(&path).unwrap().project;
        assert!(loaded
            .tracks
            .iter()
            .all(|track| track.ltc_channels.is_empty()));
    }

    #[test]
    fn ltc_channels_survive_a_save_and_load() {
        let source = fixture("project-v4.cuebo");
        let dir = tempfile::TempDir::new().unwrap();
        fs::create_dir(dir.path().join("audio")).unwrap();
        for name in ["Mở màn.wav", "tone.wav", "mono-44100.wav"] {
            fs::write(dir.path().join("audio").join(name), b"audio").unwrap();
        }
        let path = dir.path().join("show.cuebo");
        fs::copy(&source, &path).unwrap();

        let loaded = load(&path).unwrap().project;
        let channels: Vec<_> = loaded
            .tracks
            .iter()
            .map(|t| t.ltc_channels.clone())
            .collect();
        assert_eq!(channels, [vec![], vec![1], vec![]]);
        let triggers: Vec<_> = loaded.cues.iter().filter_map(|cue| cue.trigger).collect();
        assert_eq!(
            triggers,
            [
                Trigger {
                    kind: TriggerKind::WithPrevious,
                    delay_seconds: 0.5
                },
                Trigger {
                    kind: TriggerKind::AfterPrevious,
                    delay_seconds: 0.0
                },
            ]
        );
        save(&path, &loaded).unwrap();
        assert_eq!(raw(&path)["schemaVersion"], 5);
        assert_eq!(load(&path).unwrap().project, loaded);
    }

    #[test]
    fn a_v4_file_opens_with_no_osc_or_command() {
        let path = fixture("project-v4.cuebo");
        assert_eq!(raw(&path)["schemaVersion"], 4);
        let loaded = load(&path).unwrap().project;
        assert!(loaded
            .cue_types
            .iter()
            .all(|cue_type| cue_type.osc.is_empty()));
        assert!(loaded
            .cues
            .iter()
            .all(|cue| cue.osc.is_empty() && cue.command.is_empty()));
    }

    /// `project-v5.cuebo` beside the media it names, in a temp folder.
    fn v5_show() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::TempDir::new().unwrap();
        fs::create_dir(dir.path().join("audio")).unwrap();
        for name in ["Mở màn.wav", "tone.wav", "mono-44100.wav"] {
            fs::write(dir.path().join("audio").join(name), b"audio").unwrap();
        }
        let path = dir.path().join("show.cuebo");
        fs::copy(fixture("project-v5.cuebo"), &path).unwrap();
        (dir, path)
    }

    #[test]
    fn osc_and_command_survive_a_save_and_load() {
        let (_dir, path) = v5_show();
        let loaded = load(&path).unwrap().project;
        let types: Vec<_> = loaded.cue_types.iter().map(|t| t.osc.as_str()).collect();
        assert_eq!(types[..3], ["/eos/cue/{number}/fire", "/qlab/go", ""]);
        let cues: Vec<_> = loaded
            .cues
            .iter()
            .map(|cue| (cue.osc.as_str(), cue.command.as_str()))
            .collect();
        assert_eq!(
            cues[..3],
            [
                ("/eos/cue/1/fire", ""),
                ("", "GO 10.5"),
                ("/show/standby \"Encore\" 1 0.5", "STANDBY"),
            ]
        );
        save(&path, &loaded).unwrap();
        assert_eq!(raw(&path)["schemaVersion"], 5);
        assert_eq!(
            without_absolute_paths(raw(&path)),
            without_absolute_paths(raw(&fixture("project-v5.cuebo")))
        );
        assert_eq!(load(&path).unwrap().project, loaded);
    }

    #[test]
    fn a_cell_over_512_characters_is_invalid() {
        let cells = [("cueTypes", "osc"), ("cues", "osc"), ("cues", "command")];
        for (list, field) in cells {
            let (_dir, path) = v5_show();
            let mut json = raw(&path);
            json[list][0][field] = "é".repeat(512).into();
            fs::write(&path, json.to_string()).unwrap();
            assert!(load(&path).is_ok(), "{list} {field} at 512");

            json[list][0][field] = "é".repeat(513).into();
            fs::write(&path, json.to_string()).unwrap();
            assert!(
                matches!(load(&path), Err(ProjectError::Invalid(_))),
                "{list} {field} at 513"
            );
            let mut project = load(&fixture("project-v5.cuebo")).unwrap().project;
            match (list, field) {
                ("cueTypes", _) => project.cue_types[0].osc = "x".repeat(513),
                (_, "osc") => project.cues[0].osc = "x".repeat(513),
                _ => project.cues[0].command = "x".repeat(513),
            }
            assert!(matches!(
                save(&path, &project),
                Err(ProjectError::Invalid(_))
            ));
        }
    }

    #[test]
    fn a_newer_schema_is_still_refused() {
        let mut json = raw(&fixture("project-v5.cuebo"));
        json["schemaVersion"] = 6.into();
        let (_dir, path) = written(&json.to_string());
        assert!(matches!(
            load(&path),
            Err(ProjectError::NewerVersion { found: 6 })
        ));
    }

    #[test]
    fn a_bad_trigger_is_invalid() {
        let bad = [
            serde_json::json!({ "kind": "later", "delaySeconds": 0 }),
            serde_json::json!({ "kind": "withPrevious", "delaySeconds": -0.1 }),
            serde_json::json!({ "kind": "afterPrevious", "delaySeconds": 3600.5 }),
            serde_json::json!({ "kind": "withPrevious", "delaySeconds": "1" }),
            serde_json::json!({ "kind": "withPrevious" }),
        ];
        for trigger in bad {
            let mut json = raw(&fixture("project-v3.cuebo"));
            json["cues"][1]["trigger"] = trigger.clone();
            let (_dir, path) = written(&json.to_string());
            assert!(
                matches!(load(&path), Err(ProjectError::Invalid(_))),
                "{trigger}"
            );
        }
    }

    #[test]
    fn the_version_2_fixture_opens() {
        let path = fixture("project-v2.cuebo");
        assert_eq!(raw(&path)["schemaVersion"], 2);
        let loaded = load(&path).unwrap();
        let ends: Vec<_> = loaded
            .project
            .tracks
            .iter()
            .map(|track| track.end_of_track)
            .collect();
        assert_eq!(
            ends,
            [Some(EndOfTrack::PlayNext), Some(EndOfTrack::Advance), None]
        );
        assert!(loaded
            .media
            .iter()
            .all(|status| status.resolved_path.is_some()));
    }
}
