use std::fs;
use std::path::Path;

use cuebo_project::{
    list_templates, load_template, safe_file_stem, save_template, ProjectError, TemplateType,
    MAX_TEMPLATE_TYPES, TEMPLATE_EXTENSION,
};

fn types() -> Vec<TemplateType> {
    [
        ("Lighting", "#F2B33D"),
        ("Đèn chính", "#4c8dff"),
        ("Pyro", "#F2736B"),
    ]
    .into_iter()
    .map(|(name, color)| TemplateType {
        name: name.to_string(),
        color: color.to_string(),
        osc: String::new(),
    })
    .collect()
}

/// The types with an OSC message on the first.
fn types_with_osc() -> Vec<TemplateType> {
    let mut list = types();
    list[0].osc = "/eos/cue/{number}/fire".into();
    list
}

fn write_raw(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(format!("{name}.{TEMPLATE_EXTENSION}")), text).unwrap();
}

#[test]
fn a_safe_name_is_kept_as_typed() {
    assert_eq!(safe_file_stem("Tour 2027").unwrap(), "Tour 2027");
    assert_eq!(safe_file_stem("Đèn chính").unwrap(), "Đèn chính");
    assert_eq!(safe_file_stem("a.b").unwrap(), "a.b");
    assert_eq!(safe_file_stem(&"x".repeat(80)).unwrap(), "x".repeat(80));
    assert_eq!(safe_file_stem("CONSOLE").unwrap(), "CONSOLE");
    assert_eq!(safe_file_stem("COM10").unwrap(), "COM10");
}

#[test]
fn names_that_could_leave_the_folder_are_refused() {
    let long = "x".repeat(81);
    for name in [
        "", "  ", ".", "..", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b",
        "a\nb", "a\u{7}b", "a.", " a", "a ", "CON", "com1", "LPT9", "nul.txt", "Aux.cue", &long,
    ] {
        assert_eq!(
            safe_file_stem(name),
            Err(ProjectError::InvalidName),
            "{name:?}"
        );
    }
    // 80 characters that are each more than one byte are still 80 characters.
    assert!(safe_file_stem(&"é".repeat(80)).is_ok());
    assert!(safe_file_stem(&"é".repeat(81)).is_err());
}

#[test]
fn a_saved_template_loads_with_the_same_types_in_order() {
    let dir = tempfile::tempdir().unwrap();
    // The folder is made on the first save.
    let templates = dir.path().join("Documents").join("Templates");
    save_template(&templates, "Tour 2027", &types(), false).unwrap();
    assert!(templates.join("Tour 2027.cuebo-template").is_file());
    assert_eq!(load_template(&templates, "Tour 2027").unwrap(), types());

    let text = fs::read_to_string(templates.join("Tour 2027.cuebo-template")).unwrap();
    assert!(text.contains("\"format\": \"cuebo-template\""));
    assert!(text.contains("\"schemaVersion\": 2"));
    assert!(text.ends_with('\n'));

    // Names are trimmed on the way in; unknown fields are ignored; a missing file is an I/O error.
    write_raw(
        &templates,
        "Hand",
        r##"{"format":"cuebo-template","schemaVersion":1,"extra":true,
            "cueTypes":[{"name":"  Spaced  ","color":"#A1B2C3","more":1}]}"##,
    );
    assert_eq!(
        load_template(&templates, "Hand").unwrap(),
        vec![TemplateType {
            name: "Spaced".into(),
            color: "#A1B2C3".into(),
            osc: String::new(),
        }]
    );
    assert!(matches!(
        load_template(&templates, "Nothing"),
        Err(ProjectError::Io(_))
    ));
    assert_eq!(
        load_template(&templates, "../Tour 2027"),
        Err(ProjectError::InvalidName)
    );
}

#[test]
fn saving_as_new_refuses_to_replace_a_template() {
    let dir = tempfile::tempdir().unwrap();
    save_template(dir.path(), "Tour", &types(), true).unwrap();
    let before = fs::read(dir.path().join("Tour.cuebo-template")).unwrap();
    let other = vec![TemplateType {
        name: "Only".into(),
        color: "#000000".into(),
        osc: String::new(),
    }];
    assert_eq!(
        save_template(dir.path(), "Tour", &other, true),
        Err(ProjectError::Exists)
    );
    assert_eq!(
        fs::read(dir.path().join("Tour.cuebo-template")).unwrap(),
        before
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    save_template(dir.path(), "Tour", &other, false).unwrap();
    assert_eq!(load_template(dir.path(), "Tour").unwrap(), other);
    assert_eq!(
        save_template(dir.path(), "a/b", &other, false),
        Err(ProjectError::InvalidName)
    );
}

#[test]
fn listing_gives_names_in_order_and_skips_other_files() {
    let dir = tempfile::tempdir().unwrap();
    assert!(list_templates(&dir.path().join("not-made-yet")).is_empty());
    save_template(dir.path(), "beta", &types(), false).unwrap();
    save_template(dir.path(), "Alpha", &types(), false).unwrap();
    save_template(dir.path(), "Đèn", &types(), false).unwrap();
    fs::write(dir.path().join("notes.txt"), "x").unwrap();
    fs::write(dir.path().join("Tour.cuebo"), "x").unwrap();
    fs::write(dir.path().join("CON.cuebo-template"), "x").unwrap();
    fs::write(dir.path().join(".cuebo-template"), "x").unwrap();
    fs::create_dir(dir.path().join("Folder.cuebo-template")).unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    save_template(&dir.path().join("sub"), "Inside", &types(), false).unwrap();
    assert_eq!(list_templates(dir.path()), vec!["Alpha", "beta", "Đèn"]);
    // A path that is a file, not a folder, lists nothing.
    assert!(list_templates(&dir.path().join("notes.txt")).is_empty());
}

#[test]
fn a_file_that_is_not_a_template_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let wrap = |types: &str| {
        format!(r##"{{"format":"cuebo-template","schemaVersion":1,"cueTypes":{types}}}"##)
    };
    let many = format!(
        "[{}]",
        vec![r##"{"name":"a","color":"#000000"}"##; MAX_TEMPLATE_TYPES + 1].join(",")
    );
    let just_enough = format!(
        "[{}]",
        vec![r##"{"name":"a","color":"#000000"}"##; MAX_TEMPLATE_TYPES].join(",")
    );
    let long_name = format!(r##"[{{"name":"{}","color":"#000000"}}]"##, "n".repeat(41));
    let long_osc = format!(
        r##"[{{"name":"a","color":"#000000","osc":"/{}"}}]"##,
        "é".repeat(512)
    );
    let cases = [
        ("other json", r#"{"hello":"world"}"#.to_string()),
        ("not json", "just text".to_string()),
        ("a list", "[]".to_string()),
        (
            "wrong format",
            r##"{"format":"cuebo-project","schemaVersion":1,"cueTypes":[]}"##.to_string(),
        ),
        (
            "version 3",
            r##"{"format":"cuebo-template","schemaVersion":3,"cueTypes":[]}"##.to_string(),
        ),
        (
            "version 0",
            r##"{"format":"cuebo-template","schemaVersion":0,"cueTypes":[]}"##.to_string(),
        ),
        ("long osc", wrap(&long_osc)),
        (
            "no version",
            r##"{"format":"cuebo-template","cueTypes":[]}"##.to_string(),
        ),
        (
            "no types",
            r##"{"format":"cuebo-template","schemaVersion":1}"##.to_string(),
        ),
        ("short colour", wrap(r##"[{"name":"a","color":"#12"}]"##)),
        ("no hash", wrap(r##"[{"name":"a","color":"123456"}]"##)),
        ("not hex", wrap(r##"[{"name":"a","color":"#12345G"}]"##)),
        ("empty name", wrap(r##"[{"name":"","color":"#000000"}]"##)),
        (
            "blank name",
            wrap(r##"[{"name":"   ","color":"#000000"}]"##),
        ),
        ("long name", wrap(&long_name)),
        ("201 types", wrap(&many)),
        ("no colour", wrap(r##"[{"name":"a"}]"##)),
    ];
    for (label, text) in cases {
        write_raw(dir.path(), "bad", &text);
        assert_eq!(
            load_template(dir.path(), "bad"),
            Err(ProjectError::NotATemplate),
            "{label}"
        );
    }
    write_raw(dir.path(), "edge", &wrap(&just_enough));
    assert_eq!(
        load_template(dir.path(), "edge").unwrap().len(),
        MAX_TEMPLATE_TYPES
    );
    write_raw(
        dir.path(),
        "edge",
        &wrap(&format!(
            r##"[{{"name":"{}","color":"#000000"}}]"##,
            "n".repeat(40)
        )),
    );
    assert!(load_template(dir.path(), "edge").is_ok());

    // More than one mebibyte is refused without being read as JSON.
    write_raw(dir.path(), "huge", &" ".repeat(1024 * 1024 + 1));
    assert_eq!(
        load_template(dir.path(), "huge"),
        Err(ProjectError::NotATemplate)
    );
    // A folder with the template's name is not a template either.
    fs::create_dir(dir.path().join("folder.cuebo-template")).unwrap();
    assert_eq!(
        load_template(dir.path(), "folder"),
        Err(ProjectError::NotATemplate)
    );

    // Saving follows the same rules.
    let bad = |name: &str, color: &str| {
        vec![TemplateType {
            name: name.into(),
            color: color.into(),
            osc: String::new(),
        }]
    };
    for list in [
        bad("", "#000000"),
        bad("  ", "#000000"),
        bad("a", "#12"),
        bad(&"n".repeat(41), "#000000"),
        vec![TemplateType {
            osc: "x".repeat(513),
            ..bad("a", "#000000")[0].clone()
        }],
        vec![bad("a", "#000000")[0].clone(); MAX_TEMPLATE_TYPES + 1],
    ] {
        assert_eq!(
            save_template(dir.path(), "new", &list, false),
            Err(ProjectError::NotATemplate)
        );
    }
    assert!(!dir.path().join("new.cuebo-template").exists());
}

#[test]
fn a_failed_save_leaves_the_old_template() {
    let dir = tempfile::tempdir().unwrap();
    save_template(dir.path(), "Tour", &types(), false).unwrap();
    let before = fs::read(dir.path().join("Tour.cuebo-template")).unwrap();

    // A list that breaks the rules is refused before anything is written.
    let bad = vec![TemplateType {
        name: "".into(),
        color: "#000000".into(),
        osc: String::new(),
    }];
    assert_eq!(
        save_template(dir.path(), "Tour", &bad, false),
        Err(ProjectError::NotATemplate)
    );

    // A folder where the file should go cannot be replaced by a file: the last step fails.
    let blocked = dir.path().join("Blocked.cuebo-template");
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("keep.txt"), "old").unwrap();
    assert!(matches!(
        save_template(dir.path(), "Blocked", &types(), false),
        Err(ProjectError::Io(_))
    ));
    assert_eq!(fs::read_to_string(blocked.join("keep.txt")).unwrap(), "old");

    // A folder that cannot be made, because a file is in the way, fails as well.
    let in_the_way = dir.path().join("file");
    fs::write(&in_the_way, "x").unwrap();
    assert!(matches!(
        save_template(&in_the_way.join("Templates"), "Tour", &types(), false),
        Err(ProjectError::Io(_))
    ));

    // The old template is as it was, and no temporary file is left.
    assert_eq!(
        fs::read(dir.path().join("Tour.cuebo-template")).unwrap(),
        before
    );
    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec!["Blocked.cuebo-template", "Tour.cuebo-template", "file"]
    );
}

#[test]
fn a_version_1_template_opens_with_no_osc_and_a_save_writes_version_2() {
    let dir = tempfile::tempdir().unwrap();
    write_raw(
        dir.path(),
        "Old",
        r##"{"format":"cuebo-template","schemaVersion":1,
            "cueTypes":[{"name":"Lighting","color":"#F2B33D"}]}"##,
    );
    let loaded = load_template(dir.path(), "Old").unwrap();
    assert_eq!(loaded[0].osc, "");
    save_template(dir.path(), "Old", &loaded, false).unwrap();
    let text = fs::read_to_string(dir.path().join("Old.cuebo-template")).unwrap();
    assert!(text.contains("\"schemaVersion\": 2"), "{text}");
    assert!(text.contains("\"osc\": \"\""), "{text}");
}

#[test]
fn the_osc_of_each_type_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    save_template(dir.path(), "Tour", &types_with_osc(), false).unwrap();
    assert_eq!(load_template(dir.path(), "Tour").unwrap(), types_with_osc());

    let edge = vec![TemplateType {
        osc: "é".repeat(512),
        ..types()[0].clone()
    }];
    save_template(dir.path(), "Edge", &edge, false).unwrap();
    assert_eq!(load_template(dir.path(), "Edge").unwrap(), edge);
}

#[test]
fn the_version_2_fixture_opens() {
    let dir = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/template-v2.cuebo-template");
    fs::copy(&fixture, dir.path().join("Shared.cuebo-template")).unwrap();
    let loaded = load_template(dir.path(), "Shared").unwrap();
    let osc: Vec<_> = loaded.iter().map(|t| t.osc.as_str()).collect();
    assert_eq!(osc, ["/eos/cue/{number}/fire", "", "/qlab/go"]);
}
