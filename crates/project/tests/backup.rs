use std::fs;
use std::path::{Path, PathBuf};

use cuebo_project::{
    backup_name, backup_origin, is_backup, load, save, write_backup, CueType, Project, ProjectError,
};

fn project(note: &str) -> Project {
    Project {
        tracks: vec![],
        cue_types: vec![CueType {
            id: "type-1".into(),
            name: note.into(),
            color: "#F2B33D".into(),
            hidden: false,
            locked: false,
            osc: String::new(),
        }],
        ..Project::default()
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn stamp(second: u32) -> String {
    format!("2026-12-15 21.30.{second:02}")
}

#[test]
fn a_backup_is_a_project_file_named_after_the_project_and_the_time() {
    let dir = tempfile::tempdir().unwrap();
    let written = write_backup(
        dir.path(),
        "Tour",
        "2026-12-15 21.30.05",
        &project("Lighting"),
        20,
    )
    .unwrap();
    assert_eq!(written, dir.path().join("Tour 2026-12-15 21.30.05.cuebo"));
    assert_eq!(load(&written).unwrap().project, project("Lighting"));
    // Writing the same second again replaces that file.
    let again = write_backup(
        dir.path(),
        "Tour",
        "2026-12-15 21.30.05",
        &project("Changed"),
        20,
    )
    .unwrap();
    assert_eq!(again, written);
    assert_eq!(load(&written).unwrap().project, project("Changed"));
    assert_eq!(names(dir.path()).len(), 1);
}

#[test]
fn a_backup_is_written_without_indentation_while_a_saved_project_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let written = write_backup(dir.path(), "Tour", &stamp(5), &project("Lighting"), 20).unwrap();
    let text = fs::read_to_string(&written).unwrap();
    assert_eq!(text.trim_end().lines().count(), 1, "{text}");
    assert_eq!(load(&written).unwrap().project, project("Lighting"));

    let saved = dir.path().join("Show.cuebo");
    save(&saved, &project("Lighting")).unwrap();
    assert!(fs::read_to_string(&saved)
        .unwrap()
        .contains("\n  \"schemaVersion\""));
}

#[test]
fn only_the_newest_are_kept_for_that_project() {
    let dir = tempfile::tempdir().unwrap();
    for second in 0..5 {
        write_backup(dir.path(), "Tour", &stamp(second), &project("a"), 3).unwrap();
    }
    assert_eq!(
        names(dir.path()),
        vec![
            "Tour 2026-12-15 21.30.02.cuebo",
            "Tour 2026-12-15 21.30.03.cuebo",
            "Tour 2026-12-15 21.30.04.cuebo",
        ]
    );
    // A keep of zero still keeps the newest one.
    write_backup(dir.path(), "Tour", &stamp(9), &project("a"), 0).unwrap();
    assert_eq!(names(dir.path()), vec!["Tour 2026-12-15 21.30.09.cuebo"]);
}

#[test]
fn other_projects_and_other_files_are_never_pruned() {
    let dir = tempfile::tempdir().unwrap();
    let others = [
        "Other 2026-12-15 21.30.00.cuebo",
        "Tour.cuebo",
        "Tour notes.txt",
        "Tour 2026-12-15.cuebo",
        "Tour 2 2026-12-15 21.30.00.cuebo",
        "tour 2026-12-15 21.30.00.cuebo",
        "Tour 2026-12-15 21.30.00.cuebo.bak",
        "Tour 2026-13-40 99.99.99.cuebo",
    ];
    for name in others {
        fs::write(dir.path().join(name), "keep me").unwrap();
    }
    // A folder with a backup's name is not a backup either.
    fs::create_dir(dir.path().join("Tour 2026-12-15 21.29.00.cuebo")).unwrap();
    for second in 1..4 {
        write_backup(dir.path(), "Tour", &stamp(second), &project("a"), 1).unwrap();
    }
    let mut expected: Vec<String> = others.iter().map(|name| name.to_string()).collect();
    expected.push("Tour 2026-12-15 21.29.00.cuebo".into());
    expected.push("Tour 2026-12-15 21.30.03.cuebo".into());
    expected.sort();
    assert_eq!(names(dir.path()), expected);
    for name in others {
        assert_eq!(
            fs::read_to_string(dir.path().join(name)).unwrap(),
            "keep me"
        );
    }
}

#[test]
fn a_stamp_that_is_not_a_date_and_time_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for bad in [
        "../x",
        "2026-13-40 99.99.99",
        "2026-12-15 21:30:05",
        "2026-12-15 21.30.0",
        "2026-12-15 21.30.050",
        "2026-12-15T21.30.05",
        "2026-00-15 21.30.05",
        "2026-12-32 21.30.05",
        "2026-12-15 24.30.05",
        "2026-12-15 21.60.05",
        "2026-12-15 21.30.60",
        "+026-12-15 21.30.05",
        "2026-12-15 21.30.0é",
        "",
    ] {
        assert_eq!(
            write_backup(dir.path(), "Tour", bad, &project("a"), 3),
            Err(ProjectError::InvalidName),
            "{bad:?}"
        );
    }
    assert!(names(dir.path()).is_empty());
    // The edges that are allowed, including a day that does not exist.
    for good in [
        "0000-01-01 00.00.00",
        "9999-12-31 23.59.59",
        "2026-02-30 12.00.00",
    ] {
        write_backup(dir.path(), "Tour", good, &project("a"), 9).unwrap();
    }
}

#[test]
fn a_name_the_system_cannot_store_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["", "../Tour", "a/b", "CON", "Tour.", " Tour"] {
        assert_eq!(
            write_backup(dir.path(), name, &stamp(1), &project("a"), 3),
            Err(ProjectError::InvalidName),
            "{name:?}"
        );
    }
    assert!(names(dir.path()).is_empty());
}

#[test]
fn the_folder_is_made_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Cuebo").join("Backups");
    let written = write_backup(&folder, "Tour", &stamp(1), &project("a"), 3).unwrap();
    assert!(written.is_file());
    assert_eq!(written.parent().unwrap(), folder);
}

#[test]
fn a_folder_that_cannot_be_written_gives_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    // A file where the folder's parent should be fails the same way on every system.
    let file = dir.path().join("file");
    fs::write(&file, "x").unwrap();
    let blocked: PathBuf = file.join("Backups");
    assert!(matches!(
        write_backup(&blocked, "Tour", &stamp(1), &project("a"), 3),
        Err(ProjectError::Io(_))
    ));
    assert_eq!(fs::read_to_string(&file).unwrap(), "x");
    // The folder itself being a file fails too.
    assert!(matches!(
        write_backup(&file, "Tour", &stamp(1), &project("a"), 3),
        Err(ProjectError::Io(_))
    ));
}

#[test]
fn the_origin_of_a_backup_is_its_name_without_the_stamp() {
    assert_eq!(backup_origin("Tour 2026-12-15 21.30.05"), Some("Tour"));
    assert_eq!(
        backup_origin("My Tour 2026-12-15 21.30.05"),
        Some("My Tour")
    );
    assert_eq!(
        backup_origin("Đèn chính 2026-12-15 21.30.05"),
        Some("Đèn chính")
    );
    assert_eq!(backup_origin("a 2026-12-15 21.30.05"), Some("a"));
    for not_a_backup in [
        "Tour",
        "Tour 2026-12-15",
        " 2026-12-15 21.30.05",
        "2026-12-15 21.30.05",
        "Tour 2026-13-40 99.99.99",
        "Tour2026-12-15 21.30.05",
        "Tour 2026-12-15 21.30.05 copy",
        "Tour  2026-12-15 21:30:05",
        "",
        "é",
    ] {
        assert_eq!(backup_origin(not_a_backup), None, "{not_a_backup:?}");
    }
}

#[test]
fn projects_of_the_same_file_name_keep_their_own_backups() {
    let dir = tempfile::tempdir().unwrap();
    let a = backup_name("Show", "/tourA/Show.cuebo");
    let b = backup_name("Show", "/tourB/Show.cuebo");
    assert_ne!(a, b);
    for second in 1..=3 {
        write_backup(dir.path(), &a, &stamp(second), &project("a"), 2).unwrap();
        write_backup(dir.path(), &b, &stamp(second + 10), &project("b"), 2).unwrap();
    }
    assert_eq!(
        names(dir.path()),
        [
            format!("{a} {}.cuebo", stamp(2)),
            format!("{a} {}.cuebo", stamp(3)),
            format!("{b} {}.cuebo", stamp(12)),
            format!("{b} {}.cuebo", stamp(13)),
        ]
    );
}

#[test]
fn backups_named_before_projects_were_told_apart_are_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join(format!("Show {}.cuebo", stamp(1)));
    fs::write(&old, "{}").unwrap();
    let name = backup_name("Show", "/tourA/Show.cuebo");
    for second in 2..=4 {
        write_backup(dir.path(), &name, &stamp(second), &project("a"), 1).unwrap();
    }
    assert!(old.is_file());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn a_backup_name_is_the_name_and_eight_hex_digits_of_the_path() {
    // FNV-1a 64 of "/tourA/Show.cuebo", its low 32 bits: the same on every machine and build.
    assert_eq!(backup_name("Show", "/tourA/Show.cuebo"), "Show 541664af");
    let long = "é".repeat(80);
    let name = backup_name(&long, "/x.cuebo");
    assert_eq!(name.chars().count(), 80);
    assert!(name.starts_with(&"é".repeat(71)));
    let dir = tempfile::tempdir().unwrap();
    let written = write_backup(dir.path(), &name, &stamp(1), &project("a"), 1).unwrap();
    assert_eq!(
        written
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .chars()
            .count(),
        80 + 1 + 19
    );
    // Cut where a space or a dot would end the name, those go.
    let edge = format!("{} .x{}", "a".repeat(69), "b".repeat(20));
    assert_eq!(
        backup_name(&edge, "/x.cuebo"),
        format!("{} d7f6f7d8", "a".repeat(69))
    );
}

#[test]
fn the_origin_of_a_backup_leaves_out_the_digits_of_its_path() {
    let name = backup_name("Show", "/tourA/Show.cuebo");
    let stem = format!("{name} {}", stamp(5));
    assert_eq!(backup_origin(&stem), Some("Show"));
    assert_eq!(
        backup_origin("My Show a1b2c3d4 2026-12-15 21.30.05"),
        Some("My Show")
    );
    // Only lowercase hex, and never the whole name.
    assert_eq!(
        backup_origin("Show A1B2C3D4 2026-12-15 21.30.05"),
        Some("Show A1B2C3D4")
    );
    assert_eq!(
        backup_origin("a1b2c3d4 2026-12-15 21.30.05"),
        Some("a1b2c3d4")
    );
    // An old backup of a project named so loses those digits too, as a new one would.
    assert_eq!(
        backup_origin("Show a1b2c3d4 2026-12-15 21.30.05"),
        Some("Show")
    );
}

#[test]
fn only_files_directly_in_the_backup_folder_count_as_backups() {
    let dir = tempfile::tempdir().unwrap();
    let inside = dir.path().join("Tour 2026-12-15 21.30.05.cuebo");
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    let deeper = sub.join("Tour 2026-12-15 21.30.05.cuebo");
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = elsewhere.path().join("Tour 2026-12-15 21.30.05.cuebo");
    for file in [&inside, &deeper, &outside] {
        fs::write(file, "x").unwrap();
    }
    assert!(is_backup(dir.path(), &inside));
    assert!(!is_backup(dir.path(), &deeper));
    assert!(!is_backup(dir.path(), &outside));
    assert!(!is_backup(dir.path(), &dir.path().join("Tour.cuebo")));
    assert!(!is_backup(
        dir.path(),
        &dir.path().join("Tour 2026-12-15 21.30.05.txt")
    ));
    // A path spelled with `..` is still the same folder.
    assert!(is_backup(
        &sub,
        &sub.join("..")
            .join("sub")
            .join("Tour 2026-12-15 21.30.05.cuebo")
    ));
    // A file that is not there cannot be resolved, so the paths are compared as written.
    assert!(is_backup(
        Path::new("/no/such/folder"),
        Path::new("/no/such/folder/Tour 2026-12-15 21.30.05.cuebo")
    ));
    assert!(!is_backup(
        Path::new("/no/such/folder"),
        Path::new("/no/such/other/Tour 2026-12-15 21.30.05.cuebo")
    ));
}
