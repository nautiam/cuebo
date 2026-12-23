use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const MAX_RECENT_PROJECTS: usize = 10;
const MAX_PRE_ROLL_SECONDS: f64 = 3600.0;
const FRAME_RATES: [&str; 4] = ["24", "25", "29.97", "30"];
const SIZED_COLUMNS: [&str; 9] = [
    "time",
    "type",
    "number",
    "fade",
    "note",
    "trigger",
    "trigDelay",
    "osc",
    "command",
];
const MAX_BINDINGS: usize = 64;
const MAX_BINDING_CHARS: usize = 32;
const DEFAULT_LTC_LEVEL_DB: f64 = -18.0;
const MAX_OFFSET_FRAMES: i32 = 30;
const MAX_ROUTED_DEVICES: usize = 32;
const MAX_ROUTED_CHANNELS: usize = 64;
const MAX_NAME_CHARS: usize = 256;
const MAX_ADDRESS_CHARS: usize = 64;
pub const MAX_OSC_DESTINATIONS: usize = 5;
const MAX_OSC_NAME_CHARS: usize = 64;
const MAX_OSC_OFFSET_MS: i32 = 250;
const MAX_OSC_ALLOWED: usize = 32;
pub const DEFAULT_OSC_LISTEN_PORT: u16 = 8000;
/// The TCP port Eos always listens on for OSC.
pub const DEFAULT_EOS_PORT: u16 = 3037;
const DEFAULT_FREEWHEEL_FRAMES: u32 = 10;
const MAX_FREEWHEEL_FRAMES: u32 = 250;
const MAX_IN_CHANNEL: u16 = 63;
const LTC_SLOT_COUNT: usize = 2;
const MAX_LTC_DELAY_MS: i32 = 250;
const MIN_OVERLAY_FONT_SIZE: i64 = 12;
const MAX_OVERLAY_FONT_SIZE: i64 = 200;
const DEFAULT_OVERLAY_FONT_SIZE: i64 = 48;
const DEFAULT_OVERLAY_BACKGROUND: &str = "#000000B3";
const DEFAULT_VIDEO_WINDOW_WIDTH: u32 = 960;
const DEFAULT_VIDEO_WINDOW_HEIGHT: u32 = 540;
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
    /// What a track whose own choice is null does at its end.
    pub end_of_track: EndOfTrack,
}

impl Default for Tracks {
    fn default() -> Self {
        Self {
            numbering: TrackNumbering::default(),
            skip_to_start_on_change: true,
            end_of_track: EndOfTrack::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndOfTrack {
    #[default]
    Stop,
    PlayNext,
    Advance,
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
    Trigger,
    Osc,
    Command,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnChoice {
    pub id: CueColumn,
    pub shown: bool,
}

/// Keeps the columns this build knows, in order, and leaves out the rest: a file written by a
/// newer Cuebo must not cost the user their column order. Only a list that is not a list at all
/// fails, and then the section goes back to its defaults like any other bad value.
fn known_columns<'de, D>(deserializer: D) -> Result<Vec<ColumnChoice>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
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
    #[serde(deserialize_with = "known_columns")]
    pub columns: Vec<ColumnChoice>,
    pub column_widths: BTreeMap<String, f64>,
}

impl Default for Cues {
    fn default() -> Self {
        let shown = |id| ColumnChoice { id, shown: true };
        let hidden = |id| ColumnChoice { id, shown: false };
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
                hidden(CueColumn::Trigger),
                hidden(CueColumn::Osc),
                hidden(CueColumn::Command),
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
    pub side_width: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            breakdown: false,
            timeline_share: 0.6,
            side_width: 360,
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
    Seconds,
    // A unit from a newer Cuebo: without it the whole shortcuts section is lost, then saved over.
    #[serde(other)]
    Frames,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelSource {
    Left,
    Right,
    Mono,
    Ltc,
    // A kind from a newer Cuebo plays nothing, rather than the whole audio output section lost.
    #[serde(other)]
    Mute,
}

pub const DEFAULT_CACHE_CAP_GB: f64 = 20.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioOutput {
    /// None is the operating system's default output.
    pub device: Option<String>,
    /// The backend's id of `device`, with its host; the label stays for an older Cuebo.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "any_text")]
    pub device_id: Option<String>,
    /// By device name; a device not listed gets the default routing.
    pub routes: BTreeMap<String, Vec<ChannelSource>>,
    pub volume_db: f64,
    /// LTC on devices other than the music's; each plays the channels routed to LTC there.
    #[serde(deserialize_with = "ltc_slots")]
    pub ltc_slots: Vec<LtcSlotSetting>,
    /// The long tracks' cache on disk, in GB of 1024³ bytes.
    pub cache_cap_gb: f64,
}

impl Default for AudioOutput {
    fn default() -> Self {
        Self {
            device: None,
            device_id: None,
            routes: BTreeMap::new(),
            volume_db: 0.0,
            ltc_slots: vec![LtcSlotSetting::default(); LTC_SLOT_COUNT],
            cache_cap_gb: DEFAULT_CACHE_CAP_GB,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LtcSlotSetting {
    pub enabled: bool,
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub delay_ms: i32,
    /// Off in a file from before it: a device routed for music must not start playing it.
    pub music: bool,
}

/// Not a string is none, rather than the whole section lost.
fn any_text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_str().map(str::to_string))
}

/// Never fails, as the window's own reading: a bad field costs only that field of that slot.
fn ltc_slots<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<LtcSlotSetting>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok((0..LTC_SLOT_COUNT)
        .map(|index| {
            let Some(slot) = list.get(index).and_then(serde_json::Value::as_object) else {
                return LtcSlotSetting::default();
            };
            let delay_ms = slot
                .get("delayMs")
                .and_then(serde_json::Value::as_f64)
                .filter(|d| d.fract() == 0.0 && d.abs() <= f64::from(MAX_LTC_DELAY_MS))
                .map_or(0, |d| d as i32);
            LtcSlotSetting {
                enabled: slot.get("enabled") == Some(&serde_json::Value::Bool(true)),
                device: slot
                    .get("device")
                    .and_then(serde_json::Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_string),
                device_id: slot
                    .get("deviceId")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                delay_ms,
                music: slot.get("music") == Some(&serde_json::Value::Bool(true)),
            }
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ltc {
    pub level_db: f64,
    pub muted: bool,
}

impl Default for Ltc {
    fn default() -> Self {
        Self {
            level_db: DEFAULT_LTC_LEVEL_DB,
            muted: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mtc {
    pub enabled: bool,
    /// None is the virtual port named Cuebo.
    pub port: Option<String>,
    pub offset_frames: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtnetMode {
    Unicast,
    #[default]
    Broadcast,
    // A mode from a newer Cuebo: repaired to Art-Net off, never sent where nobody chose.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Artnet {
    pub enabled: bool,
    /// An interface name; None picks one.
    pub interface: Option<String>,
    pub mode: ArtnetMode,
    pub address: String,
    pub offset_frames: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimecodeSettings {
    pub ltc: Ltc,
    pub mtc: Mtc,
    pub artnet: Artnet,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InSource {
    #[default]
    Disabled,
    Ltc,
    Mtc,
    Artnet,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InMode {
    #[default]
    Follow,
    Chase,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LtcIn {
    /// None is the system's default input.
    pub device: Option<String>,
    pub channel: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MtcIn {
    /// None is the virtual input named Cuebo In.
    pub port: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtnetIn {
    /// An interface name; None takes every interface.
    pub interface: Option<String>,
    /// None takes every stream.
    pub stream: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TimecodeIn {
    pub source: InSource,
    pub mode: InMode,
    pub ltc: LtcIn,
    pub mtc: MtcIn,
    pub artnet: ArtnetIn,
    pub offset_frames: i32,
    pub freewheel_frames: u32,
}

impl Default for TimecodeIn {
    fn default() -> Self {
        Self {
            source: InSource::Disabled,
            mode: InMode::Follow,
            ltc: LtcIn::default(),
            mtc: MtcIn::default(),
            artnet: ArtnetIn::default(),
            offset_frames: 0,
            freewheel_frames: DEFAULT_FREEWHEEL_FRAMES,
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
    pub tracks: Tracks,
    pub cues: Cues,
    pub layout: Layout,
    pub backup: Backup,
    pub shortcuts: Shortcuts,
    pub audio_output: AudioOutput,
    pub timecode: TimecodeSettings,
    pub timecode_in: TimecodeIn,
    pub osc: Osc,
    pub video: Video,
    pub exchange: Exchange,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayAlign {
    Top,
    Middle,
    #[default]
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverlayColor {
    #[default]
    CueType,
    Black,
    White,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct NotesOverlay {
    pub enabled: bool,
    pub font_size: i64,
    /// Shrinks the text until it fits the picture.
    pub fit: bool,
    pub align: OverlayAlign,
    pub color: OverlayColor,
    pub show_cue_id: bool,
    /// `#RRGGBB` or `#RRGGBBAA`.
    pub background: String,
}

impl Default for NotesOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            font_size: DEFAULT_OVERLAY_FONT_SIZE,
            fit: true,
            align: OverlayAlign::default(),
            color: OverlayColor::default(),
            show_cue_id: true,
            background: DEFAULT_OVERLAY_BACKGROUND.into(),
        }
    }
}

/// Each field is read alone, so one bad value costs only itself.
fn field_or<T: DeserializeOwned>(
    map: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    fallback: T,
) -> T {
    map.get(key)
        .and_then(|value| T::deserialize(value).ok())
        .unwrap_or(fallback)
}

impl From<serde_json::Value> for NotesOverlay {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        let fallback = Self::default();
        Self {
            enabled: field_or(&map, "enabled", fallback.enabled),
            font_size: field_or(&map, "fontSize", fallback.font_size),
            fit: field_or(&map, "fit", fallback.fit),
            align: field_or(&map, "align", fallback.align),
            color: field_or(&map, "color", fallback.color),
            show_cue_id: field_or(&map, "showCueId", fallback.show_cue_id),
            background: field_or(&map, "background", fallback.background),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct WindowOverlay {
    pub timecode: bool,
    pub countdown: bool,
    pub logo: bool,
}

impl Default for WindowOverlay {
    fn default() -> Self {
        Self {
            timecode: true,
            countdown: true,
            logo: true,
        }
    }
}

impl From<serde_json::Value> for WindowOverlay {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        Self {
            timecode: field_or(&map, "timecode", true),
            countdown: field_or(&map, "countdown", true),
            logo: field_or(&map, "logo", true),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct VideoWindow {
    /// A monitor by name; None is the main one.
    pub monitor: Option<String>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
}

impl Default for VideoWindow {
    fn default() -> Self {
        Self {
            monitor: None,
            x: None,
            y: None,
            width: DEFAULT_VIDEO_WINDOW_WIDTH,
            height: DEFAULT_VIDEO_WINDOW_HEIGHT,
            fullscreen: false,
        }
    }
}

impl From<serde_json::Value> for VideoWindow {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        let fallback = Self::default();
        Self {
            monitor: field_or(&map, "monitor", None),
            x: field_or(&map, "x", None),
            y: field_or(&map, "y", None),
            width: field_or(&map, "width", fallback.width),
            height: field_or(&map, "height", fallback.height),
            fullscreen: field_or(&map, "fullscreen", false),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct Video {
    pub notes_overlay: NotesOverlay,
    pub window_overlay: WindowOverlay,
    pub window: VideoWindow,
}

impl From<serde_json::Value> for Video {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        Self {
            notes_overlay: section(&map, "notesOverlay"),
            window_overlay: section(&map, "windowOverlay"),
            window: section(&map, "window"),
        }
    }
}

/// Where the export dialog last sent cues to ETC Eos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct EosTarget {
    pub host: String,
    pub port: u16,
}

impl Default for EosTarget {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_EOS_PORT,
        }
    }
}

impl From<serde_json::Value> for EosTarget {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        Self {
            host: field_or(&map, "host", String::new()),
            port: match field_or(&map, "port", DEFAULT_EOS_PORT) {
                0 => DEFAULT_EOS_PORT,
                port => port,
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct Exchange {
    pub eos: EosTarget,
}

impl From<serde_json::Value> for Exchange {
    fn from(value: serde_json::Value) -> Self {
        Self {
            eos: section(&object_of(value), "eos"),
        }
    }
}

fn is_overlay_colour(text: &str) -> bool {
    let Some(hex) = text.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OscDestination {
    pub name: String,
    pub host: String,
    pub port: u16,
    /// An interface name; None lets the system choose.
    #[serde(default)]
    pub interface: Option<String>,
    #[serde(default)]
    pub offset_ms: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct OscListen {
    pub enabled: bool,
    /// An interface name; None is 127.0.0.1, this computer only.
    pub interface: Option<String>,
    pub port: u16,
    /// IPv4 addresses; empty takes every sender that reaches the interface.
    pub allowed: Vec<String>,
}

impl Default for OscListen {
    fn default() -> Self {
        Self {
            enabled: false,
            interface: None,
            port: DEFAULT_OSC_LISTEN_PORT,
            allowed: Vec::new(),
        }
    }
}

fn object_of(value: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map,
        _ => serde_json::Map::new(),
    }
}

// Each field is read alone, so one bad value costs only itself.
impl From<serde_json::Value> for OscListen {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        Self {
            enabled: section(&map, "enabled"),
            interface: section(&map, "interface"),
            // A port that does not fit 16 bits reads as 0, which repair turns into the default.
            port: section(&map, "port"),
            allowed: allowed_list(map.get("allowed")),
        }
    }
}

/// Anything there but a list of texts still counts, so it cannot read as the empty list that
/// takes every sender.
fn allowed_list(value: Option<&serde_json::Value>) -> Vec<String> {
    let text =
        |one: &serde_json::Value| one.as_str().map_or_else(|| one.to_string(), str::to_string);
    match value {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(serde_json::Value::Array(list)) => list.iter().map(text).collect(),
        Some(other) => vec![text(other)],
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct Osc {
    /// Off at first: a project from someone else must not send anything by itself.
    pub send: bool,
    pub muted: bool,
    /// Off at first: a receiver that knows only the cues' messages need not see it.
    pub send_state: bool,
    pub destinations: Vec<OscDestination>,
    pub listen: OscListen,
}

impl From<serde_json::Value> for Osc {
    fn from(value: serde_json::Value) -> Self {
        let map = object_of(value);
        // A destination that cannot be read is dropped; the others stay.
        let destinations = match map.get("destinations") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|item| OscDestination::deserialize(item).ok())
                .collect(),
            _ => Vec::new(),
        };
        Self {
            send: section(&map, "send"),
            muted: section(&map, "muted"),
            send_state: section(&map, "sendState"),
            destinations,
            listen: section(&map, "listen"),
        }
    }
}

fn valid_destination(destination: &OscDestination) -> bool {
    let name = destination.name.trim();
    let host = destination.host.trim();
    !name.is_empty()
        && name.chars().count() <= MAX_OSC_NAME_CHARS
        && destination_address(host).is_some()
        && destination.port != 0
}

/// The address a destination's host names: an IPv4 address, or `localhost`.
pub fn destination_address(host: &str) -> Option<Ipv4Addr> {
    let host = host.trim();
    if host.eq_ignore_ascii_case("localhost") {
        return Some(Ipv4Addr::LOCALHOST);
    }
    host.parse().ok()
}

/// Whether a destination would send to the port Cuebo listens on, on this computer.
pub fn sends_to_itself(
    destination: &OscDestination,
    listen: &OscListen,
    address_of: &dyn Fn(&str) -> Option<Ipv4Addr>,
) -> bool {
    let port = if listen.port == 0 {
        DEFAULT_OSC_LISTEN_PORT
    } else {
        listen.port
    };
    if destination.port != port {
        return false;
    }
    let host = destination.host.trim();
    let loopback = Ipv4Addr::LOCALHOST;
    let listening = match listen.interface.as_deref() {
        None => Some(loopback),
        Some(name) => address_of(name),
    };
    let host = if host.eq_ignore_ascii_case("localhost") {
        Some(loopback)
    } else {
        host.parse::<Ipv4Addr>().ok()
    };
    host.is_some_and(|host| host == loopback || Some(host) == listening)
}

/// A save that would make Cuebo hear its own messages is refused, as the settings page does.
pub fn check_osc(
    settings: &Settings,
    address_of: &dyn Fn(&str) -> Option<Ipv4Addr>,
) -> Result<(), String> {
    let osc = &settings.osc;
    match osc
        .destinations
        .iter()
        .find(|one| sends_to_itself(one, &osc.listen, address_of))
    {
        Some(one) => Err(format!(
            "destination {} sends to the port Cuebo listens on",
            one.name
        )),
        None => Ok(()),
    }
}

/// Kept only with its device, and in the form the engine stores.
fn stored_device_id(id: &mut Option<String>, device: Option<&String>) {
    if device.is_none()
        || id.as_deref().is_some_and(|text| {
            text.chars().count() > MAX_NAME_CHARS
                || cuebo_engine::device_watch::stored_id(text).as_deref() != Some(text)
        })
    {
        *id = None;
    }
}

/// The page's ids are checked as the file's are.
pub fn checked_ids(audio: &mut AudioOutput) {
    stored_device_id(&mut audio.device_id, audio.device.as_ref());
    for slot in &mut audio.ltc_slots {
        stored_device_id(&mut slot.device_id, slot.device.as_ref());
    }
}

/// By id when both have one: twins can be saved under one label.
fn same_device(a: &LtcSlotSetting, b: &LtcSlotSetting) -> bool {
    match (&a.device_id, &b.device_id) {
        (Some(a), Some(b)) => a == b,
        _ => a.device == b.device,
    }
}

fn short_name(name: &mut Option<String>) {
    if name
        .as_deref()
        .is_some_and(|text| text.trim().is_empty() || text.chars().count() > MAX_NAME_CHARS)
    {
        *name = None;
    }
}

fn offset_in_range(frames: &mut i32) {
    if !(-MAX_OFFSET_FRAMES..=MAX_OFFSET_FRAMES).contains(frames) {
        *frames = 0;
    }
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
        let all = [
            CueColumn::Number,
            CueColumn::Fade,
            CueColumn::Note,
            CueColumn::Trigger,
            CueColumn::Osc,
            CueColumn::Command,
        ];
        // A file from before a column existed: the missing ones join at the end, off.
        let known = [3, 4, 6].into_iter().find(|n| ids == all[..*n]);
        if let Some(known) = known {
            for id in &all[known..] {
                cues.columns.push(ColumnChoice {
                    id: *id,
                    shown: false,
                });
            }
        } else if ids != all {
            cues.columns = Cues::default().columns;
        }
        cues.column_widths.retain(|column, width| {
            SIZED_COLUMNS.contains(&column.as_str()) && (40.0..=600.0).contains(width)
        });

        if !(0.3..=0.8).contains(&self.layout.timeline_share) {
            self.layout.timeline_share = Layout::default().timeline_share;
        }
        if !(300..=720).contains(&self.layout.side_width) {
            self.layout.side_width = Layout::default().side_width;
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

        let audio = &mut self.audio_output;
        if !(-60.0..=0.0).contains(&audio.volume_db) {
            audio.volume_db = 0.0;
        }
        if !(1.0..=1024.0).contains(&audio.cache_cap_gb) {
            audio.cache_cap_gb = DEFAULT_CACHE_CAP_GB;
        }
        short_name(&mut audio.device);
        if audio.routes.len() > MAX_ROUTED_DEVICES {
            audio.routes.clear();
        }
        for sources in audio.routes.values_mut() {
            sources.truncate(MAX_ROUTED_CHANNELS);
        }
        audio
            .ltc_slots
            .resize_with(LTC_SLOT_COUNT, LtcSlotSetting::default);
        for slot in &mut audio.ltc_slots {
            short_name(&mut slot.device);
            if !(-MAX_LTC_DELAY_MS..=MAX_LTC_DELAY_MS).contains(&slot.delay_ms) {
                slot.delay_ms = 0;
            }
        }
        checked_ids(audio);
        // Two slots on one device would open it twice; the later one waits, off, as the
        // window's own reading does.
        for later in 1..audio.ltc_slots.len() {
            let (earlier, rest) = audio.ltc_slots.split_at_mut(later);
            let slot = &mut rest[0];
            if slot.enabled
                && slot.device.is_some()
                && earlier
                    .iter()
                    .any(|one| one.enabled && same_device(one, slot))
            {
                slot.enabled = false;
            }
        }

        let timecode = &mut self.timecode;
        if !(-40.0..=0.0).contains(&timecode.ltc.level_db) {
            timecode.ltc.level_db = DEFAULT_LTC_LEVEL_DB;
        }
        short_name(&mut timecode.mtc.port);
        offset_in_range(&mut timecode.mtc.offset_frames);
        let artnet = &mut timecode.artnet;
        if artnet.mode == ArtnetMode::Unknown {
            artnet.mode = ArtnetMode::Broadcast;
            artnet.enabled = false;
        }
        short_name(&mut artnet.interface);
        offset_in_range(&mut artnet.offset_frames);
        if artnet.address.chars().count() > MAX_ADDRESS_CHARS {
            artnet.address.clear();
        }

        let osc = &mut self.osc;
        osc.destinations.retain(valid_destination);
        let mut seen = Vec::new();
        // Names are compared without case, as the sender picks a destination by name.
        osc.destinations.retain(|one| {
            let name = one.name.trim().to_lowercase();
            let fresh = !seen.contains(&name);
            seen.push(name);
            fresh
        });
        osc.destinations.truncate(MAX_OSC_DESTINATIONS);
        for one in &mut osc.destinations {
            short_name(&mut one.interface);
            if !(-MAX_OSC_OFFSET_MS..=MAX_OSC_OFFSET_MS).contains(&one.offset_ms) {
                one.offset_ms = 0;
            }
        }
        let listen = &mut osc.listen;
        short_name(&mut listen.interface);
        if listen.port == 0 {
            listen.port = DEFAULT_OSC_LISTEN_PORT;
        }
        let readable = |one: &String| one.trim().parse::<Ipv4Addr>().is_ok();
        // Unreadable ones stay, for the settings to show and so that the list never turns empty,
        // which hears everyone. Readable ones go first, so the cut cannot drop them all.
        listen.allowed.sort_by_key(|one| !readable(one));
        listen.allowed.truncate(MAX_OSC_ALLOWED);
        let input = &mut self.timecode_in;
        short_name(&mut input.ltc.device);
        if input.ltc.channel > MAX_IN_CHANNEL {
            input.ltc.channel = 0;
        }
        short_name(&mut input.mtc.port);
        short_name(&mut input.artnet.interface);
        offset_in_range(&mut input.offset_frames);
        if input.freewheel_frames > MAX_FREEWHEEL_FRAMES {
            input.freewheel_frames = DEFAULT_FREEWHEEL_FRAMES;
        }

        let video = &mut self.video;
        let notes = &mut video.notes_overlay;
        notes.font_size = notes
            .font_size
            .clamp(MIN_OVERLAY_FONT_SIZE, MAX_OVERLAY_FONT_SIZE);
        if !is_overlay_colour(&notes.background) {
            notes.background = DEFAULT_OVERLAY_BACKGROUND.into();
        }
        let window = &mut video.window;
        short_name(&mut window.monitor);
        if window.width == 0 {
            window.width = DEFAULT_VIDEO_WINDOW_WIDTH;
        }
        if window.height == 0 {
            window.height = DEFAULT_VIDEO_WINDOW_HEIGHT;
        }
        self
    }

    /// MTC in on the port MTC goes out on would hear itself.
    pub fn mtc_loops_back(&self) -> bool {
        let input = &self.timecode_in;
        let output = &self.timecode.mtc;
        if input.source != InSource::Mtc || !output.enabled {
            return false;
        }
        match (input.mtc.port.as_deref(), output.port.as_deref()) {
            (Some(input), Some(output)) => input.trim() == output.trim(),
            // The virtual output is listed among the inputs under its own name.
            (Some(input), None) => {
                input.contains(cuebo_engine::VIRTUAL_PORT_NAME)
                    && !input.contains(cuebo_engine::VIRTUAL_INPUT_NAME)
            }
            (None, _) => false,
        }
    }
}

/// Field by field, so one bad value falls back to its own default and keeps the rest.
fn timecode_in(file: &serde_json::Map<String, serde_json::Value>) -> TimecodeIn {
    let empty = serde_json::Map::new();
    let object = |value: Option<&serde_json::Value>| match value {
        Some(serde_json::Value::Object(map)) => map.clone(),
        _ => empty.clone(),
    };
    let map = object(file.get("timecodeIn"));
    let (ltc, mtc, artnet) = (
        object(map.get("ltc")),
        object(map.get("mtc")),
        object(map.get("artnet")),
    );
    let stock = TimecodeIn::default();
    TimecodeIn {
        source: section(&map, "source"),
        mode: section(&map, "mode"),
        ltc: LtcIn {
            device: section(&ltc, "device"),
            channel: section(&ltc, "channel"),
        },
        mtc: MtcIn {
            port: section(&mtc, "port"),
        },
        artnet: ArtnetIn {
            interface: section(&artnet, "interface"),
            stream: section(&artnet, "stream"),
        },
        offset_frames: section(&map, "offsetFrames"),
        freewheel_frames: section::<Option<u32>>(&map, "freewheelFrames")
            .unwrap_or(stock.freewheel_frames),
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

/// For what only reads the settings: a file that cannot be read gives the defaults.
pub fn load(dir: &Path) -> Settings {
    read(dir).unwrap_or_default()
}

/// Only a missing file gives the defaults: one there that cannot be read, say locked by another
/// program, is an error, so its settings are not lost. A file that is not a JSON object is moved
/// to settings.bad.json; a section that cannot be read falls back alone.
pub fn read(dir: &Path) -> io::Result<Settings> {
    let file = dir.join(FILE);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(error) => return Err(error),
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) else {
        let _ = fs::rename(&file, dir.join(BAD_FILE));
        return Ok(Settings::default());
    };
    Ok(Settings {
        language: section(&map, "language"),
        recent_projects: section(&map, "recentProjects"),
        track_defaults: section(&map, "trackDefaults"),
        return_to_start_on_stop: section(&map, "returnToStartOnStop"),
        tracks: section(&map, "tracks"),
        cues: section(&map, "cues"),
        layout: section(&map, "layout"),
        backup: section(&map, "backup"),
        shortcuts: section(&map, "shortcuts"),
        audio_output: section(&map, "audioOutput"),
        timecode: section(&map, "timecode"),
        timecode_in: timecode_in(&map),
        osc: section(&map, "osc"),
        video: section(&map, "video"),
        exchange: section(&map, "exchange"),
    }
    .repaired())
}

pub fn save(dir: &Path, settings: &Settings) -> io::Result<()> {
    // Settings that could not be read were never loaded: writing would lose them.
    match fs::read(dir.join(FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    write_file(
        dir,
        serde_json::to_string_pretty(&settings.clone().repaired())?,
    )
}

/// Puts the video window's place into the file and leaves every other part as it is. A file that
/// cannot be read is not written: closing the window must not replace the user's settings.
pub static SAVING: Mutex<()> = Mutex::new(());

/// Taken by every writer of the settings file, before any other lock.
pub fn saving() -> MutexGuard<'static, ()> {
    SAVING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn save_video_window(dir: &Path, window: &VideoWindow) -> io::Result<()> {
    let bytes = match fs::read(dir.join(FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut settings = Settings::default();
            settings.video.window = window.clone();
            return save(dir, &settings);
        }
        Err(error) => return Err(error),
    };
    let Ok(serde_json::Value::Object(mut map)) = serde_json::from_slice(&bytes) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the settings file is not a JSON object",
        ));
    };
    let video = map
        .entry("video")
        .or_insert_with(|| serde_json::Value::Object(Default::default()));
    if !video.is_object() {
        *video = serde_json::Value::Object(Default::default());
    }
    video["window"] = serde_json::to_value(window)?;
    write_file(dir, serde_json::to_string_pretty(&map)?)
}

/// Puts the ids learnt for `audio`'s devices into the file, beside devices still saved under
/// the same labels, and leaves every other part as it is.
pub fn save_ids(dir: &Path, audio: &AudioOutput) -> io::Result<()> {
    let bytes = match fs::read(dir.join(FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let Ok(serde_json::Value::Object(mut map)) = serde_json::from_slice(&bytes) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the settings file is not a JSON object",
        ));
    };
    let Some(output) = map
        .get_mut("audioOutput")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(());
    };
    let mut changed = put_id(output, &audio.device, &audio.device_id);
    if let Some(slots) = output
        .get_mut("ltcSlots")
        .and_then(serde_json::Value::as_array_mut)
    {
        for (saved, slot) in slots.iter_mut().zip(&audio.ltc_slots) {
            if let Some(saved) = saved.as_object_mut() {
                changed |= put_id(saved, &slot.device, &slot.device_id);
            }
        }
    }
    if changed {
        write_file(dir, serde_json::to_string_pretty(&map)?)?;
    }
    Ok(())
}

fn put_id(
    saved: &mut serde_json::Map<String, serde_json::Value>,
    device: &Option<String>,
    id: &Option<String>,
) -> bool {
    let (Some(device), Some(id)) = (device, id) else {
        return false;
    };
    let bare = saved.get("deviceId").is_none_or(serde_json::Value::is_null);
    let same = saved.get("device").and_then(serde_json::Value::as_str) == Some(device);
    if bare && same {
        saved.insert("deviceId".into(), id.clone().into());
    }
    bare && same
}

fn write_file(dir: &Path, mut text: String) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    text.push('\n');
    // Private, as before: it holds recent project paths and OSC hosts.
    cuebo_project::write_atomic(&dir.join(FILE), text.as_bytes(), false, false)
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

    // Files from before the TRIGGER, OSC and COMMAND columns come back with them added, off,
    // at the end; and without the osc and video sections.
    fn without_new_parts(settings: &mut serde_json::Value) {
        let layout = settings["layout"].as_object_mut().unwrap();
        assert_eq!(layout.remove("sideWidth"), Some(serde_json::json!(360)));
        let columns = settings["cues"]["columns"].as_array_mut().unwrap();
        for id in ["command", "osc", "trigger"] {
            assert_eq!(
                columns.pop(),
                Some(serde_json::json!({ "id": id, "shown": false }))
            );
        }
        assert!(settings.as_object_mut().unwrap().remove("osc").is_some());
        assert!(settings.as_object_mut().unwrap().remove("video").is_some());
        assert!(settings
            .as_object_mut()
            .unwrap()
            .remove("exchange")
            .is_some());
        if let Some(audio) = settings
            .get_mut("audioOutput")
            .and_then(|a| a.as_object_mut())
        {
            let off = serde_json::json!({
                "enabled": false, "device": null, "delayMs": 0, "music": false
            });
            assert_eq!(
                audio.remove("ltcSlots"),
                Some(serde_json::json!([off, off]))
            );
            assert_eq!(audio.remove("cacheCapGb"), Some(serde_json::json!(20.0)));
        }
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
    fn the_side_width_reads_back_only_inside_its_range() {
        let width = |layout: &str| {
            load_text(&format!(r#"{{ "layout": {layout} }}"#))
                .0
                .layout
                .side_width
        };
        assert_eq!(width(r#"{ "breakdown": true }"#), 360);
        assert_eq!(width(r#"{ "sideWidth": 200 }"#), 360);
        assert_eq!(width(r#"{ "sideWidth": 900 }"#), 360);
        assert_eq!(width(r#"{ "sideWidth": 500 }"#), 500);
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
    fn columns_always_hold_each_column_once() {
        let default = Cues::default().columns;
        for columns in [
            r#"[{ "id": "number", "shown": false }, { "id": "fade", "shown": true }]"#,
            r#"[{ "id": "fade", "shown": true }, { "id": "fade", "shown": true }, { "id": "note", "shown": true }]"#,
            r#"[{ "id": "number", "shown": true }, { "id": "fade", "shown": true },
                { "id": "note", "shown": true }, { "id": "trigger", "shown": true },
                { "id": "note", "shown": true }]"#,
        ] {
            let (settings, _dir) =
                load_text(&format!(r#"{{ "cues": {{ "columns": {columns} }} }}"#));
            assert_eq!(settings.cues.columns, default);
        }
        let (settings, _dir) = load_text(
            r#"{ "cues": { "columns": [{ "id": "note", "shown": false }, { "id": "trigger", "shown": true },
                                        { "id": "number", "shown": true }, { "id": "fade", "shown": true }] } }"#,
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
                (CueColumn::Trigger, true),
                (CueColumn::Number, true),
                (CueColumn::Fade, true),
                (CueColumn::Osc, false),
                (CueColumn::Command, false)
            ]
        );
    }

    #[test]
    fn an_unknown_column_id_is_dropped_and_the_others_keep_their_order() {
        let (settings, dir) = load_text(
            r#"{ "cues": { "countdown": false, "rowHeight": "large",
                           "columns": [{ "id": "note", "shown": false },
                                       { "id": "trigDelay", "shown": true },
                                       { "id": "number", "shown": true },
                                       { "id": "fade", "shown": false },
                                       { "id": "trigger", "shown": true }] } }"#,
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
                (CueColumn::Fade, false),
                (CueColumn::Trigger, true),
                (CueColumn::Osc, false),
                (CueColumn::Command, false)
            ]
        );
        // The rest of the section is kept too.
        assert!(!settings.cues.countdown);
        assert_eq!(settings.cues.row_height, RowHeight::Large);
        assert!(!dir.path().join("settings.bad.json").exists());
    }

    #[test]
    fn unknown_ids_beside_the_three_old_columns_still_gain_trigger() {
        let (settings, _dir) = load_text(
            r#"{ "cues": { "columns": [{ "id": "fade", "shown": true }, { "id": "later", "shown": true },
                                        { "id": "note", "shown": false }, { "id": "number", "shown": true }] } }"#,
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
                (CueColumn::Fade, true),
                (CueColumn::Note, false),
                (CueColumn::Number, true),
                (CueColumn::Trigger, false),
                (CueColumn::Osc, false),
                (CueColumn::Command, false)
            ]
        );
    }

    #[test]
    fn only_unknown_ids_or_a_repeated_column_go_back_to_the_default_columns() {
        for columns in [
            r#"[{ "id": "x", "shown": true }, { "id": "trigDelay", "shown": false }]"#,
            // A column listed twice is the rule the list already had: the whole list is reset.
            r#"[{ "id": "number", "shown": true }, { "id": "x", "shown": true },
                { "id": "number", "shown": false }, { "id": "fade", "shown": true },
                { "id": "note", "shown": true }]"#,
        ] {
            let (settings, _dir) = load_text(&format!(
                r#"{{ "cues": {{ "countdown": false, "columns": {columns} }} }}"#
            ));
            assert_eq!(settings.cues.columns, Cues::default().columns);
            assert!(!settings.cues.countdown);
        }
    }

    #[test]
    fn plan5_settings_gain_a_hidden_trigger_column() {
        let (settings, dir) = load_text(&fixture("settings-plan5.json"));
        let order: Vec<_> = settings
            .cues
            .columns
            .iter()
            .map(|c| (c.id, c.shown))
            .collect();
        // The three old columns keep their order and state; the new one is last and off.
        assert_eq!(
            order,
            [
                (CueColumn::Note, false),
                (CueColumn::Number, true),
                (CueColumn::Fade, true),
                (CueColumn::Trigger, false),
                (CueColumn::Osc, false),
                (CueColumn::Command, false)
            ]
        );
        assert_eq!(
            settings.cues.column_widths,
            BTreeMap::from([("time".to_string(), 96.0)])
        );
        assert!(!dir.path().join("settings.bad.json").exists());
    }

    #[test]
    fn trig_delay_is_a_valid_width_key() {
        let (settings, _dir) = load_text(
            r#"{ "cues": { "columnWidths": { "trigger": 80, "trigDelay": 70, "trigdelay": 70 } } }"#,
        );
        assert_eq!(
            settings.cues.column_widths,
            BTreeMap::from([
                ("trigDelay".to_string(), 70.0),
                ("trigger".to_string(), 80.0)
            ])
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
    fn a_settings_file_that_cannot_be_read_is_an_error_not_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be cannot be read as one on any system.
        fs::create_dir(dir.path().join("settings.json")).unwrap();
        assert!(read(dir.path()).is_err());
        assert_eq!(
            read(&dir.path().join("not-made-yet")).unwrap(),
            Settings::default()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_settings_file_is_private_to_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mode = || fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        save(dir.path(), &Settings::default()).unwrap();
        assert_eq!(mode(), 0o600);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        save(dir.path(), &Settings::default()).unwrap();
        assert_eq!(mode(), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn a_settings_file_that_cannot_be_read_is_not_written_over() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        fs::write(&file, r#"{"language":"vi"}"#).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads it anyway: nothing to check then.
        let readable = fs::read(&file).is_ok();
        let saved = save(dir.path(), &Settings::default());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        if readable {
            return;
        }
        assert_eq!(saved.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"language":"vi"}"#);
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
    fn the_video_window_place_is_saved_alone() {
        let dir = tempfile::tempdir().unwrap();
        let place = VideoWindow {
            monitor: Some("DP-2".into()),
            x: Some(1920),
            y: Some(0),
            ..VideoWindow::default()
        };
        // No file yet: the defaults, with the place.
        save_video_window(dir.path(), &place).unwrap();
        assert_eq!(load(dir.path()).video.window, place);

        // Every other part stays as written, even one this version cannot read.
        let file = dir.path().join(FILE);
        fs::write(
            &file,
            r#"{ "language": "vi", "timecode": "broken", "fromLater": [1],
                 "video": { "notesOverlay": { "enabled": true }, "window": 3 } }"#,
        )
        .unwrap();
        save_video_window(dir.path(), &place).unwrap();
        let raw: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(raw["language"], "vi");
        assert_eq!(raw["timecode"], "broken");
        assert_eq!(raw["fromLater"], serde_json::json!([1]));
        assert_eq!(
            raw["video"]["notesOverlay"],
            serde_json::json!({ "enabled": true })
        );
        assert_eq!(load(dir.path()).video.window, place);

        // A file that is not settings is left alone.
        for text in ["{ not json", "[1, 2]"] {
            fs::write(&file, text).unwrap();
            assert!(save_video_window(dir.path(), &place).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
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
    fn a_plan4_file_keeps_its_values_and_gains_the_new_sections() {
        let text = fixture("settings-plan4.json");
        let (settings, dir) = load_text(&text);
        assert_eq!(settings.language, Some(Language::Vi));
        assert_eq!(settings.recent_projects.len(), 2);
        assert_eq!(settings.cues.row_height, RowHeight::Large);
        assert_eq!(settings.backup.keep, 7);
        assert_eq!(settings.audio_output, AudioOutput::default());
        assert_eq!(settings.timecode, TimecodeSettings::default());
        // Everything the file held comes back as it was.
        let mut written = serde_json::to_value(&settings).unwrap();
        let object = written.as_object_mut().unwrap();
        assert!(object.remove("audioOutput").is_some());
        assert!(object.remove("timecode").is_some());
        assert!(object.remove("timecodeIn").is_some());
        let tracks = object["tracks"].as_object_mut().unwrap();
        assert_eq!(tracks.remove("endOfTrack"), Some(serde_json::json!("stop")));
        without_new_parts(&mut written);
        let original: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written, original);
        assert!(!dir.path().join("settings.bad.json").exists());
    }

    #[test]
    fn plan_5_settings_read_with_stop() {
        let text = fixture("settings-plan5.json");
        let (settings, dir) = load_text(&text);
        assert_eq!(settings.tracks.end_of_track, EndOfTrack::Stop);
        assert_eq!(settings.tracks.numbering, TrackNumbering::NumberOnly);
        assert!(!settings.tracks.skip_to_start_on_change);
        // Everything else the file held comes back as it was.
        let mut written = serde_json::to_value(&settings).unwrap();
        let input = written.as_object_mut().unwrap().remove("timecodeIn");
        assert_eq!(
            input,
            Some(serde_json::to_value(TimecodeIn::default()).unwrap())
        );
        let tracks = written["tracks"].as_object_mut().unwrap();
        assert_eq!(tracks.remove("endOfTrack"), Some(serde_json::json!("stop")));
        without_new_parts(&mut written);
        let original: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written, original);
        assert!(!dir.path().join("settings.bad.json").exists());
    }

    #[test]
    fn an_unknown_end_of_track_falls_back_to_stop() {
        for value in [r#""loop""#, "3", "null"] {
            let (settings, _dir) = load_text(&format!(
                r#"{{ "language": "vi", "tracks": {{ "endOfTrack": {value}, "numbering": "nameOnly" }},
                     "layout": {{ "breakdown": true }} }}"#
            ));
            // Like any value the section cannot take: the section goes back to its defaults alone.
            assert_eq!(settings.tracks, Tracks::default(), "{value}");
            assert_eq!(settings.tracks.end_of_track, EndOfTrack::Stop);
            assert_eq!(settings.language, Some(Language::Vi));
            assert!(settings.layout.breakdown);
        }
        for (text, expected) in [
            ("stop", EndOfTrack::Stop),
            ("playNext", EndOfTrack::PlayNext),
            ("advance", EndOfTrack::Advance),
        ] {
            let (settings, _dir) =
                load_text(&format!(r#"{{ "tracks": {{ "endOfTrack": "{text}" }} }}"#));
            assert_eq!(settings.tracks.end_of_track, expected);
            assert_eq!(
                serde_json::to_value(&settings).unwrap()["tracks"]["endOfTrack"],
                serde_json::json!(text)
            );
        }
    }

    fn audio_custom() -> Settings {
        Settings {
            audio_output: AudioOutput {
                device: Some("Scarlett 4i4".into()),
                device_id: None,
                routes: BTreeMap::from([(
                    "Scarlett 4i4".to_string(),
                    vec![
                        ChannelSource::Left,
                        ChannelSource::Right,
                        ChannelSource::Mute,
                        ChannelSource::Ltc,
                    ],
                )]),
                volume_db: -6.5,
                ..AudioOutput::default()
            },
            timecode: TimecodeSettings {
                ltc: Ltc {
                    level_db: -12.0,
                    muted: true,
                },
                mtc: Mtc {
                    enabled: true,
                    port: Some("IAC Bus 1".into()),
                    offset_frames: -2,
                },
                artnet: Artnet {
                    enabled: true,
                    interface: Some("eth0".into()),
                    mode: ArtnetMode::Unicast,
                    address: "10.0.0.20".into(),
                    offset_frames: 3,
                },
            },
            ..custom()
        }
    }

    #[test]
    fn new_sections_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &audio_custom()).unwrap();
        assert_eq!(load(dir.path()), audio_custom());
        let json = serde_json::to_value(audio_custom()).unwrap();
        assert_eq!(
            json["audioOutput"],
            serde_json::json!({
                "device": "Scarlett 4i4",
                "routes": { "Scarlett 4i4": ["left", "right", "mute", "ltc"] },
                "volumeDb": -6.5,
                "ltcSlots": [
                    { "enabled": false, "device": null, "delayMs": 0, "music": false },
                    { "enabled": false, "device": null, "delayMs": 0, "music": false }
                ],
                "cacheCapGb": 20.0
            })
        );
        assert_eq!(
            json["timecode"],
            serde_json::json!({
                "ltc": { "levelDb": -12.0, "muted": true },
                "mtc": { "enabled": true, "port": "IAC Bus 1", "offsetFrames": -2 },
                "artnet": { "enabled": true, "interface": "eth0", "mode": "unicast",
                            "address": "10.0.0.20", "offsetFrames": 3 }
            })
        );
        let mono = serde_json::to_value(ChannelSource::Mono).unwrap();
        assert_eq!(mono, "mono");
        assert_eq!(
            serde_json::to_value(ArtnetMode::Broadcast).unwrap(),
            "broadcast"
        );
    }

    #[test]
    fn out_of_range_audio_values_fall_back() {
        let long = "x".repeat(257);
        let (settings, _dir) = load_text(&format!(
            r#"{{ "audioOutput": {{ "volumeDb": 6, "device": "", "routes": {{}} }},
                 "timecode": {{ "ltc": {{ "levelDb": -90, "muted": true }},
                                "mtc": {{ "enabled": true, "offsetFrames": 100, "port": "{long}" }},
                                "artnet": {{ "offsetFrames": -31, "interface": "  ",
                                             "address": "{address}" }} }} }}"#,
            address = "1".repeat(65)
        ));
        assert_eq!(settings.audio_output.volume_db, 0.0);
        assert_eq!(settings.audio_output.device, None);
        assert_eq!(settings.timecode.ltc.level_db, -18.0);
        assert!(settings.timecode.ltc.muted);
        assert!(settings.timecode.mtc.enabled);
        assert_eq!(settings.timecode.mtc.offset_frames, 0);
        assert_eq!(settings.timecode.mtc.port, None);
        assert_eq!(settings.timecode.artnet.offset_frames, 0);
        assert_eq!(settings.timecode.artnet.interface, None);
        assert_eq!(settings.timecode.artnet.address, "");
        // The ends of each range are kept.
        let (edges, _dir) = load_text(
            r#"{ "audioOutput": { "volumeDb": -60 },
                 "timecode": { "ltc": { "levelDb": -40 }, "mtc": { "offsetFrames": -30 },
                               "artnet": { "offsetFrames": 30 } } }"#,
        );
        assert_eq!(edges.audio_output.volume_db, -60.0);
        assert_eq!(edges.timecode.ltc.level_db, -40.0);
        assert_eq!(edges.timecode.mtc.offset_frames, -30);
        assert_eq!(edges.timecode.artnet.offset_frames, 30);
    }

    #[test]
    fn a_cache_cap_out_of_range_is_20_gb() {
        for (cap, read) in [
            ("1", 1.0),
            ("1024", 1024.0),
            ("2.5", 2.5),
            ("64", 64.0),
            ("0", 20.0),
            ("0.5", 20.0),
            ("1025", 20.0),
            ("-3", 20.0),
        ] {
            let (settings, _dir) = load_text(&format!(
                r#"{{ "audioOutput": {{ "volumeDb": -3, "cacheCapGb": {cap} }} }}"#
            ));
            assert_eq!(settings.audio_output.cache_cap_gb, read, "{cap}");
            assert_eq!(settings.audio_output.volume_db, -3.0, "{cap}");
        }
        let (old, _dir) = load_text(r#"{ "audioOutput": { "volumeDb": -3 } }"#);
        assert_eq!(old.audio_output.cache_cap_gb, 20.0);
    }

    #[test]
    fn a_broken_timecode_section_leaves_audio_output_alone() {
        let (settings, dir) = load_text(
            r#"{ "language": "vi", "audioOutput": { "device": "Speakers", "volumeDb": -3 },
                 "timecode": 5 }"#,
        );
        assert_eq!(settings.timecode, TimecodeSettings::default());
        assert_eq!(settings.audio_output.device.as_deref(), Some("Speakers"));
        assert_eq!(settings.audio_output.volume_db, -3.0);
        assert_eq!(settings.language, Some(Language::Vi));
        assert!(!dir.path().join("settings.bad.json").exists());
        // And the other way round.
        let (settings, _dir) = load_text(
            r#"{ "audioOutput": { "routes": { "A": [5] } },
                 "timecode": { "ltc": { "muted": true } } }"#,
        );
        assert_eq!(settings.audio_output, AudioOutput::default());
        assert!(settings.timecode.ltc.muted);
    }

    #[test]
    fn too_many_routes_are_dropped_and_long_ones_cut() {
        let many: serde_json::Map<String, serde_json::Value> = (0..33)
            .map(|i| (format!("Device {i}"), serde_json::json!(["left"])))
            .collect();
        let text = serde_json::json!({ "audioOutput": { "routes": many } }).to_string();
        let (settings, _dir) = load_text(&text);
        assert!(settings.audio_output.routes.is_empty());

        // 32 devices is still allowed; a list longer than 64 channels is cut.
        let mut fine: serde_json::Map<String, serde_json::Value> = (1..32)
            .map(|i| (format!("Device {i}"), serde_json::json!(["mono"])))
            .collect();
        fine.insert("Wide".into(), serde_json::json!(vec!["ltc"; 70]));
        let text = serde_json::json!({ "audioOutput": { "routes": fine } }).to_string();
        let (settings, _dir) = load_text(&text);
        let routes = &settings.audio_output.routes;
        assert_eq!(routes.len(), 32);
        assert_eq!(routes["Wide"], vec![ChannelSource::Ltc; 64]);
        assert_eq!(routes["Device 1"], vec![ChannelSource::Mono]);
    }

    fn slot(enabled: bool, device: Option<&str>, delay_ms: i32) -> LtcSlotSetting {
        LtcSlotSetting {
            enabled,
            device: device.map(str::to_string),
            device_id: None,
            delay_ms,
            music: false,
        }
    }

    fn slots_of(slots: serde_json::Value) -> Vec<LtcSlotSetting> {
        let text = serde_json::json!({ "audioOutput": { "volumeDb": -3, "ltcSlots": slots } });
        let (settings, _dir) = load_text(&text.to_string());
        assert_eq!(settings.audio_output.volume_db, -3.0, "{slots}");
        settings.audio_output.ltc_slots
    }

    #[test]
    fn ltc_slots_round_trip_under_the_interface_names() {
        let mut settings = audio_custom();
        settings.audio_output.ltc_slots = vec![
            LtcSlotSetting {
                music: true,
                ..slot(true, Some("Focusrite 2i2"), -12)
            },
            slot(false, None, 0),
        ];
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()), settings);
        assert_eq!(
            serde_json::to_value(&settings).unwrap()["audioOutput"]["ltcSlots"],
            serde_json::json!([
                { "enabled": true, "device": "Focusrite 2i2", "delayMs": -12, "music": true },
                { "enabled": false, "device": null, "delayMs": 0, "music": false }
            ])
        );
    }

    #[test]
    fn a_slot_saved_before_music_does_not_play_music() {
        let slots = slots_of(serde_json::json!([
            { "enabled": true, "device": "Desk", "delayMs": 4 },
            { "enabled": true, "device": "Spare", "delayMs": 0, "music": "yes" }
        ]));
        assert_eq!(
            slots,
            vec![slot(true, Some("Desk"), 4), slot(true, Some("Spare"), 0)]
        );
        let played =
            slots_of(serde_json::json!([{ "enabled": true, "device": "Desk", "music": true }]));
        assert!(played[0].music);
    }

    #[test]
    fn a_file_from_before_the_slots_gets_two_that_are_off() {
        let (settings, _dir) = load_text(r#"{ "audioOutput": { "device": "Speakers" } }"#);
        assert_eq!(settings.audio_output.device.as_deref(), Some("Speakers"));
        assert_eq!(
            settings.audio_output.ltc_slots,
            vec![LtcSlotSetting::default(); 2]
        );
    }

    #[test]
    fn a_kind_from_a_newer_cuebo_costs_only_itself() {
        let (settings, _dir) = load_text(
            r#"{ "audioOutput": { "device": "Speakers", "volumeDb": -6,
                   "routes": { "A": ["left", "surround"], "B": ["right"] } },
                 "shortcuts": { "nudge": { "small": { "amount": 2, "unit": "beats" } },
                   "bindings": { "play": "Space" } },
                 "timecode": { "ltc": { "levelDb": -12 }, "artnet": { "enabled": true, "mode": "multicast" } } }"#,
        );
        let audio = &settings.audio_output;
        assert_eq!(audio.device.as_deref(), Some("Speakers"));
        assert_eq!(audio.volume_db, -6.0);
        assert_eq!(
            audio.routes["A"],
            [ChannelSource::Left, ChannelSource::Mute]
        );
        assert_eq!(audio.routes["B"], [ChannelSource::Right]);
        assert_eq!(settings.shortcuts.nudge.small.amount, 2);
        assert_eq!(settings.shortcuts.nudge.small.unit, NudgeUnit::Frames);
        assert_eq!(
            settings.shortcuts.bindings["play"].as_deref(),
            Some("Space")
        );
        assert_eq!(settings.timecode.ltc.level_db, -12.0);
    }

    #[test]
    fn an_art_net_mode_from_a_newer_cuebo_turns_art_net_off() {
        let (settings, dir) = load_text(
            r#"{ "timecode": { "ltc": { "levelDb": -12 },
                 "artnet": { "enabled": true, "interface": "eth0", "mode": "multicast",
                             "address": "10.0.0.20", "offsetFrames": 3 } } }"#,
        );
        let kept = Artnet {
            enabled: false,
            interface: Some("eth0".into()),
            mode: ArtnetMode::Broadcast,
            address: "10.0.0.20".into(),
            offset_frames: 3,
        };
        assert_eq!(settings.timecode.artnet, kept);
        assert_eq!(settings.timecode.ltc.level_db, -12.0);
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()).timecode.artnet, kept);

        let (older, _dir) = load_text(r#"{ "timecode": { "artnet": { "enabled": true } } }"#);
        assert!(older.timecode.artnet.enabled);
        assert_eq!(older.timecode.artnet.mode, ArtnetMode::Broadcast);
    }

    #[test]
    fn a_bad_slot_field_costs_only_that_field_of_that_slot() {
        let other = serde_json::json!({ "enabled": true, "device": "B", "delayMs": -3 });
        let kept = slot(true, Some("B"), -3);
        for (field, value, expected) in [
            (
                "enabled",
                serde_json::json!("yes"),
                slot(false, Some("A"), 5),
            ),
            ("enabled", serde_json::json!(1), slot(false, Some("A"), 5)),
            ("device", serde_json::json!(7), slot(true, None, 5)),
            ("device", serde_json::json!("  "), slot(true, None, 5)),
            ("device", serde_json::json!(null), slot(true, None, 5)),
            (
                "device",
                serde_json::json!("x".repeat(257)),
                slot(true, None, 5),
            ),
            ("delayMs", serde_json::json!(300), slot(true, Some("A"), 0)),
            ("delayMs", serde_json::json!(-251), slot(true, Some("A"), 0)),
            ("delayMs", serde_json::json!(1.5), slot(true, Some("A"), 0)),
            ("delayMs", serde_json::json!("5"), slot(true, Some("A"), 0)),
            (
                "delayMs",
                serde_json::json!(250),
                slot(true, Some("A"), 250),
            ),
            (
                "delayMs",
                serde_json::json!(-250),
                slot(true, Some("A"), -250),
            ),
        ] {
            let mut bad = serde_json::json!({ "enabled": true, "device": "A", "delayMs": 5 });
            bad[field] = value.clone();
            assert_eq!(
                slots_of(serde_json::json!([bad, other])),
                vec![expected, kept.clone()],
                "{field}: {value}"
            );
        }
    }

    #[test]
    fn there_are_always_two_slots() {
        let first = serde_json::json!({ "enabled": true, "device": "A", "delayMs": 5 });
        let off = LtcSlotSetting::default();
        let a = slot(true, Some("A"), 5);
        assert_eq!(
            slots_of(serde_json::json!([first])),
            vec![a.clone(), off.clone()]
        );
        // Two slots on one device: the later is off (two_slots_on_one_device_turn_the_later_one_off).
        assert_eq!(
            slots_of(serde_json::json!([first, first, { "enabled": true, "device": "C" }])),
            vec![a.clone(), slot(false, Some("A"), 5)]
        );
        assert_eq!(
            slots_of(serde_json::json!([5, first])),
            vec![off.clone(), a]
        );
        assert_eq!(
            slots_of(serde_json::json!("slots")),
            vec![off.clone(), off.clone()]
        );
        assert_eq!(slots_of(serde_json::json!(null)), vec![off.clone(), off]);
    }

    #[test]
    fn two_slots_on_one_device_turn_the_later_one_off() {
        let a = serde_json::json!({ "enabled": true, "device": "A", "delayMs": 5 });
        let a_late = serde_json::json!({ "enabled": true, "device": "A", "delayMs": -7 });
        // The later slot is off; its device and delay are kept for when the other moves.
        assert_eq!(
            slots_of(serde_json::json!([a, a_late])),
            vec![slot(true, Some("A"), 5), slot(false, Some("A"), -7)]
        );
        // Only two slots that are both on clash.
        let a_off = serde_json::json!({ "enabled": false, "device": "A", "delayMs": 5 });
        assert_eq!(
            slots_of(serde_json::json!([a_off, a_late])),
            vec![slot(false, Some("A"), 5), slot(true, Some("A"), -7)]
        );
        let b = serde_json::json!({ "enabled": true, "device": "B", "delayMs": 0 });
        assert_eq!(
            slots_of(serde_json::json!([a, b])),
            vec![slot(true, Some("A"), 5), slot(true, Some("B"), 0)]
        );
        // The same holds when the settings come from the window.
        let mut settings = Settings::default();
        settings.audio_output.ltc_slots = vec![slot(true, Some("A"), 5), slot(true, Some("A"), 9)];
        assert_eq!(
            settings.repaired().audio_output.ltc_slots,
            vec![slot(true, Some("A"), 5), slot(false, Some("A"), 9)]
        );
    }

    fn with_id(slot: LtcSlotSetting, id: &str) -> LtcSlotSetting {
        LtcSlotSetting {
            device_id: Some(id.into()),
            ..slot
        }
    }

    #[test]
    fn a_device_id_is_read_with_its_host_and_dropped_otherwise() {
        let id = "alsa:hw:CARD=USB,DEV=0";
        let read = |device_id: serde_json::Value| {
            let text = serde_json::json!({ "audioOutput": {
                "device": "USB",
                "deviceId": device_id,
                "ltcSlots": [{ "enabled": true, "device": "Desk", "deviceId": device_id }],
            } });
            let (settings, _dir) = load_text(&text.to_string());
            let audio = settings.audio_output;
            (audio.device_id, audio.ltc_slots[0].device_id.clone())
        };
        assert_eq!(
            read(serde_json::json!(id)),
            (Some(id.into()), Some(id.into()))
        );
        let long = format!("wasapi:{}", "x".repeat(MAX_NAME_CHARS));
        for bad in [
            serde_json::json!(null),
            serde_json::json!(""),
            serde_json::json!(" "),
            serde_json::json!(5),
            serde_json::json!("id1"),
            serde_json::json!("alsa:hw:0,0"),
            serde_json::json!("alsa:hw:CARD=1,DEV=0"),
            serde_json::json!(long),
        ] {
            assert_eq!(read(bad.clone()), (None, None), "{bad}");
        }
        let (old, _dir) = load_text(r#"{ "audioOutput": { "device": "USB" } }"#);
        assert_eq!(old.audio_output.device_id, None);
    }

    #[test]
    fn a_device_id_without_its_device_is_dropped() {
        let mut settings = Settings::default();
        settings.audio_output.device_id = Some("fake:id1".into());
        settings.audio_output.ltc_slots[0] = with_id(slot(true, None, 0), "fake:id1");
        let audio = settings.repaired().audio_output;
        assert_eq!(audio.device_id, None);
        assert_eq!(audio.ltc_slots[0].device_id, None);
    }

    #[test]
    fn two_slots_clash_by_id_when_both_have_one() {
        let mut settings = Settings::default();
        settings.audio_output.ltc_slots = vec![
            with_id(slot(true, Some("USB (id1)"), 0), "fake:id1"),
            with_id(slot(true, Some("USB"), 0), "fake:id1"),
        ];
        assert!(
            !settings.clone().repaired().audio_output.ltc_slots[1].enabled,
            "one device under two labels"
        );
        settings.audio_output.ltc_slots = vec![
            with_id(slot(true, Some("USB"), 0), "fake:id1"),
            with_id(slot(true, Some("USB"), 0), "fake:id2"),
        ];
        assert!(
            settings.clone().repaired().audio_output.ltc_slots[1].enabled,
            "twins saved under one label"
        );
        settings.audio_output.ltc_slots = vec![
            with_id(slot(true, Some("USB"), 0), "fake:id1"),
            slot(true, Some("USB"), 0),
        ];
        assert!(
            !settings.repaired().audio_output.ltc_slots[1].enabled,
            "by label when one has no id"
        );
    }

    #[test]
    fn learnt_ids_go_into_the_file_as_it_is_now() {
        let dir = tempfile::tempdir().unwrap();
        let file = serde_json::json!({
            "language": "vi",
            "audioOutput": {
                "device": "USB (id1)",
                "volumeDb": -6,
                "ltcSlots": [
                    { "enabled": true, "device": "Desk (id2)" },
                    { "enabled": true, "device": "Moved since" },
                ],
            },
        });
        fs::write(dir.path().join(FILE), file.to_string()).unwrap();
        let mut learnt = AudioOutput {
            device: Some("USB (id1)".into()),
            device_id: Some("fake:id1".into()),
            ..AudioOutput::default()
        };
        learnt.ltc_slots = vec![
            with_id(slot(true, Some("Desk (id2)"), 0), "fake:id2"),
            with_id(slot(true, Some("Spare (id3)"), 0), "fake:id3"),
        ];
        save_ids(dir.path(), &learnt).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        let mut expected = file.clone();
        expected["audioOutput"]["deviceId"] = "fake:id1".into();
        expected["audioOutput"]["ltcSlots"][0]["deviceId"] = "fake:id2".into();
        assert_eq!(saved, expected);
    }

    #[test]
    fn learnt_ids_leave_a_file_that_is_not_settings_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), "[1]").unwrap();
        let learnt = AudioOutput {
            device: Some("USB (id1)".into()),
            device_id: Some("fake:id1".into()),
            ..AudioOutput::default()
        };
        assert!(save_ids(dir.path(), &learnt).is_err());
        assert_eq!(fs::read_to_string(dir.path().join(FILE)).unwrap(), "[1]");
    }

    #[test]
    fn defaults_are_the_documented_ones() {
        let audio = AudioOutput::default();
        assert_eq!(audio.device, None);
        assert!(audio.routes.is_empty());
        assert_eq!(audio.volume_db, 0.0);
        let timecode = TimecodeSettings::default();
        assert_eq!(timecode.ltc.level_db, -18.0);
        assert!(!timecode.ltc.muted);
        assert!(!timecode.mtc.enabled);
        assert_eq!(timecode.mtc.port, None);
        assert_eq!(timecode.mtc.offset_frames, 0);
        assert!(!timecode.artnet.enabled);
        assert_eq!(timecode.artnet.interface, None);
        assert_eq!(timecode.artnet.mode, ArtnetMode::Broadcast);
        assert_eq!(timecode.artnet.address, "");
        assert_eq!(timecode.artnet.offset_frames, 0);
        let settings = Settings::default();
        assert_eq!(settings.audio_output, audio);
        assert_eq!(settings.timecode, timecode);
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

    fn destination(name: &str, host: &str, port: u16) -> OscDestination {
        OscDestination {
            name: name.into(),
            host: host.into(),
            port,
            interface: None,
            offset_ms: 0,
        }
    }

    fn no_interfaces(_: &str) -> Option<Ipv4Addr> {
        None
    }

    #[test]
    fn the_osc_section_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let osc = Osc {
            send: true,
            muted: true,
            send_state: true,
            destinations: vec![
                destination("QLab", "192.168.1.20", 53000),
                OscDestination {
                    interface: Some("en0".into()),
                    offset_ms: -40,
                    ..destination("Companion", "192.168.1.30", 12321)
                },
            ],
            listen: OscListen {
                enabled: true,
                interface: Some("en0".into()),
                port: 9100,
                allowed: vec!["192.168.1.30".into()],
            },
        };
        let settings = Settings {
            osc,
            ..Settings::default()
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()), settings);
        let json = serde_json::to_value(&settings.osc).unwrap();
        assert_eq!(json["destinations"][1]["offsetMs"], -40);
        assert_eq!(json["listen"]["port"], 9100);
        assert_eq!(json["sendState"], true);
    }

    #[test]
    fn a_file_without_the_osc_section_gets_the_defaults() {
        let (settings, _dir) = load_text(r#"{ "language": "vi" }"#);
        assert_eq!(settings.osc, Osc::default());
        assert!(!settings.osc.send);
        assert!(!settings.osc.send_state);
        assert_eq!(settings.osc.listen.port, 8000);
    }

    #[test]
    fn the_eos_address_round_trips_and_an_old_file_gets_port_3037() {
        let (settings, _dir) = load_text(r#"{ "language": "vi" }"#);
        assert_eq!(settings.exchange.eos.host, "");
        assert_eq!(settings.exchange.eos.port, 3037);
        let (settings, _dir) = load_text(r#"{ "exchange": { "eos": { "host": 7, "port": 0 } } }"#);
        assert_eq!(settings.exchange, Exchange::default());
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        settings.exchange.eos = EosTarget {
            host: "10.101.100.101".into(),
            port: 3032,
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()), settings);
    }

    #[test]
    fn one_bad_osc_value_loses_only_itself() {
        let (settings, _dir) = load_text(
            r#"{ "osc": { "send": true, "muted": "yes",
                          "destinations": [{ "name": "QLab", "host": "10.0.0.2", "port": 53000 }],
                          "listen": { "enabled": true, "interface": 7, "port": 99999,
                                      "allowed": ["10.0.0.9", "not an address"] } } }"#,
        );
        assert!(settings.osc.send);
        assert!(!settings.osc.muted);
        assert_eq!(
            settings.osc.destinations,
            vec![destination("QLab", "10.0.0.2", 53000)]
        );
        assert!(settings.osc.listen.enabled);
        assert_eq!(settings.osc.listen.interface, None);
        assert_eq!(settings.osc.listen.port, 8000);
        assert_eq!(
            settings.osc.listen.allowed,
            vec!["10.0.0.9".to_string(), "not an address".to_string()]
        );
    }

    #[test]
    fn a_long_list_of_allowed_senders_keeps_the_readable_ones() {
        let mut list = vec!["\"nobody\""; MAX_OSC_ALLOWED];
        list.push("\"10.0.0.9\"");
        let (settings, _dir) = load_text(&format!(
            r#"{{ "osc": {{ "listen": {{ "allowed": [{}] }} }} }}"#,
            list.join(",")
        ));
        let allowed = settings.osc.listen.allowed;
        assert_eq!(allowed.len(), MAX_OSC_ALLOWED);
        assert!(allowed.contains(&"10.0.0.9".to_string()));
    }

    #[test]
    fn allowed_senders_none_of_which_can_be_read_are_kept() {
        let (settings, _dir) = load_text(
            r#"{ "osc": { "listen": { "enabled": true, "allowed": ["console.local", "10.0.0"] } } }"#,
        );
        assert_eq!(
            settings.osc.listen.allowed,
            vec!["console.local".to_string(), "10.0.0".to_string()]
        );
    }

    #[test]
    fn allowed_senders_that_are_not_a_list_of_texts_are_not_an_empty_list() {
        let allowed = |value: &str| {
            let (settings, _dir) = load_text(&format!(
                r#"{{ "osc": {{ "listen": {{ "allowed": {value} }} }} }}"#
            ));
            settings.osc.listen.allowed
        };
        assert_eq!(allowed(r#""console.local""#), ["console.local"]);
        assert_eq!(allowed("5"), ["5"]);
        assert_eq!(allowed(r#"["10.0.0.7", 5]"#), ["10.0.0.7", "5"]);
        assert_eq!(allowed(r#"[5, true]"#), ["5", "true"]);
        assert!(allowed("null").is_empty());
        assert_eq!(allowed(r#"["", " "]"#), ["", " "]);
    }

    #[test]
    fn a_bad_osc_section_keeps_the_other_sections() {
        let (settings, _dir) = load_text(r#"{ "osc": 5, "language": "vi" }"#);
        assert_eq!(settings.osc, Osc::default());
        assert_eq!(settings.language, Some(Language::Vi));
    }

    #[test]
    fn six_destinations_are_cut_to_five() {
        let mut settings = Settings::default();
        settings.osc.destinations = (0..6)
            .map(|n| destination(&format!("d{n}"), "10.0.0.2", 9000 + n))
            .collect();
        let (loaded, _dir) = load_text(&serde_json::to_string(&settings).unwrap());
        let names: Vec<_> = loaded.osc.destinations.iter().map(|d| &d.name).collect();
        assert_eq!(names, ["d0", "d1", "d2", "d3", "d4"]);
    }

    #[test]
    fn a_destination_host_is_an_ipv4_address_or_localhost() {
        let (settings, _dir) = load_text(
            r#"{ "osc": { "destinations": [
                { "name": "Here", "host": " localhost ", "port": 9000 },
                { "name": "Name", "host": "qlab.local", "port": 9000 },
                { "name": "Six", "host": "::1", "port": 9000 },
                { "name": "Lan", "host": "192.168.1.20", "port": 9000 }] } }"#,
        );
        let names: Vec<_> = settings.osc.destinations.iter().map(|d| &d.name).collect();
        assert_eq!(names, ["Here", "Lan"]);
        assert_eq!(destination_address("LocalHost"), Some(Ipv4Addr::LOCALHOST));
        assert_eq!(destination_address("300.1.1.1"), None);
    }

    #[test]
    fn destination_names_are_distinct_without_case_and_ports_are_in_range() {
        let (settings, _dir) = load_text(
            r#"{ "osc": { "destinations": [
                { "name": "QLab", "host": "10.0.0.2", "port": 53000 },
                { "name": "qlab", "host": "10.0.0.3", "port": 53000 },
                { "name": "Zero", "host": "10.0.0.4", "port": 0 },
                { "name": "Big", "host": "10.0.0.5", "port": 70000 },
                { "name": "", "host": "10.0.0.6", "port": 9000 },
                { "name": "Far", "host": "10.0.0.7", "port": 9000, "offsetMs": 5000 }] } }"#,
        );
        let names: Vec<_> = settings.osc.destinations.iter().map(|d| &d.name).collect();
        assert_eq!(names, ["QLab", "Far"]);
        // An offset out of range goes back to 0 and the destination stays.
        assert_eq!(settings.osc.destinations[1].offset_ms, 0);
    }

    #[test]
    fn osc_and_command_widths_are_kept() {
        let (settings, _dir) = load_text(
            r#"{ "cues": { "columnWidths": { "osc": 120, "command": 90, "other": 90 } } }"#,
        );
        assert_eq!(
            settings.cues.column_widths,
            BTreeMap::from([("osc".to_string(), 120.0), ("command".to_string(), 90.0)])
        );
    }

    #[test]
    fn a_four_column_file_gains_hidden_osc_and_command_columns() {
        let (settings, _dir) = load_text(
            r#"{ "cues": { "columns": [{ "id": "trigger", "shown": true }, { "id": "number", "shown": false },
                                        { "id": "fade", "shown": true }, { "id": "note", "shown": true }] } }"#,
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
                (CueColumn::Trigger, true),
                (CueColumn::Number, false),
                (CueColumn::Fade, true),
                (CueColumn::Note, true),
                (CueColumn::Osc, false),
                (CueColumn::Command, false)
            ]
        );
    }

    #[test]
    fn the_new_columns_use_their_interface_names() {
        let json = serde_json::to_value(Cues::default()).unwrap();
        assert_eq!(
            json["columns"][4],
            serde_json::json!({ "id": "osc", "shown": false })
        );
        assert_eq!(
            json["columns"][5],
            serde_json::json!({ "id": "command", "shown": false })
        );
    }

    #[test]
    fn a_destination_equal_to_the_listener_is_refused() {
        let mut settings = Settings::default();
        settings.osc.listen.port = 8000;
        // This computer, whatever the interface.
        settings.osc.destinations = vec![destination("Self", "127.0.0.1", 8000)];
        assert!(check_osc(&settings, &no_interfaces).is_err());
        settings.osc.destinations = vec![destination("Other port", "127.0.0.1", 8001)];
        assert!(check_osc(&settings, &no_interfaces).is_ok());
        // The address of the listening interface.
        settings.osc.listen.interface = Some("en0".into());
        let en0 = |name: &str| (name == "en0").then(|| Ipv4Addr::new(192, 168, 1, 5));
        settings.osc.destinations = vec![destination("Self", "192.168.1.5", 8000)];
        assert!(check_osc(&settings, &en0).is_err());
        settings.osc.destinations = vec![destination("Else", "192.168.1.6", 8000)];
        assert!(check_osc(&settings, &en0).is_ok());
        settings.osc.destinations = vec![destination("Loop", "localhost", 8000)];
        assert!(check_osc(&settings, &en0).is_err());
    }

    #[test]
    fn a_file_without_the_video_section_gets_the_defaults() {
        let (settings, _dir) = load_text(r#"{ "language": "vi" }"#);
        assert_eq!(settings.video, Video::default());
        let notes = &settings.video.notes_overlay;
        assert!(!notes.enabled);
        assert_eq!(notes.font_size, 48);
        assert!(notes.fit);
        assert_eq!(notes.align, OverlayAlign::Bottom);
        assert_eq!(notes.color, OverlayColor::CueType);
        assert!(notes.show_cue_id);
        assert_eq!(notes.background, "#000000B3");
        assert!(settings.video.window_overlay.timecode);
        assert!(settings.video.window_overlay.countdown);
        assert!(settings.video.window_overlay.logo);
        assert_eq!(settings.video.window, VideoWindow::default());
        assert_eq!(
            (settings.video.window.width, settings.video.window.height),
            (960, 540)
        );
    }

    #[test]
    fn the_video_section_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let video = Video {
            notes_overlay: NotesOverlay {
                enabled: true,
                font_size: 120,
                fit: false,
                align: OverlayAlign::Top,
                color: OverlayColor::White,
                show_cue_id: false,
                background: "#112233".into(),
            },
            window_overlay: WindowOverlay {
                timecode: false,
                countdown: true,
                logo: false,
            },
            window: VideoWindow {
                monitor: Some("DELL U2720Q".into()),
                x: Some(-1920),
                y: Some(0),
                width: 1920,
                height: 1080,
                fullscreen: true,
            },
        };
        let settings = Settings {
            video: video.clone(),
            ..Settings::default()
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()).video, video);
        let json = serde_json::to_value(&settings.video).unwrap();
        assert_eq!(json["notesOverlay"]["fontSize"], 120);
        assert_eq!(json["notesOverlay"]["showCueId"], false);
        assert_eq!(json["windowOverlay"]["timecode"], false);
        assert_eq!(json["windowOverlay"]["logo"], false);
        assert_eq!(json["window"]["x"], -1920);
    }

    #[test]
    fn one_bad_video_value_loses_only_itself() {
        let (settings, _dir) = load_text(
            r##"{ "video": {
                "notesOverlay": { "enabled": true, "fontSize": "big", "fit": false,
                                  "align": "left", "color": "white", "showCueId": 1,
                                  "background": "red" },
                "windowOverlay": { "timecode": "no", "countdown": false, "logo": 7 },
                "window": { "monitor": 3, "x": 40, "y": "top", "width": 0,
                            "height": -5, "fullscreen": true } } }"##,
        );
        let notes = &settings.video.notes_overlay;
        assert!(notes.enabled);
        assert_eq!(notes.font_size, 48);
        assert!(!notes.fit);
        assert_eq!(notes.align, OverlayAlign::Bottom);
        assert_eq!(notes.color, OverlayColor::White);
        assert!(notes.show_cue_id);
        assert_eq!(notes.background, "#000000B3");
        assert!(settings.video.window_overlay.timecode);
        assert!(!settings.video.window_overlay.countdown);
        assert!(settings.video.window_overlay.logo);
        let window = &settings.video.window;
        assert_eq!(window.monitor, None);
        assert_eq!(window.x, Some(40));
        assert_eq!(window.y, None);
        assert_eq!((window.width, window.height), (960, 540));
        assert!(window.fullscreen);
    }

    #[test]
    fn the_overlay_font_size_is_held_in_12_to_200() {
        for (written, read) in [(4, 12), (12, 12), (200, 200), (900, 200)] {
            let (settings, _dir) = load_text(&format!(
                r#"{{ "video": {{ "notesOverlay": {{ "fontSize": {written} }} }} }}"#
            ));
            assert_eq!(settings.video.notes_overlay.font_size, read);
        }
    }

    #[test]
    fn a_bad_video_section_keeps_the_other_sections() {
        let (settings, _dir) = load_text(r#"{ "video": [1, 2], "language": "vi" }"#);
        assert_eq!(settings.video, Video::default());
        assert_eq!(settings.language, Some(Language::Vi));
        for background in ["#AABBCC", "#aabbcc80"] {
            let (settings, _dir) = load_text(&format!(
                r#"{{ "video": {{ "notesOverlay": {{ "background": "{background}" }} }} }}"#
            ));
            assert_eq!(settings.video.notes_overlay.background, background);
        }
    }

    fn chasing() -> TimecodeIn {
        TimecodeIn {
            source: InSource::Artnet,
            mode: InMode::Chase,
            ltc: LtcIn {
                device: Some("USB Audio".into()),
                channel: 3,
            },
            mtc: MtcIn {
                port: Some("Desk".into()),
            },
            artnet: ArtnetIn {
                interface: Some("en0".into()),
                stream: Some(2),
            },
            offset_frames: -12,
            freewheel_frames: 250,
        }
    }

    #[test]
    fn timecode_in_round_trips_under_the_interface_names() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            timecode_in: chasing(),
            ..Settings::default()
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()), settings);
        let saved: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.path().join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(
            saved["timecodeIn"],
            serde_json::json!({
                "source": "artnet",
                "mode": "chase",
                "ltc": { "device": "USB Audio", "channel": 3 },
                "mtc": { "port": "Desk" },
                "artnet": { "interface": "en0", "stream": 2 },
                "offsetFrames": -12,
                "freewheelFrames": 250
            })
        );
    }

    #[test]
    fn timecode_in_defaults_are_the_documented_ones() {
        let input = TimecodeIn::default();
        assert_eq!(input.source, InSource::Disabled);
        assert_eq!(input.mode, InMode::Follow);
        assert_eq!(
            input.ltc,
            LtcIn {
                device: None,
                channel: 0
            }
        );
        assert_eq!(input.mtc.port, None);
        assert_eq!(input.artnet, ArtnetIn::default());
        assert_eq!(input.offset_frames, 0);
        assert_eq!(input.freewheel_frames, 10);
        let (old, _dir) = load_text(r#"{ "language": "vi" }"#);
        assert_eq!(old.timecode_in, input);
    }

    #[test]
    fn a_bad_timecode_in_field_falls_back_alone() {
        let good = serde_json::to_value(chasing()).unwrap();
        let fields: [(&[&str], serde_json::Value); 9] = [
            (&["source"], "tape".into()),
            (&["mode"], 3.into()),
            (&["ltc", "device"], 7.into()),
            (&["ltc", "channel"], (-1).into()),
            (&["mtc", "port"], false.into()),
            (&["artnet", "interface"], serde_json::json!([])),
            (&["artnet", "stream"], 256.into()),
            (&["offsetFrames"], "ten".into()),
            (&["freewheelFrames"], (-5).into()),
        ];
        for (path, bad) in fields {
            let mut file = good.clone();
            let mut slot = &mut file;
            for key in path {
                slot = &mut slot[*key];
            }
            *slot = bad;
            let text = serde_json::json!({ "timecodeIn": file }).to_string();
            let (settings, _dir) = load_text(&text);
            let mut expected = chasing();
            let stock = TimecodeIn::default();
            match path {
                ["source"] => expected.source = stock.source,
                ["mode"] => expected.mode = stock.mode,
                ["ltc", "device"] => expected.ltc.device = None,
                ["ltc", "channel"] => expected.ltc.channel = 0,
                ["mtc", "port"] => expected.mtc.port = None,
                ["artnet", "interface"] => expected.artnet.interface = None,
                ["artnet", "stream"] => expected.artnet.stream = None,
                ["offsetFrames"] => expected.offset_frames = 0,
                _ => expected.freewheel_frames = stock.freewheel_frames,
            }
            assert_eq!(settings.timecode_in, expected, "{path:?}");
        }
        let (broken, _dir) = load_text(r#"{ "timecodeIn": "on", "language": "vi" }"#);
        assert_eq!(broken.timecode_in, TimecodeIn::default());
        assert_eq!(broken.language, Some(Language::Vi));
    }

    #[test]
    fn out_of_range_timecode_in_values_fall_back() {
        let mut input = chasing();
        input.offset_frames = 31;
        input.freewheel_frames = 251;
        input.ltc.channel = 64;
        input.mtc.port = Some("   ".into());
        input.artnet.interface = Some("x".repeat(257));
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            timecode_in: input,
            ..Settings::default()
        };
        save(dir.path(), &settings).unwrap();
        let loaded = load(dir.path()).timecode_in;
        assert_eq!(loaded.offset_frames, 0);
        assert_eq!(loaded.freewheel_frames, 10);
        assert_eq!(loaded.ltc.channel, 0);
        assert_eq!(loaded.mtc.port, None);
        assert_eq!(loaded.artnet.interface, None);
        let mut edge = chasing();
        edge.offset_frames = -30;
        edge.freewheel_frames = 0;
        edge.ltc.channel = 63;
        let settings = Settings {
            timecode_in: edge.clone(),
            ..Settings::default()
        };
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()).timecode_in, edge);
    }

    #[test]
    fn mtc_in_on_the_mtc_out_port_loops_back() {
        let with = |input: Option<&str>, output: Option<&str>, enabled: bool| {
            let mut settings = Settings::default();
            settings.timecode_in.source = InSource::Mtc;
            settings.timecode_in.mtc.port = input.map(str::to_string);
            settings.timecode.mtc.enabled = enabled;
            settings.timecode.mtc.port = output.map(str::to_string);
            settings
        };
        assert!(with(Some("Desk"), Some("Desk"), true).mtc_loops_back());
        assert!(with(Some("Desk "), Some("Desk"), true).mtc_loops_back());
        assert!(with(Some("Cuebo:Cuebo 128:0"), None, true).mtc_loops_back());
        assert!(!with(Some("Desk"), Some("Desk"), false).mtc_loops_back());
        assert!(!with(Some("Desk"), Some("Other"), true).mtc_loops_back());
        assert!(!with(None, None, true).mtc_loops_back());
        assert!(!with(Some("Cuebo In"), None, true).mtc_loops_back());
        let mut ltc = with(Some("Desk"), Some("Desk"), true);
        ltc.timecode_in.source = InSource::Ltc;
        assert!(!ltc.mtc_loops_back());
    }
}
