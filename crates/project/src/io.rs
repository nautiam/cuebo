use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tempfile::NamedTempFile;

use crate::model::{tidy_hidden_cue_types, validate, MediaSlot, Project, ProjectError};
use crate::paths::{existing, relative_to, resolve_media};

pub const SCHEMA_VERSION: u32 = 8;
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

/// The two fields read before the rest: the other values are only skipped, never built.
#[derive(Default)]
struct Header {
    format: Option<Value>,
    schema_version: Option<Value>,
}

impl<'de> Deserialize<'de> for Header {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Header;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Header, A::Error> {
                let mut header = Header::default();
                // A key given twice keeps its last value, as a JSON object does.
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "format" => header.format = Some(map.next_value()?),
                        "schemaVersion" => header.schema_version = Some(map.next_value()?),
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(header)
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

pub fn load(path: &Path) -> Result<Loaded, ProjectError> {
    let bytes = fs::read(path).map_err(io_error)?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let header: Header = serde_json::from_slice(bytes).map_err(|_| ProjectError::NotAProject)?;
    if header.format.as_ref().and_then(Value::as_str) != Some(FORMAT) {
        return Err(ProjectError::NotAProject);
    }
    let version = header
        .schema_version
        .as_ref()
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
    // A file that does not read straight goes the old way, through a Value, so that it opens
    // or fails as it always did: a field given twice keeps its last value, for one.
    let mut project: Project = match serde_json::from_slice(bytes) {
        Ok(project) => project,
        Err(_) => {
            let value: Value =
                serde_json::from_slice(bytes).map_err(|_| ProjectError::NotAProject)?;
            serde_json::from_value(value)
                .map_err(|error| ProjectError::Invalid(error.to_string()))?
        }
    };
    validate(&project)?;
    tidy_hidden_cue_types(&mut project);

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
    write_project(path, project, true)
}

/// `save` without indentation: a third smaller, for files that people do not read.
pub(crate) fn save_compact(path: &Path, project: &Project) -> Result<(), ProjectError> {
    write_project(path, project, false)
}

fn write_project(path: &Path, project: &Project, pretty: bool) -> Result<(), ProjectError> {
    validate(project)?;
    let dir = project_dir(path)?;

    let mut project = project.clone();
    tidy_hidden_cue_types(&mut project);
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
    let text = if pretty {
        serde_json::to_string_pretty(&file)
    } else {
        serde_json::to_string(&file)
    };
    let mut text = text.map_err(|error| ProjectError::Invalid(error.to_string()))?;
    text.push('\n');

    write_atomic(path, text.as_bytes(), false, true).map_err(write_error)
}

pub(crate) fn write_error(error: std::io::Error) -> ProjectError {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        ProjectError::Exists
    } else {
        io_error(error)
    }
}

/// Writes beside the target and renames over it, so a failed write never damages the old file.
/// With `create_new` a file already at `path` is left alone and the call fails with
/// `AlreadyExists`. Without `keep_mode` the file is private to its owner, as the temp file is.
pub fn write_atomic(
    path: &Path,
    bytes: &[u8],
    create_new: bool,
    keep_mode: bool,
) -> std::io::Result<()> {
    let absolute = std::path::absolute(path)?;
    let dir = absolute
        .parent()
        .ok_or_else(|| std::io::Error::other(format!("{} has no folder", path.display())))?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    if keep_mode {
        self::keep_mode(temp.path(), path)?;
    }
    if create_new {
        temp.persist_noclobber(path).map_err(|error| error.error)?;
    } else {
        temp.persist(path).map_err(|error| error.error)?;
    }
    Ok(())
}

// Temp files are created private (0600); a saved file should be as readable as any document.
#[cfg(unix)]
fn keep_mode(temp: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = match fs::metadata(target) {
        Ok(metadata) if metadata.is_file() => metadata.permissions(),
        _ => fs::Permissions::from_mode(0o644),
    };
    fs::set_permissions(temp, permissions)
}

#[cfg(not(unix))]
fn keep_mode(_temp: &Path, _target: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CueTypeVisibility, EndOfTrack, MediaRef, Track, Trigger, TriggerKind};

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
        assert_eq!(json["schemaVersion"], SCHEMA_VERSION);
        for cue in json["cues"].as_array().unwrap() {
            assert_eq!(cue.get("trigger"), Some(&Value::Null));
        }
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
        assert_eq!(raw(&path)["schemaVersion"], SCHEMA_VERSION);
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
        assert_eq!(raw(&path)["schemaVersion"], SCHEMA_VERSION);
        let v5 = raw(&fixture("project-v5.cuebo"));
        for list in ["cueTypes", "cues"] {
            assert_eq!(raw(&path)[list], v5[list], "{list}");
        }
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
        let mut json = raw(&fixture("project-v7.cuebo"));
        json["schemaVersion"] = (SCHEMA_VERSION + 1).into();
        let (_dir, path) = written(&json.to_string());
        assert_eq!(
            load(&path).unwrap_err(),
            ProjectError::NewerVersion {
                found: SCHEMA_VERSION + 1
            }
        );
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

    fn hidden(project: &Project) -> Vec<Vec<&str>> {
        project
            .tracks
            .iter()
            .map(|track| track.hidden_cue_types.iter().map(String::as_str).collect())
            .collect()
    }

    #[test]
    fn a_v6_file_shows_cue_types_project_wide_with_none_hidden() {
        let project = load(&fixture("project-v6.cuebo")).unwrap().project;
        assert_eq!(project.cue_type_visibility, CueTypeVisibility::Project);
        assert!(hidden(&project).iter().all(Vec::is_empty));
    }

    #[test]
    fn a_v6_file_saved_is_current_and_opens_the_same() {
        let (_dir, path) = written(&fs::read_to_string(fixture("project-v6.cuebo")).unwrap());
        let loaded = load(&path).unwrap().project;
        save(&path, &loaded).unwrap();
        let json = raw(&path);
        assert_eq!(json["schemaVersion"], SCHEMA_VERSION);
        assert_eq!(json["cueTypeVisibility"], "project");
        for track in json["tracks"].as_array().unwrap() {
            assert_eq!(track["hiddenCueTypes"], serde_json::json!([]));
        }
        assert_eq!(load(&path).unwrap().project, loaded);
    }

    #[test]
    fn every_older_version_still_opens_project_wide() {
        for version in 1..=6 {
            let path = fixture(&format!("project-v{version}.cuebo"));
            assert_eq!(raw(&path)["schemaVersion"], version);
            let project = load(&path).unwrap().project;
            assert_eq!(
                project.cue_type_visibility,
                CueTypeVisibility::Project,
                "v{version}"
            );
            assert!(hidden(&project).iter().all(Vec::is_empty), "v{version}");
        }
    }

    #[test]
    fn a_new_project_shows_cue_types_per_track() {
        assert_eq!(
            Project::default().cue_type_visibility,
            CueTypeVisibility::PerTrack
        );
    }

    #[test]
    fn the_v7_fixture_keeps_its_hidden_types() {
        let path = fixture("project-v7.cuebo");
        let project = load(&path).unwrap().project;
        assert_eq!(project.cue_type_visibility, CueTypeVisibility::PerTrack);
        assert_eq!(
            hidden(&project),
            [
                vec!["type-sound", "type-standby"],
                vec![],
                vec!["type-video"]
            ]
        );
    }

    #[test]
    fn hidden_types_keep_known_ids_once_in_cue_type_order() {
        let mut json = raw(&fixture("project-v7.cuebo"));
        json["tracks"][0]["hiddenCueTypes"] =
            serde_json::json!(["type-video", "nope", "type-lighting", "type-video", ""]);
        let (_dir, path) = written(&json.to_string());
        let mut project = load(&path).unwrap().project;
        assert_eq!(hidden(&project)[0], ["type-lighting", "type-video"]);

        project.tracks[1].hidden_cue_types = ["type-notes", "gone", "type-sound", "type-notes"]
            .map(String::from)
            .to_vec();
        save(&path, &project).unwrap();
        assert_eq!(
            raw(&path)["tracks"][1]["hiddenCueTypes"],
            serde_json::json!(["type-sound", "type-notes"])
        );
    }

    #[test]
    fn visibility_is_written_as_per_track_or_project() {
        let names = [CueTypeVisibility::PerTrack, CueTypeVisibility::Project]
            .map(|mode| serde_json::to_value(mode).unwrap());
        assert_eq!(names, ["perTrack", "project"]);
    }

    #[test]
    fn an_unknown_visibility_is_invalid() {
        let mut json = raw(&fixture("project-v7.cuebo"));
        json["cueTypeVisibility"] = "everywhere".into();
        let (_dir, path) = written(&json.to_string());
        assert!(matches!(load(&path), Err(ProjectError::Invalid(_))));
    }

    #[test]
    fn a_wrongly_typed_visibility_field_is_invalid() {
        let cases = [
            ("/tracks/0/hiddenCueTypes", serde_json::json!(null)),
            ("/tracks/0/hiddenCueTypes", serde_json::json!(3)),
            ("/tracks/0/hiddenCueTypes", serde_json::json!("type-sound")),
            ("/tracks/0/hiddenCueTypes", serde_json::json!({})),
            ("/tracks/0/hiddenCueTypes", serde_json::json!([1])),
            ("/cueTypeVisibility", serde_json::json!(null)),
            ("/cueTypeVisibility", serde_json::json!(1)),
        ];
        for (pointer, value) in cases {
            let mut json = raw(&fixture("project-v7.cuebo"));
            *json.pointer_mut(pointer).unwrap() = value.clone();
            let (_dir, path) = written(&json.to_string());
            assert!(
                matches!(load(&path), Err(ProjectError::Invalid(_))),
                "{pointer} = {value}"
            );
        }
    }

    // Chosen: a v7 file without these keys reads as a v6 one would, not as an error.
    #[test]
    fn a_v7_file_without_the_new_keys_opens_project_wide_with_none_hidden() {
        let mut json = raw(&fixture("project-v7.cuebo"));
        json.as_object_mut().unwrap().remove("cueTypeVisibility");
        for track in json["tracks"].as_array_mut().unwrap() {
            track.as_object_mut().unwrap().remove("hiddenCueTypes");
        }
        let (_dir, path) = written(&json.to_string());
        let project = load(&path).unwrap().project;
        assert_eq!(project.cue_type_visibility, CueTypeVisibility::Project);
        assert!(hidden(&project).iter().all(Vec::is_empty));
    }

    #[test]
    fn hidden_types_are_kept_while_the_project_hides_for_all() {
        let mut json = raw(&fixture("project-v7.cuebo"));
        json["cueTypeVisibility"] = "project".into();
        let (_dir, path) = written(&json.to_string());
        let loaded = load(&path).unwrap().project;
        save(&path, &loaded).unwrap();
        let again = load(&path).unwrap().project;
        assert_eq!(again.cue_type_visibility, CueTypeVisibility::Project);
        assert_eq!(
            hidden(&again),
            [
                vec!["type-sound", "type-standby"],
                vec![],
                vec!["type-video"]
            ]
        );
    }

    fn slot_mix(project: &Project) -> Vec<[Option<(f64, bool)>; 3]> {
        project
            .tracks
            .iter()
            .map(|track| {
                track
                    .media
                    .iter()
                    .map(|(_, media)| media.as_ref().map(|media| (media.gain_db, media.muted)))
            })
            .collect()
    }

    #[test]
    fn v7_aux_slots_open_muted() {
        let path = fixture("project-v7.cuebo");
        assert_eq!(raw(&path)["schemaVersion"], 7);
        let project = load(&path).unwrap().project;
        assert_eq!(
            slot_mix(&project),
            [
                [Some((0.0, false)), Some((0.0, true)), None],
                [Some((0.0, false)), None, Some((0.0, true))],
                [Some((0.0, false)), None, None],
            ]
        );
    }

    #[test]
    fn a_v7_file_saved_as_v8_opens_with_its_aux_slots_still_muted() {
        let (_dir, path) = written(&fs::read_to_string(fixture("project-v7.cuebo")).unwrap());
        let loaded = load(&path).unwrap().project;
        save(&path, &loaded).unwrap();
        let json = raw(&path);
        assert_eq!(json["schemaVersion"], 8);
        assert_eq!(json["tracks"][0]["media"]["main"]["muted"], false);
        assert_eq!(json["tracks"][0]["media"]["aux1"]["muted"], true);
        assert_eq!(json["tracks"][0]["media"]["aux1"]["gainDb"], 0.0);
        assert_eq!(json["tracks"][1]["media"]["aux2"]["muted"], true);
        assert_eq!(load(&path).unwrap().project, loaded);
    }

    #[test]
    fn every_older_version_opens_its_aux_slots_muted() {
        for version in 1..=7 {
            let project = load(&fixture(&format!("project-v{version}.cuebo")))
                .unwrap()
                .project;
            for track in &project.tracks {
                for (slot, media) in track.media.iter() {
                    let Some(media) = media else { continue };
                    assert_eq!(media.muted, slot != MediaSlot::Main, "v{version}");
                    assert_eq!(media.gain_db, 0.0, "v{version}");
                }
            }
        }
    }

    #[test]
    fn v8_round_trip_keeps_gain_and_mute() {
        let (_dir, path) = written(&fs::read_to_string(fixture("project-v7.cuebo")).unwrap());
        let mut project = load(&path).unwrap().project;
        project.tracks[0].media.main.as_mut().unwrap().gain_db = -6.0;
        let aux = project.tracks[0].media.aux1.as_mut().unwrap();
        aux.gain_db = -12.5;
        aux.muted = false;
        save(&path, &project).unwrap();
        let json = raw(&path);
        assert_eq!(json["tracks"][0]["media"]["main"]["gainDb"], -6.0);
        assert_eq!(json["tracks"][0]["media"]["main"]["muted"], false);
        assert_eq!(json["tracks"][0]["media"]["aux1"]["gainDb"], -12.5);
        assert_eq!(json["tracks"][0]["media"]["aux1"]["muted"], false);
        let again = load(&path).unwrap().project;
        assert_eq!(again, project);
        assert_eq!(slot_mix(&again)[0][1], Some((-12.5, false)));
    }

    #[test]
    fn a_new_media_ref_is_full_volume_and_not_muted() {
        let media = MediaRef::default();
        assert_eq!((media.gain_db, media.muted), (0.0, false));
    }

    #[test]
    fn reads_v8_fixture() {
        let path = fixture("project-v8.cuebo");
        assert_eq!(raw(&path)["schemaVersion"], 8);
        let project = load(&path).unwrap().project;
        assert_eq!(
            slot_mix(&project),
            [
                [Some((-6.0, false)), Some((-12.5, false)), None],
                [Some((0.0, false)), None, Some((0.0, true))],
                [Some((0.0, false)), Some((-3.0, false)), None],
            ]
        );
        let audio = project.tracks[2].media.aux1.as_ref().unwrap();
        assert_eq!(audio.relative_path.as_deref(), Some("audio/crowd.wav"));
    }

    // The rule is the same in any version: a file left without `muted` plays as v7 did.
    #[test]
    fn a_v8_media_ref_without_mix_keys_reads_as_a_v7_one() {
        let mut json = raw(&fixture("project-v8.cuebo"));
        for slot in ["main", "aux1"] {
            let media = json["tracks"][0]["media"][slot].as_object_mut().unwrap();
            media.remove("gainDb");
            media.remove("muted");
        }
        let (_dir, path) = written(&json.to_string());
        let project = load(&path).unwrap().project;
        assert_eq!(
            slot_mix(&project)[0],
            [Some((0.0, false)), Some((0.0, true)), None]
        );
    }

    #[test]
    fn a_wrongly_typed_mix_field_is_invalid() {
        let cases = [
            ("/tracks/0/media/aux1/muted", serde_json::json!(null)),
            ("/tracks/0/media/aux1/muted", serde_json::json!(0)),
            ("/tracks/0/media/aux1/muted", serde_json::json!("false")),
            ("/tracks/0/media/main/gainDb", serde_json::json!(null)),
            ("/tracks/0/media/main/gainDb", serde_json::json!("-6")),
            ("/tracks/0/media/main/gainDb", serde_json::json!(-60.5)),
            ("/tracks/0/media/aux1/gainDb", serde_json::json!(0.5)),
            ("/tracks/0/media/main/muted", serde_json::json!(true)),
        ];
        for (pointer, value) in cases {
            let mut json = raw(&fixture("project-v8.cuebo"));
            *json.pointer_mut(pointer).unwrap() = value.clone();
            let (_dir, path) = written(&json.to_string());
            assert!(
                matches!(load(&path), Err(ProjectError::Invalid(_))),
                "{pointer} = {value}"
            );
        }
    }
}
