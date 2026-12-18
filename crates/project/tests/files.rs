use std::fs;
use std::path::{Path, PathBuf};

use cuebo_project::{
    load, relative_to, resolve_media, save, validate, MediaRef, MediaSlot, Project, ProjectError,
    MAX_SLOT_GAIN_DB, MIN_SLOT_GAIN_DB, SCHEMA_VERSION,
};
use tempfile::TempDir;
use unicode_normalization::UnicodeNormalization;

fn fixture_text() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/project-v1.cuebo");
    fs::read_to_string(path).unwrap()
}

/// A temp folder holding the fixture as `show.cuebo`, without its media.
fn show_dir() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("show.cuebo");
    fs::write(&path, fixture_text()).unwrap();
    (dir, path)
}

fn fixture_project() -> Project {
    let (_dir, path) = show_dir();
    load(&path).unwrap().project
}

fn touch(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"audio").unwrap();
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_string()
}

fn invalid_reason(project: &Project) -> String {
    match validate(project) {
        Err(ProjectError::Invalid(reason)) => reason,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

/// The version 1 fixture as a save writes it: version 8, every media with `offsetSeconds`,
/// `hidden`, `gainDb` and `muted`, every track with `endOfTrack`, `ltcChannels` and `hiddenCueTypes`, every cue type
/// with `osc`, every cue with `trigger`, `osc` and `command`, and project-wide visibility.
fn fixture_as_saved() -> String {
    let text = fixture_text().replace("\"schemaVersion\": 1", "\"schemaVersion\": 8");
    let mut out = String::new();
    for line in text.lines() {
        out.push_str(line);
        if line.trim_start().starts_with("\"absolutePath\"") {
            out.push_str(concat!(
                ",\n          \"offsetSeconds\": 0.0,\n          \"hidden\": false",
                ",\n          \"gainDb\": 0.0,\n          \"muted\": false"
            ));
        }
        if line.trim_start().starts_with("\"preRollSeconds\"") {
            out.push_str(",\n      \"endOfTrack\": null,\n      \"ltcChannels\": [],\n      \"hiddenCueTypes\": []");
        }
        if line.trim_start().starts_with("\"locked\"") {
            out.push_str(",\n      \"osc\": \"\"");
        }
        if line.trim_start().starts_with("\"note\"") {
            out.push_str(
                ",\n      \"trigger\": null,\n      \"osc\": \"\",\n      \"command\": \"\"",
            );
        }
        out.push('\n');
    }
    let cues_end = out.rfind("  ]\n}").unwrap();
    out.replace_range(
        cues_end..,
        "  ],\n  \"cueTypeVisibility\": \"project\"\n}\n",
    );
    out
}

#[test]
fn fixture_loads_and_saves_back_as_the_current_version() {
    let (dir, path) = show_dir();
    let loaded = load(&path).unwrap();
    assert_eq!(loaded.project.tracks.len(), 2);
    assert_eq!(loaded.project.cue_types.len(), 7);
    assert_eq!(loaded.project.cues.len(), 3);
    assert_eq!(loaded.project.tracks[0].name, "Mở màn");
    assert_eq!(loaded.project.cues[1].number.as_deref(), Some("10.5"));

    let copy = dir.path().join("copy.cuebo");
    save(&copy, &loaded.project).unwrap();
    assert_eq!(fs::read_to_string(copy).unwrap(), fixture_as_saved());
}

#[test]
fn load_reports_each_media_slot_in_use() {
    let (dir, path) = show_dir();
    let missing = load(&path).unwrap();
    assert_eq!(missing.media.len(), 1);
    assert_eq!(missing.media[0].track_id, "track-1");
    assert_eq!(missing.media[0].slot, MediaSlot::Main);
    assert_eq!(missing.media[0].resolved_path, None);

    let audio = dir.path().join("audio").join("Mở màn.wav");
    touch(&audio);
    let found = load(&path).unwrap();
    assert_eq!(
        found.media[0].resolved_path.as_deref(),
        Some(audio.as_path())
    );
}

#[test]
fn media_resolves_relative_first_then_absolute() {
    let dir = TempDir::new().unwrap();
    let project_dir = dir.path().join("project");
    let near = project_dir.join("audio").join("a.wav");
    let far = dir.path().join("elsewhere").join("a.wav");
    let media = MediaRef {
        relative_path: Some("audio/a.wav".into()),
        absolute_path: text(&far),
        ..MediaRef::default()
    };

    fs::create_dir_all(&project_dir).unwrap();
    assert_eq!(resolve_media(&project_dir, &media), None);

    touch(&far);
    assert_eq!(resolve_media(&project_dir, &media), Some(far.clone()));

    touch(&near);
    assert_eq!(resolve_media(&project_dir, &media), Some(near));
}

#[test]
fn moved_project_folder_still_finds_media() {
    let (dir, path) = show_dir();
    touch(&dir.path().join("audio").join("Mở màn.wav"));

    let moved = TempDir::new().unwrap();
    let new_root = moved.path().join("tour");
    fs::create_dir_all(new_root.join("audio")).unwrap();
    fs::copy(&path, new_root.join("show.cuebo")).unwrap();
    fs::copy(
        dir.path().join("audio").join("Mở màn.wav"),
        new_root.join("audio").join("Mở màn.wav"),
    )
    .unwrap();
    drop(dir);

    let loaded = load(&new_root.join("show.cuebo")).unwrap();
    let expected = new_root.join("audio").join("Mở màn.wav");
    assert_eq!(
        loaded.media[0].resolved_path.as_deref(),
        Some(expected.as_path())
    );
    // The stale absolute path from the old machine is replaced by where the file is now.
    let main = loaded.project.tracks[0].media.main.as_ref().unwrap();
    assert_eq!(main.absolute_path, text(&expected));
}

#[test]
fn saving_a_moved_project_keeps_its_working_relative_path() {
    let (dir, path) = show_dir();
    touch(&dir.path().join("audio").join("Mở màn.wav"));
    let loaded = load(&path).unwrap();
    save(&path, &loaded.project).unwrap();

    let again = load(&path).unwrap();
    let main = again.project.tracks[0].media.main.as_ref().unwrap();
    assert_eq!(main.relative_path.as_deref(), Some("audio/Mở màn.wav"));
    assert!(again.media[0].resolved_path.is_some());
}

#[test]
fn relative_path_written_on_windows_resolves_elsewhere() {
    let dir = TempDir::new().unwrap();
    let audio = dir.path().join("audio").join("Mở màn.wav");
    touch(&audio);
    let media = MediaRef {
        relative_path: Some("audio\\Mở màn.wav".into()),
        absolute_path: "C:\\Shows\\Demo\\audio\\Mở màn.wav".into(),
        ..MediaRef::default()
    };
    assert_eq!(resolve_media(dir.path(), &media), Some(audio));
}

#[test]
fn save_rewrites_relative_paths_from_the_new_location() {
    let dir = TempDir::new().unwrap();
    let audio = dir.path().join("show").join("audio").join("a.wav");
    touch(&audio);
    let mut project = fixture_project();
    project.tracks[0].media.main = Some(MediaRef {
        relative_path: None,
        absolute_path: text(&audio),
        ..MediaRef::default()
    });

    let first = dir.path().join("show").join("a.cuebo");
    save(&first, &project).unwrap();
    let main = load(&first).unwrap().project.tracks[0]
        .media
        .main
        .clone()
        .unwrap();
    assert_eq!(main.relative_path.as_deref(), Some("audio/a.wav"));

    let second = dir.path().join("show").join("versions").join("b.cuebo");
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    save(&second, &project).unwrap();
    let main = load(&second).unwrap().project.tracks[0]
        .media
        .main
        .clone()
        .unwrap();
    assert_eq!(main.relative_path.as_deref(), Some("../audio/a.wav"));
    assert_eq!(main.absolute_path, text(&audio));
}

#[test]
fn media_outside_the_project_tree_keeps_a_relative_path_with_dotdot() {
    let dir = TempDir::new().unwrap();
    let base = dir.path().join("projects").join("tour");
    let target = dir.path().join("library").join("song.wav");
    assert_eq!(
        relative_to(&base, &target).as_deref(),
        Some("../../library/song.wav")
    );
    assert_eq!(
        relative_to(&base, &base.join("song.wav")).as_deref(),
        Some("song.wav")
    );
}

#[cfg(windows)]
#[test]
fn relative_to_is_none_across_windows_drives() {
    assert_eq!(
        relative_to(Path::new("C:\\a"), Path::new("D:\\b\\c.wav")),
        None
    );
    assert_eq!(
        relative_to(Path::new("C:\\a"), Path::new("C:\\b\\c.wav")).as_deref(),
        Some("../b/c.wav")
    );
}

#[test]
fn unicode_names_round_trip_in_nfc_and_nfd() {
    let nfc: String = "Mở màn.wav".nfc().collect();
    let nfd: String = "Mở màn.wav".nfd().collect();
    assert_ne!(nfc, nfd);

    for (on_disk, in_project) in [(&nfc, &nfd), (&nfd, &nfc), (&nfc, &nfc)] {
        let dir = TempDir::new().unwrap();
        touch(&dir.path().join("audio").join(on_disk));
        let media = MediaRef {
            relative_path: Some(format!("audio/{in_project}")),
            absolute_path: "/nowhere/a.wav".into(),
            ..MediaRef::default()
        };
        let found = resolve_media(dir.path(), &media).expect("media not found");
        assert!(found.exists());
    }

    let dir = TempDir::new().unwrap();
    let path = dir.path().join(format!("{nfd}.cuebo"));
    let project = fixture_project();
    save(&path, &project).unwrap();
    assert_eq!(load(&path).unwrap().project, project);
}

#[test]
fn not_json_is_not_a_project() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.cuebo");
    for content in ["", "RIFF....WAVE", "{ \"format\": "] {
        fs::write(&path, content).unwrap();
        assert_eq!(load(&path).unwrap_err(), ProjectError::NotAProject);
    }
}

#[test]
fn other_json_is_not_a_project() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.cuebo");
    for content in [
        "{\"format\":\"x\",\"schemaVersion\":1}",
        "{\"tracks\":[]}",
        "[1,2]",
        "42",
    ] {
        fs::write(&path, content).unwrap();
        assert_eq!(load(&path).unwrap_err(), ProjectError::NotAProject);
    }
}

#[test]
fn newer_schema_is_refused_with_its_number() {
    let (_dir, path) = show_dir();
    let newer = SCHEMA_VERSION + 1;
    let text = fixture_text().replace(
        "\"schemaVersion\": 1",
        &format!("\"schemaVersion\": {newer}"),
    );
    fs::write(&path, text).unwrap();
    assert_eq!(
        load(&path).unwrap_err(),
        ProjectError::NewerVersion { found: newer }
    );
}

#[test]
fn a_project_without_a_usable_version_is_invalid() {
    let (_dir, path) = show_dir();
    for bad in ["\"schemaVersion\": 0", "\"schemaVersion\": \"1\""] {
        fs::write(&path, fixture_text().replace("\"schemaVersion\": 1", bad)).unwrap();
        assert!(matches!(load(&path).unwrap_err(), ProjectError::Invalid(_)));
    }
}

#[test]
fn the_format_is_checked_before_the_version_and_the_version_before_the_rest() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.cuebo");
    let newer = SCHEMA_VERSION + 1;
    let cases = [
        (
            r#"{"format":"x","schemaVersion":99,"tracks":5}"#.to_string(),
            "not",
        ),
        (
            r#"{"format":"cuebo-project","tracks":5}"#.to_string(),
            "invalid",
        ),
        (
            format!(r#"{{"format":"cuebo-project","schemaVersion":{newer},"tracks":5}}"#),
            "newer",
        ),
        (
            r#"{"format":"cuebo-project","schemaVersion":1,"tracks":5}"#.to_string(),
            "invalid",
        ),
        (
            r#"{"format":"cuebo-project","schemaVersion":1,"tracks":[}"#.to_string(),
            "not",
        ),
        (format!("{}x", fixture_text().trim_end()), "not"),
    ];
    for (content, expected) in cases {
        fs::write(&path, &content).unwrap();
        let error = load(&path).unwrap_err();
        let kind = match error {
            ProjectError::NotAProject => "not",
            ProjectError::Invalid(_) => "invalid",
            ProjectError::NewerVersion { found } if found == newer => "newer",
            other => panic!("{content}: {other:?}"),
        };
        assert_eq!(kind, expected, "{content}");
    }
}

#[test]
fn the_last_format_and_version_in_the_file_count() {
    let (_dir, path) = show_dir();
    let text = fixture_text().replacen(
        "\"format\": \"cuebo-project\",",
        "\"format\": \"x\",\n  \"schemaVersion\": 99,\n  \"format\": \"cuebo-project\",",
        1,
    );
    fs::write(&path, text).unwrap();
    assert_eq!(load(&path).unwrap().project, fixture_project());
}

#[test]
fn a_field_given_twice_keeps_its_last_value_anywhere_in_the_file() {
    let (_dir, path) = show_dir();
    let text = fixture_text().replacen(
        "\"name\": \"Mở màn\",",
        "\"name\": \"first\",\n      \"name\": \"Mở màn\",",
        1,
    );
    assert_ne!(text, fixture_text());
    fs::write(&path, text).unwrap();
    assert_eq!(load(&path).unwrap().project, fixture_project());
}

#[test]
fn a_file_with_a_byte_order_mark_or_without_indentation_opens() {
    let (_dir, path) = show_dir();
    fs::write(&path, format!("\u{FEFF}{}", fixture_text())).unwrap();
    assert_eq!(load(&path).unwrap().project, fixture_project());
    let compact: serde_json::Value = serde_json::from_str(&fixture_text()).unwrap();
    fs::write(&path, compact.to_string()).unwrap();
    assert_eq!(load(&path).unwrap().project, fixture_project());
}

#[test]
fn unknown_fields_are_ignored() {
    let (_dir, path) = show_dir();
    let extra = fixture_text()
        .replace(
            "\"schemaVersion\": 1,",
            "\"schemaVersion\": 1,\n  \"madeWith\": \"x\",",
        )
        .replace(
            "\"hidden\": false,",
            "\"hidden\": false,\n      \"shortcut\": 3,",
        );
    fs::write(&path, extra).unwrap();
    assert_eq!(load(&path).unwrap().project, fixture_project());
}

#[test]
fn missing_file_is_io() {
    let dir = TempDir::new().unwrap();
    assert!(matches!(
        load(&dir.path().join("none.cuebo")).unwrap_err(),
        ProjectError::Io(_)
    ));
}

#[test]
fn invalid_documents_name_the_problem() {
    let base = fixture_project();

    let mut p = base.clone();
    p.tracks[1].id = "track-1".into();
    assert!(invalid_reason(&p).contains("track-1"));

    let mut p = base.clone();
    p.cues[0].track_id = "gone".into();
    assert!(invalid_reason(&p).contains("gone"));

    let mut p = base.clone();
    p.cues[0].type_id = "no-type".into();
    assert!(invalid_reason(&p).contains("no-type"));

    for color in ["blue", "#12345", "#GGGGGG", "#1234567"] {
        let mut p = base.clone();
        p.tracks[0].color = color.into();
        assert!(invalid_reason(&p).contains(color), "{color}");
    }

    let mut p = base.clone();
    p.tracks[0].offset_frames = 2_592_000;
    assert!(invalid_reason(&p).contains("offset"));

    for pre_roll in [-1.0, 3600.5, f64::NAN] {
        let mut p = base.clone();
        p.tracks[0].pre_roll_seconds = pre_roll;
        assert!(invalid_reason(&p).contains("pre-roll"), "{pre_roll}");
    }

    let mut p = base.clone();
    p.cues[1].fade_up = Some(-1.0);
    assert!(invalid_reason(&p).contains("fade"));

    let mut p = base.clone();
    p.cue_types[0].id.clear();
    assert!(invalid_reason(&p).contains("id"));

    assert_eq!(validate(&base), Ok(()));
}

#[test]
fn values_the_file_format_cannot_hold_are_invalid_on_load() {
    let (_dir, path) = show_dir();
    for (from, to) in [
        ("\"frameRate\": \"30\"", "\"frameRate\": \"60\""),
        ("\"frame\": 300", "\"frame\": -3"),
        ("\"offsetFrames\": 108000", "\"offsetFrames\": 9999999"),
    ] {
        fs::write(&path, fixture_text().replace(from, to)).unwrap();
        assert!(
            matches!(load(&path).unwrap_err(), ProjectError::Invalid(_)),
            "{to}"
        );
    }
}

#[test]
fn save_refuses_an_invalid_project_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.cuebo");
    let mut project = fixture_project();
    project.cues[0].track_id = "gone".into();
    assert!(matches!(
        save(&path, &project),
        Err(ProjectError::Invalid(_))
    ));
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn failed_save_leaves_the_old_file_untouched() {
    use std::os::unix::fs::PermissionsExt;

    let (dir, path) = show_dir();
    let mut project = fixture_project();
    project.tracks[0].name = "changed".into();

    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = save(&path, &project);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

    assert!(matches!(result, Err(ProjectError::Io(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), fixture_text());
}

#[test]
fn save_leaves_no_temp_file_behind() {
    let (dir, path) = show_dir();
    save(&path, &fixture_project()).unwrap();
    save(&dir.path().join("second.cuebo"), &fixture_project()).unwrap();
    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["second.cuebo", "show.cuebo"]);
}

#[cfg(unix)]
#[test]
fn a_new_project_file_is_readable_by_others_and_an_old_one_keeps_its_mode() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.cuebo");
    save(&path, &fixture_project()).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o644
    );

    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    save(&path, &fixture_project()).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[cfg(windows)]
#[test]
fn a_relative_path_cannot_jump_to_a_drive() {
    let dir = TempDir::new().unwrap();
    let media = MediaRef {
        relative_path: Some("C:/Windows/win.ini".into()),
        absolute_path: "Z:\\nowhere\\a.wav".into(),
        ..MediaRef::default()
    };
    assert_eq!(resolve_media(dir.path(), &media), None);
}

fn v6_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/project-v6.cuebo")
}

fn json_of(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Media that cannot be found keeps its paths; only the absolute ones depend on the folder.
fn without_absolute_paths(mut json: serde_json::Value) -> serde_json::Value {
    for track in json["tracks"].as_array_mut().unwrap() {
        for media in track["media"].as_object_mut().unwrap().values_mut() {
            if let Some(media) = media.as_object_mut() {
                media.remove("absolutePath");
            }
        }
    }
    json
}

fn saved_paths_aside(path: &Path) -> serde_json::Value {
    without_absolute_paths(json_of(path))
}

#[test]
fn the_v8_fixture_saves_back_the_same() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/project-v8.cuebo");
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("show.cuebo");
    fs::copy(&fixture, &path).unwrap();
    let loaded = load(&path).unwrap().project;
    save(&path, &loaded).unwrap();
    assert_eq!(
        saved_paths_aside(&path),
        without_absolute_paths(json_of(&fixture))
    );
    assert_eq!(load(&path).unwrap().project, loaded);
}

#[test]
fn a_v5_file_opens_with_offset_zero_and_shown() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/project-v5.cuebo");
    assert_eq!(json_of(&path)["schemaVersion"], 5);
    let project = load(&path).unwrap().project;
    for track in &project.tracks {
        for (_, media) in track.media.iter() {
            if let Some(media) = media {
                assert_eq!(media.offset_seconds, 0.0);
                assert!(!media.hidden);
            }
        }
    }
}

#[test]
fn video_slots_survive_a_save_and_load() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("show.cuebo");
    fs::copy(v6_fixture(), &path).unwrap();
    let loaded = load(&path).unwrap();
    let media = &loaded.project.tracks[0].media;
    assert_eq!(media.aux1.as_ref().unwrap().offset_seconds, -2.5);
    assert!(!media.aux1.as_ref().unwrap().hidden);
    let aux2 = loaded.project.tracks[1].media.aux2.as_ref().unwrap();
    assert!(aux2.hidden);
    let slots: Vec<_> = loaded
        .media
        .iter()
        .map(|m| (m.track_id.as_str(), m.slot))
        .collect();
    assert_eq!(
        slots,
        [
            ("track-1", MediaSlot::Main),
            ("track-1", MediaSlot::Aux1),
            ("track-2", MediaSlot::Main),
            ("track-2", MediaSlot::Aux2),
            ("track-3", MediaSlot::Main),
        ]
    );

    save(&path, &loaded.project).unwrap();
    let mut fixture = json_of(&v6_fixture());
    fixture["schemaVersion"] = 8.into();
    for track in fixture["tracks"].as_array_mut().unwrap() {
        track["hiddenCueTypes"] = serde_json::json!([]);
        for (slot, media) in track["media"].as_object_mut().unwrap() {
            if let Some(media) = media.as_object_mut() {
                media.insert("gainDb".into(), 0.0.into());
                media.insert("muted".into(), (slot != "main").into());
            }
        }
    }
    fixture["cueTypeVisibility"] = "project".into();
    assert_eq!(saved_paths_aside(&path), without_absolute_paths(fixture));
    assert_eq!(load(&path).unwrap().project, loaded.project);
}

fn with_aux1_offset(offset: f64) -> Project {
    let mut project = fixture_project();
    project.tracks[0].media.aux1 = Some(MediaRef {
        absolute_path: "/shows/video/a.mp4".into(),
        offset_seconds: offset,
        ..MediaRef::default()
    });
    project
}

#[test]
fn an_offset_outside_an_hour_is_invalid() {
    for offset in [3600.001, -3600.001, f64::NAN, f64::INFINITY] {
        assert!(
            invalid_reason(&with_aux1_offset(offset)).contains("offset"),
            "{offset}"
        );
    }
    for offset in [3600.0, -3600.0, 0.0, -2.5] {
        assert_eq!(validate(&with_aux1_offset(offset)), Ok(()), "{offset}");
    }

    let dir = TempDir::new().unwrap();
    let path = dir.path().join("show.cuebo");
    let text = fs::read_to_string(v6_fixture()).unwrap();
    fs::write(
        &path,
        text.replace("\"offsetSeconds\": -2.5", "\"offsetSeconds\": 3600.001"),
    )
    .unwrap();
    assert!(matches!(load(&path), Err(ProjectError::Invalid(_))));
}

#[test]
fn main_with_an_offset_is_invalid() {
    let mut project = fixture_project();
    project.tracks[0]
        .media
        .main
        .as_mut()
        .unwrap()
        .offset_seconds = 1.0;
    assert!(invalid_reason(&project).contains("main"));

    let mut project = fixture_project();
    project.tracks[0].media.main.as_mut().unwrap().hidden = true;
    assert!(invalid_reason(&project).contains("main"));
}

fn with_gain(slot: MediaSlot, gain_db: f64) -> Project {
    let mut project = with_aux1_offset(0.0);
    let media = &mut project.tracks[0].media;
    let media = match slot {
        MediaSlot::Main => &mut media.main,
        _ => &mut media.aux1,
    };
    media.as_mut().unwrap().gain_db = gain_db;
    project
}

#[test]
fn check_media_rejects_bad_gain() {
    for slot in [MediaSlot::Main, MediaSlot::Aux1] {
        for gain in [-60.5, 0.5, f64::NAN, f64::NEG_INFINITY] {
            assert!(
                invalid_reason(&with_gain(slot, gain)).contains("volume"),
                "{slot:?} {gain}"
            );
        }
        for gain in [MIN_SLOT_GAIN_DB, MAX_SLOT_GAIN_DB, -6.5] {
            assert_eq!(validate(&with_gain(slot, gain)), Ok(()), "{slot:?} {gain}");
        }
    }
    assert_eq!((MIN_SLOT_GAIN_DB, MAX_SLOT_GAIN_DB), (-60.0, 0.0));
}

#[test]
fn check_media_rejects_muted_main() {
    let mut project = fixture_project();
    project.tracks[0].media.main.as_mut().unwrap().muted = true;
    assert!(invalid_reason(&project).contains("main"));

    let mut project = with_aux1_offset(0.0);
    project.tracks[0].media.aux1.as_mut().unwrap().muted = true;
    assert_eq!(validate(&project), Ok(()));
}
