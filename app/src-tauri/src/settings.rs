use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MAX_RECENT_PROJECTS: usize = 10;
const MAX_PRE_ROLL_SECONDS: f64 = 3600.0;
const FRAME_RATES: [&str; 4] = ["24", "25", "29.97", "30"];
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// None follows the language of the operating system.
    pub language: Option<Language>,
    /// Most recent first.
    pub recent_projects: Vec<String>,
    pub track_defaults: TrackDefaults,
    pub return_to_start_on_stop: bool,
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
        self
    }
}

/// Never fails: a missing or unreadable file gives the defaults, and a file that is not valid
/// JSON is moved to settings.bad.json so the next save does not destroy it.
pub fn load(dir: &Path) -> Settings {
    let file = dir.join(FILE);
    let Ok(bytes) = fs::read(&file) else {
        return Settings::default();
    };
    match serde_json::from_slice::<Settings>(&bytes) {
        Ok(settings) => settings.repaired(),
        Err(_) => {
            let _ = fs::rename(&file, dir.join(BAD_FILE));
            Settings::default()
        }
    }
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
        }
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
        assert_eq!(
            json,
            serde_json::json!({
                "language": "vi",
                "recentProjects": ["/shows/a.cuebo", "C:\\shows\\b.cuebo"],
                "trackDefaults": { "frameRate": "29.97", "preRollSeconds": 2.5 },
                "returnToStartOnStop": true
            })
        );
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
