use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const MAX_RECENT_PROJECTS: usize = 10;
const MAX_PRE_ROLL_SECONDS: f64 = 3600.0;
const FRAME_RATES: [&str; 4] = ["24", "25", "29.97", "30"];
const SIZED_COLUMNS: [&str; 5] = ["time", "type", "number", "fade", "note"];
const MAX_BINDINGS: usize = 64;
const MAX_BINDING_CHARS: usize = 32;
const FILE: &str = "settings.json";
const BAD_FILE: &str = "settings.bad.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Vi,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackDefaults {
    pub frame_rate: String,
    pub pre_roll_seconds: f64,
}

impl Default for TrackDefaults {
    fn default() -> Self {
        Self {
            frame_rate: "30".into(),
            pre_roll_seconds: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackNumbering {
    #[default]
    NumberAndName,
    NumberOnly,
    NameOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tracks {
    pub numbering: TrackNumbering,
    pub skip_to_start_on_change: bool,
}

impl Default for Tracks {
    fn default() -> Self {
        Self {
            numbering: TrackNumbering::default(),
            skip_to_start_on_change: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowHeight {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CueColumn {
    Number,
    Fade,
    Note,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnChoice {
    pub id: CueColumn,
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cues {
    pub label_on_create: bool,
    pub pause_while_labelling: bool,
    pub default_fade_seconds: Option<f64>,
    pub countdown: bool,
    pub auto_scroll: bool,
    pub playhead_follows_drag: bool,
    pub row_height: RowHeight,
    pub columns: Vec<ColumnChoice>,
    pub column_widths: BTreeMap<String, f64>,
}

impl Default for Cues {
    fn default() -> Self {
        let shown = |id| ColumnChoice { id, shown: true };
        Self {
            label_on_create: false,
            pause_while_labelling: false,
            default_fade_seconds: None,
            countdown: true,
            auto_scroll: true,
            playhead_follows_drag: true,
            row_height: RowHeight::default(),
            columns: vec![
                shown(CueColumn::Number),
                shown(CueColumn::Fade),
                shown(CueColumn::Note),
            ],
            column_widths: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    pub breakdown: bool,
    pub timeline_share: f64,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            breakdown: false,
            timeline_share: 0.6,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Backup {
    pub enabled: bool,
    pub interval_minutes: u32,
    pub keep: u32,
    pub folder: Option<String>,
}

impl Default for Backup {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_minutes: 5,
            keep: 20,
            folder: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NudgeUnit {
    Frames,
    Seconds,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NudgeStep {
    pub amount: u32,
    pub unit: NudgeUnit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NudgeSteps {
    pub small: NudgeStep,
    pub medium: NudgeStep,
    pub large: NudgeStep,
}

impl Default for NudgeSteps {
    fn default() -> Self {
        let step = |amount, unit| NudgeStep { amount, unit };
        Self {
            small: step(1, NudgeUnit::Frames),
            medium: step(10, NudgeUnit::Frames),
            large: step(5, NudgeUnit::Seconds),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    pub nudge: NudgeSteps,
    /// Absent means the stock key; null means no key.
    pub bindings: BTreeMap<String, Option<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// None follows the language of the operating system.
    pub language: Option<Language>,
    /// Most recent first.
    pub recent_projects: Vec<String>,
    pub track_defaults: TrackDefaults,
    pub return_to_start_on_stop: bool,
    pub tracks: Tracks,
    pub cues: Cues,
    pub layout: Layout,
    pub backup: Backup,
    pub shortcuts: Shortcuts,
}

impl Settings {
    fn repaired(mut self) -> Self {
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
        let defaults = &mut self.track_defaults;
        if !FRAME_RATES.contains(&defaults.frame_rate.as_str()) {
            defaults.frame_rate = TrackDefaults::default().frame_rate;
        }
        if !(0.0..=MAX_PRE_ROLL_SECONDS).contains(&defaults.pre_roll_seconds) {
            defaults.pre_roll_seconds = 0.0;
        }

        let cues = &mut self.cues;
        if cues
            .default_fade_seconds
            .is_some_and(|s| !(0.0..=3600.0).contains(&s))
        {
            cues.default_fade_seconds = None;
        }
        let mut ids: Vec<CueColumn> = cues.columns.iter().map(|c| c.id).collect();
        ids.sort_by_key(|id| *id as u8);
        if ids != [CueColumn::Number, CueColumn::Fade, CueColumn::Note] {
            cues.columns = Cues::default().columns;
        }
        cues.column_widths.retain(|column, width| {
            SIZED_COLUMNS.contains(&column.as_str()) && (40.0..=600.0).contains(width)
        });

        if !(0.3..=0.8).contains(&self.layout.timeline_share) {
            self.layout.timeline_share = Layout::default().timeline_share;
        }

        let backup = &mut self.backup;
        if !(1..=120).contains(&backup.interval_minutes) {
            backup.interval_minutes = Backup::default().interval_minutes;
        }
        if !(1..=200).contains(&backup.keep) {
            backup.keep = Backup::default().keep;
        }
        if backup
            .folder
            .as_deref()
            .is_some_and(|folder| folder.trim().is_empty())
        {
            backup.folder = None;
        }

        let stock = NudgeSteps::default();
        let nudge = &mut self.shortcuts.nudge;
        for (step, stock) in [
            (&mut nudge.small, stock.small),
            (&mut nudge.medium, stock.medium),
            (&mut nudge.large, stock.large),
        ] {
            if !(1..=600).contains(&step.amount) {
                step.amount = stock.amount;
            }
        }
        let bindings = &mut self.shortcuts.bindings;
        if bindings.len() > MAX_BINDINGS {
            bindings.clear();
        }
        bindings.retain(|_, key| {
            key.as_ref()
                .is_none_or(|key| key.chars().count() <= MAX_BINDING_CHARS)
        });
        self
    }
}

fn section<T: DeserializeOwned + Default>(
    file: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> T {
    file.get(key)
        .and_then(|value| T::deserialize(value).ok())
        .unwrap_or_default()
}

/// Never fails: a missing or unreadable file gives the defaults, and a file that is not a JSON
/// object is moved to settings.bad.json so the next save does not destroy it. A section that
/// cannot be read falls back to its defaults alone, so one bad value keeps the rest.
pub fn load(dir: &Path) -> Settings {
    let file = dir.join(FILE);
    let Ok(bytes) = fs::read(&file) else {
        return Settings::default();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) else {
        let _ = fs::rename(&file, dir.join(BAD_FILE));
        return Settings::default();
    };
    Settings {
        language: section(&map, "language"),
        recent_projects: section(&map, "recentProjects"),
        track_defaults: section(&map, "trackDefaults"),
        return_to_start_on_stop: section(&map, "returnToStartOnStop"),
        tracks: section(&map, "tracks"),
        cues: section(&map, "cues"),
        layout: section(&map, "layout"),
        backup: section(&map, "backup"),
        shortcuts: section(&map, "shortcuts"),
    }
    .repaired()
}

pub fn save(dir: &Path, settings: &Settings) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut text = serde_json::to_string_pretty(&settings.clone().repaired())?;
    text.push('\n');
    // Written beside the target and renamed, so a crash cannot leave half a file.
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(FILE)).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn custom() -> Settings {
        Settings {
            language: Some(Language::Vi),
            recent_projects: vec!["/shows/a.cuebo".into(), "C:\\shows\\b.cuebo".into()],
            track_defaults: TrackDefaults {
                frame_rate: "29.97".into(),
                pre_roll_seconds: 2.5,
            },
            return_to_start_on_stop: true,
            ..Settings::default()
        }
    }

    fn fixture(name: &str) -> String {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name);
        fs::read_to_string(path).unwrap()
    }

    fn load_text(text: &str) -> (Settings, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), text).unwrap();
        (load(dir.path()), dir)
    }

    #[test]
    fn the_default_settings_match_the_shared_fixture() {
        let expected: serde_json::Value =
            serde_json::from_str(&fixture("settings-default.json")).unwrap();
        assert_eq!(serde_json::to_value(Settings::default()).unwrap(), expected);
    }

    #[test]
    fn a_plan_3_settings_file_keeps_its_values() {
        let (settings, dir) = load_text(&fixture("settings-plan3.json"));
        assert_eq!(settings.language, Some(Language::Vi));
        assert_eq!(
            settings.recent_projects,
            vec!["/shows/opening.cuebo".to_string()]
        );
        assert_eq!(settings.track_defaults.frame_rate, "25");
        assert_eq!(settings.track_defaults.pre_roll_seconds, 2.0);
        assert!(settings.return_to_start_on_stop);
        assert_eq!(settings.cues, Cues::default());
        assert_eq!(settings.backup, Backup::default());
        assert_eq!(settings.shortcuts, Shortcuts::default());
        assert!(!dir.path().join("settings.bad.json").exists());
    }

    #[test]
    fn one_damaged_section_loses_only_itself() {
        let (settings, dir) = load_text(
            r#"{ "language": "vi", "recentProjects": ["/a.cuebo"], "backup": "yes",
                 "cues": { "rowHeight": 7, "countdown": false },
                 "layout": { "breakdown": true } }"#,
        );
        assert_eq!(settings.backup, Backup::default());
        assert_eq!(settings.cues, Cues::default());
        assert_eq!(settings.language, Some(Language::Vi));
        assert_eq!(settings.recent_projects, vec!["/a.cuebo".to_string()]);
        assert!(settings.layout.breakdown);
        assert!(!dir.path().join("settings.bad.json").exists());
    }

    #[test]
    fn values_out_of_range_go_back_to_their_defaults() {
        let long_key = "k".repeat(33);
        let (settings, _dir) = load_text(&format!(
            r#"{{ "layout": {{ "timelineShare": 2.0, "breakdown": true }},
                 "backup": {{ "intervalMinutes": 0, "keep": 1000, "folder": "", "enabled": false }},
                 "cues": {{ "defaultFadeSeconds": -1,
                            "columnWidths": {{ "label": 5, "time": 90, "note": 900 }} }},
                 "shortcuts": {{ "nudge": {{ "small": {{ "amount": 0, "unit": "seconds" }},
                                             "medium": {{ "amount": 601, "unit": "frames" }} }},
                                 "bindings": {{ "dropCue": "Enter", "goToCue": "{long_key}" }} }} }}"#
        ));
        assert!(settings.layout.breakdown);
        assert_eq!(settings.layout.timeline_share, 0.6);
        assert!(!settings.backup.enabled);
        assert_eq!(settings.backup.interval_minutes, 5);
        assert_eq!(settings.backup.keep, 20);
        assert_eq!(settings.backup.folder, None);
        assert_eq!(settings.cues.default_fade_seconds, None);
        assert_eq!(
            settings.cues.column_widths,
            BTreeMap::from([("time".to_string(), 90.0)])
        );
        let nudge = &settings.shortcuts.nudge;
        assert_eq!(
            nudge.small,
            NudgeStep {
                amount: 1,
                unit: NudgeUnit::Seconds
            }
        );
        assert_eq!(nudge.medium.amount, 10);
        assert_eq!(nudge.large, NudgeSteps::default().large);
        assert_eq!(
            settings.shortcuts.bindings,
            BTreeMap::from([("dropCue".to_string(), Some("Enter".to_string()))])
        );
    }

    #[test]
    fn too_many_bindings_are_all_dropped() {
        let bindings: serde_json::Map<String, serde_json::Value> = (0..65)
            .map(|i| (format!("action{i}"), "F1".into()))
            .collect();
        let text = serde_json::json!({ "shortcuts": { "bindings": bindings } }).to_string();
        let (settings, _dir) = load_text(&text);
        assert!(settings.shortcuts.bindings.is_empty());
    }

    #[test]
    fn columns_always_hold_number_fade_and_note_once_each() {
        let default = Cues::default().columns;
        for columns in [
            r#"[{ "id": "number", "shown": false }, { "id": "fade", "shown": true }]"#,
            r#"[{ "id": "fade", "shown": true }, { "id": "fade", "shown": true }, { "id": "note", "shown": true }]"#,
        ] {
            let (settings, _dir) =
                load_text(&format!(r#"{{ "cues": {{ "columns": {columns} }} }}"#));
            assert_eq!(settings.cues.columns, default);
        }
        let (settings, _dir) = load_text(
            r#"{ "cues": { "columns": [{ "id": "note", "shown": false }, { "id": "number", "shown": true },
                                        { "id": "fade", "shown": true }] } }"#,
        );
        let order: Vec<_> = settings
            .cues
            .columns
            .iter()
            .map(|c| (c.id, c.shown))
            .collect();
        assert_eq!(
            order,
            [
                (CueColumn::Note, false),
                (CueColumn::Number, true),
                (CueColumn::Fade, true)
            ]
        );
    }

    #[test]
    fn a_file_that_is_not_a_json_object_is_still_set_aside() {
        let (settings, dir) = load_text(r#"["vi"]"#);
        assert_eq!(settings, Settings::default());
        assert!(!dir.path().join("settings.json").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("settings.bad.json")).unwrap(),
            r#"["vi"]"#
        );
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let settings = load(&dir.path().join("not-made-yet"));
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.language, None);
        assert_eq!(settings.track_defaults.frame_rate, "30");
        assert_eq!(settings.track_defaults.pre_roll_seconds, 0.0);
        assert!(!settings.return_to_start_on_stop);
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        // The config directory does not exist on a first run.
        let config = dir.path().join("io.github.nautiam.cuebo");
        save(&config, &custom()).unwrap();
        assert_eq!(load(&config), custom());
        save(&config, &Settings::default()).unwrap();
        assert_eq!(load(&config), Settings::default());
    }

    #[test]
    fn the_file_uses_the_names_the_interface_expects() {
        let json = serde_json::to_value(custom()).unwrap();
        assert_eq!(json["language"], "vi");
        assert_eq!(
            json["recentProjects"],
            serde_json::json!(["/shows/a.cuebo", "C:\\shows\\b.cuebo"])
        );
        assert_eq!(
            json["trackDefaults"],
            serde_json::json!({ "frameRate": "29.97", "preRollSeconds": 2.5 })
        );
        assert_eq!(json["returnToStartOnStop"], true);
        let default = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(default["language"], serde_json::Value::Null);
    }

    #[test]
    fn corrupt_file_is_set_aside_and_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{ \"language\": \"vi\", ").unwrap();
        assert_eq!(load(dir.path()), Settings::default());
        assert!(!dir.path().join("settings.json").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("settings.bad.json")).unwrap(),
            "{ \"language\": \"vi\", "
        );
        // A second corrupt file replaces the one set aside before.
        fs::write(dir.path().join("settings.json"), "nonsense").unwrap();
        assert_eq!(load(dir.path()), Settings::default());
        assert_eq!(
            fs::read_to_string(dir.path().join("settings.bad.json")).unwrap(),
            "nonsense"
        );
    }

    #[test]
    fn recent_projects_are_capped_at_ten() {
        let dir = tempfile::tempdir().unwrap();
        let many: Vec<String> = (0..14).map(|i| format!("/shows/{i}.cuebo")).collect();
        let settings = Settings {
            recent_projects: many.clone(),
            ..Settings::default()
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()).recent_projects, many[..10]);
    }

    #[test]
    fn a_file_with_fields_missing_or_unknown_keeps_what_it_can() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("settings.json"),
            r#"{ "language": "vi", "theme": "light", "trackDefaults": { "frameRate": "25" } }"#,
        )
        .unwrap();
        let settings = load(dir.path());
        assert_eq!(settings.language, Some(Language::Vi));
        assert_eq!(settings.track_defaults.frame_rate, "25");
        assert_eq!(settings.track_defaults.pre_roll_seconds, 0.0);
        assert!(settings.recent_projects.is_empty());
        assert!(dir.path().join("settings.json").exists());
    }

    #[test]
    fn values_out_of_range_fall_back_to_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("settings.json"),
            r#"{ "trackDefaults": { "frameRate": "23.976", "preRollSeconds": 99999 } }"#,
        )
        .unwrap();
        let settings = load(dir.path());
        assert_eq!(settings.track_defaults, TrackDefaults::default());
        let mut negative = Settings::default();
        negative.track_defaults.pre_roll_seconds = -1.0;
        save(dir.path(), &negative).unwrap();
        assert_eq!(load(dir.path()).track_defaults.pre_roll_seconds, 0.0);
    }
}
