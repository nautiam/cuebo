use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use timecode::FrameRate;

// Default is for a new project, which hides per track; a file without `cueTypeVisibility` is from
// before version 7 and gets `Project` from serde instead, so it shows as it did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub tracks: Vec<Track>,
    pub cue_types: Vec<CueType>,
    pub cues: Vec<Cue>,
    #[serde(default = "project_visibility")]
    pub cue_type_visibility: CueTypeVisibility,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CueTypeVisibility {
    #[default]
    PerTrack,
    Project,
}

fn project_visibility() -> CueTypeVisibility {
    CueTypeVisibility::Project
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub name: String,
    pub color: String,
    pub media: MediaSlots,
    #[serde(with = "rate_label")]
    pub frame_rate: FrameRate,
    /// Timecode at the first sample of the track, in frames since 00:00:00:00.
    pub offset_frames: u64,
    pub pre_roll_seconds: f64,
    /// `None` follows the settings.
    #[serde(default)]
    pub end_of_track: Option<EndOfTrack>,
    /// Channels of the main media that carry LTC, left out of the music.
    #[serde(default)]
    pub ltc_channels: Vec<u16>,
    /// Only read when cue types are hidden per track.
    #[serde(default)]
    pub hidden_cue_types: Vec<String>,
}

/// What happens when a track plays to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndOfTrack {
    Stop,
    PlayNext,
    Advance,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "MediaSlotsInFile")]
pub struct MediaSlots {
    pub main: Option<MediaRef>,
    pub aux1: Option<MediaRef>,
    pub aux2: Option<MediaRef>,
}

impl MediaSlots {
    pub fn iter(&self) -> [(MediaSlot, &Option<MediaRef>); 3] {
        [
            (MediaSlot::Main, &self.main),
            (MediaSlot::Aux1, &self.aux1),
            (MediaSlot::Aux2, &self.aux2),
        ]
    }

    pub fn iter_mut(&mut self) -> [(MediaSlot, &mut Option<MediaRef>); 3] {
        [
            (MediaSlot::Main, &mut self.main),
            (MediaSlot::Aux1, &mut self.aux1),
            (MediaSlot::Aux2, &mut self.aux2),
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaSlot {
    Main,
    Aux1,
    Aux2,
}

pub const MIN_SLOT_GAIN_DB: f64 = -60.0;
pub const MAX_SLOT_GAIN_DB: f64 = 0.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRef {
    /// Relative to the project file's folder, with `/` separators. Rewritten on every save.
    pub relative_path: Option<String>,
    pub absolute_path: String,
    /// Positive starts the video later than the music. Always 0 in the main slot.
    pub offset_seconds: f64,
    /// Always false in the main slot.
    pub hidden: bool,
    pub gain_db: f64,
    /// Always false in the main slot.
    pub muted: bool,
}

// `muted` left out depends on the slot, which serde cannot see from inside a `MediaRef`.
#[derive(Deserialize)]
struct MediaSlotsInFile {
    main: Option<MediaRefInFile>,
    aux1: Option<MediaRefInFile>,
    aux2: Option<MediaRefInFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaRefInFile {
    relative_path: Option<String>,
    absolute_path: String,
    #[serde(default)]
    offset_seconds: f64,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    gain_db: f64,
    #[serde(default, deserialize_with = "present_bool")]
    muted: Option<bool>,
}

fn present_bool<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(value).map(Some)
}

impl MediaRefInFile {
    // Before version 8 an aux slot played no sound, so one without `muted` opens muted.
    fn into_slot(self, slot: MediaSlot) -> MediaRef {
        MediaRef {
            relative_path: self.relative_path,
            absolute_path: self.absolute_path,
            offset_seconds: self.offset_seconds,
            hidden: self.hidden,
            gain_db: self.gain_db,
            muted: self.muted.unwrap_or(slot != MediaSlot::Main),
        }
    }
}

impl From<MediaSlotsInFile> for MediaSlots {
    fn from(file: MediaSlotsInFile) -> Self {
        MediaSlots {
            main: file.main.map(|media| media.into_slot(MediaSlot::Main)),
            aux1: file.aux1.map(|media| media.into_slot(MediaSlot::Aux1)),
            aux2: file.aux2.map(|media| media.into_slot(MediaSlot::Aux2)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CueType {
    pub id: String,
    pub name: String,
    pub color: String,
    pub hidden: bool,
    pub locked: bool,
    /// The OSC message a new cue of this type starts with.
    #[serde(default)]
    pub osc: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    pub id: String,
    pub track_id: String,
    /// Frames from the first sample of the track, at the track's frame rate.
    pub frame: u64,
    pub type_id: String,
    pub label: String,
    pub number: Option<String>,
    pub fade_up: Option<f64>,
    pub fade_down: Option<f64>,
    pub fade_to_next: bool,
    pub note: String,
    /// `None` is a timecode cue; a follower's `frame` is still its resolved position.
    #[serde(default)]
    pub trigger: Option<Trigger>,
    #[serde(default)]
    pub osc: String,
    #[serde(default)]
    pub command: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trigger {
    pub kind: TriggerKind,
    pub delay_seconds: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TriggerKind {
    WithPrevious,
    AfterPrevious,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProjectError {
    Io(String),
    NotAProject,
    NewerVersion { found: u32 },
    Invalid(String),
    InvalidName,
    Exists,
    NotATemplate,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectError::Io(reason) => write!(f, "{reason}"),
            ProjectError::NotAProject => f.write_str("not a Cuebo project file"),
            ProjectError::NewerVersion { found } => {
                write!(f, "made by a newer version of Cuebo (file format {found})")
            }
            ProjectError::Invalid(reason) => write!(f, "{reason}"),
            ProjectError::InvalidName => f.write_str("the name cannot be used as a file name"),
            ProjectError::Exists => f.write_str("a file with this name exists"),
            ProjectError::NotATemplate => f.write_str("not a Cuebo template"),
        }
    }
}

impl std::error::Error for ProjectError {}

mod rate_label {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};
    use timecode::FrameRate;

    pub fn serialize<S: Serializer>(rate: &FrameRate, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match rate {
            FrameRate::F24 => "24",
            FrameRate::F25 => "25",
            FrameRate::F2997Df => "29.97",
            FrameRate::F30 => "30",
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FrameRate, D::Error> {
        let text = String::deserialize(deserializer)?;
        match text.as_str() {
            "24" => Ok(FrameRate::F24),
            "25" => Ok(FrameRate::F25),
            "29.97" => Ok(FrameRate::F2997Df),
            "30" => Ok(FrameRate::F30),
            _ => Err(D::Error::custom(format!("unknown frame rate \"{text}\""))),
        }
    }
}

const MAX_PRE_ROLL_SECONDS: f64 = 3_600.0;
const MAX_MEDIA_OFFSET_SECONDS: f64 = 3_600.0;
const MAX_TRIGGER_DELAY_SECONDS: f64 = 3_600.0;
/// The interface refuses longer OSC and COMMAND cells; a file is held to the same.
pub const MAX_CELL_CHARS: usize = 512;

fn invalid<T>(reason: String) -> Result<T, ProjectError> {
    Err(ProjectError::Invalid(reason))
}

fn unique_ids<'a>(
    kind: &str,
    ids: impl Iterator<Item = &'a String>,
) -> Result<HashSet<&'a str>, ProjectError> {
    let mut seen = HashSet::new();
    for id in ids {
        if id.is_empty() {
            return invalid(format!("a {kind} has an empty id"));
        }
        if !seen.insert(id.as_str()) {
            return invalid(format!("duplicate {kind} id \"{id}\""));
        }
    }
    Ok(seen)
}

pub(crate) fn check_color(color: &str) -> Result<(), ProjectError> {
    let hex = color.strip_prefix('#').unwrap_or("");
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        invalid(format!("colour \"{color}\" is not #RRGGBB"))
    }
}

fn check_fade(cue: &Cue, fade: Option<f64>) -> Result<(), ProjectError> {
    match fade {
        Some(seconds) if !seconds.is_finite() || seconds < 0.0 => invalid(format!(
            "fade of cue \"{}\" must be zero or more seconds",
            cue.id
        )),
        _ => Ok(()),
    }
}

pub(crate) fn fits_cell(text: &str) -> bool {
    text.chars().count() <= MAX_CELL_CHARS
}

fn check_cell(owner: &str, id: &str, field: &str, text: &str) -> Result<(), ProjectError> {
    if fits_cell(text) {
        Ok(())
    } else {
        invalid(format!(
            "{field} of {owner} \"{id}\" is longer than {MAX_CELL_CHARS} characters"
        ))
    }
}

fn check_trigger(cue: &Cue) -> Result<(), ProjectError> {
    match cue.trigger {
        Some(Trigger { delay_seconds, .. })
            if !delay_seconds.is_finite()
                || !(0.0..=MAX_TRIGGER_DELAY_SECONDS).contains(&delay_seconds) =>
        {
            invalid(format!(
                "trigger delay of cue \"{}\" must be between 0 and 3600 seconds",
                cue.id
            ))
        }
        _ => Ok(()),
    }
}

fn check_media(track: &Track) -> Result<(), ProjectError> {
    if let Some(main) = &track.media.main {
        if main.offset_seconds != 0.0 || main.hidden || main.muted {
            return invalid(format!(
                "main media of track \"{}\" cannot have an offset, be hidden or be muted",
                track.name
            ));
        }
    }
    for media in track
        .media
        .iter()
        .into_iter()
        .filter_map(|(_, media)| media.as_ref())
    {
        let offset = media.offset_seconds;
        if !offset.is_finite() || offset.abs() > MAX_MEDIA_OFFSET_SECONDS {
            return invalid(format!(
                "media offset of track \"{}\" must be between -3600 and 3600 seconds",
                track.name
            ));
        }
        if !(MIN_SLOT_GAIN_DB..=MAX_SLOT_GAIN_DB).contains(&media.gain_db) {
            return invalid(format!(
                "media volume of track \"{}\" must be between -60 and 0 dB",
                track.name
            ));
        }
    }
    Ok(())
}

/// Unknown and repeated ids are dropped rather than refused, so a stale id never blocks a file.
pub(crate) fn tidy_hidden_cue_types(project: &mut Project) {
    for track in &mut project.tracks {
        let hidden = std::mem::take(&mut track.hidden_cue_types);
        track.hidden_cue_types = project
            .cue_types
            .iter()
            .filter(|cue_type| hidden.contains(&cue_type.id))
            .map(|cue_type| cue_type.id.clone())
            .collect();
    }
}

pub fn validate(project: &Project) -> Result<(), ProjectError> {
    let tracks = unique_ids("track", project.tracks.iter().map(|t| &t.id))?;
    let types = unique_ids("cue type", project.cue_types.iter().map(|t| &t.id))?;
    unique_ids("cue", project.cues.iter().map(|c| &c.id))?;

    for track in &project.tracks {
        check_color(&track.color)?;
        if track.offset_frames >= track.frame_rate.frames_per_day() {
            return invalid(format!(
                "offset of track \"{}\" is beyond 24 hours",
                track.name
            ));
        }
        let pre_roll = track.pre_roll_seconds;
        if !pre_roll.is_finite() || !(0.0..=MAX_PRE_ROLL_SECONDS).contains(&pre_roll) {
            return invalid(format!(
                "pre-roll of track \"{}\" must be between 0 and 3600 seconds",
                track.name
            ));
        }
        check_media(track)?;
    }
    for cue_type in &project.cue_types {
        check_color(&cue_type.color)?;
        check_cell("cue type", &cue_type.id, "OSC", &cue_type.osc)?;
    }
    for cue in &project.cues {
        if !tracks.contains(cue.track_id.as_str()) {
            return invalid(format!(
                "cue \"{}\" refers to missing track \"{}\"",
                cue.id, cue.track_id
            ));
        }
        if !types.contains(cue.type_id.as_str()) {
            return invalid(format!(
                "cue \"{}\" refers to missing cue type \"{}\"",
                cue.id, cue.type_id
            ));
        }
        check_fade(cue, cue.fade_up)?;
        check_fade(cue, cue.fade_down)?;
        check_trigger(cue)?;
        check_cell("cue", &cue.id, "OSC", &cue.osc)?;
        check_cell("cue", &cue.id, "COMMAND", &cue.command)?;
    }
    Ok(())
}
