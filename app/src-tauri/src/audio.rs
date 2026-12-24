//! The playback engine seen from the window: commands, events, and the settings it follows.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, OnceLock, PoisonError, RwLock};

use cuebo_engine::chase::{ChaseConfig, ChaseState, InputProblem, TimecodeSample, TimecodeSource};
use cuebo_engine::device_watch::learnt_id;
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, AuxFailure, AuxSpec, AuxState, ChaseMode, ChaseSetup, DeviceInfo,
    DeviceRef, Driver, EndAction, Engine, EngineEvent, EngineStatus, InProblem, InterfaceInfo,
    Levels, LoopRange, LtcSlot, LtcSlotState, LtcSlotStatus, MediaReason, MtcConfig,
    MusicSlotState, MusicSlotStatus, OpenDevice, OscDestination, OscEvent, OscOutState,
    OscOutStatus, OutputState, Problem, ReadFile, Resume, SlotLevels, SlotMix, Status,
    StreamConfig, TimecodeInStatus, TrackSpec, TransportState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use timecode::{FrameRate, Timecode};

use crate::awake::Awake;
use crate::commands::CommandError;
use crate::osc_in::{self, OscIn, OscPayload, OutStatus};
use crate::post::post;
use crate::settings::{self, ArtnetMode, InMode, InSource, Settings, TimecodeIn};
use crate::video::window::VideoFeedState;

/// What the shell asks of the engine, so the settings logic can be tested on a fake one.
pub trait EngineControl: Send + Sync {
    fn devices(&self) -> Vec<DeviceInfo>;
    fn midi_ports(&self) -> Vec<String>;
    fn midi_ports_listed(&self, ports: Vec<String>);
    fn status(&self) -> EngineStatus;
    fn set_device(&self, device: Option<DeviceRef>);
    fn set_routing(&self, map: &[cuebo_engine::ChannelSource]);
    fn set_levels(&self, levels: Levels);
    fn set_mtc(&self, config: MtcConfig);
    fn set_artnet(&self, config: ArtnetConfig);
    fn load(&self, seq: u64, track: Option<TrackSpec>, next: Option<(TrackSpec, EndAction)>);
    fn edit(
        &self,
        seq: u64,
        track: TrackSpec,
        next: Option<(TrackSpec, EndAction)>,
        resume: Option<Resume>,
    );
    fn play(&self, seq: u64);
    fn pause(&self, seq: u64);
    fn seek(&self, seq: u64, position_samples: i64);
    fn set_return_to_start(&self, seq: u64, enabled: bool);
    fn set_next(&self, next: Option<TrackSpec>, end: EndAction);
    fn set_osc(&self, enabled: bool, muted: bool, destinations: Vec<OscDestination>);
    fn set_osc_events(&self, track_id: &str, events: Vec<OscEvent>);
    fn set_osc_state(&self, packet: Option<Vec<u8>>);
    fn set_timecode_in(&self, setup: Option<ChaseSetup>);
    fn set_chase(&self, config: ChaseConfig, mode: ChaseMode);
    fn close_timecode_in(&self);
    fn stop_chasing(&self);
    fn set_tracks(&self, tracks: Vec<TrackSpec>);
    fn set_ltc_slots(&self, slots: Vec<Option<LtcSlot>>);
    fn set_loop(&self, range: Option<LoopRange>);
    fn take_levels(&self) -> Vec<SlotLevels>;
    fn clear_cache(&self) -> std::io::Result<u64>;
    fn set_cache_cap(&self, bytes: u64) -> std::io::Result<u64>;
    fn set_slot_mix(&self, track_id: &str, mix: [SlotMix; 3]);
    fn track_rate(&self) -> Option<u32>;
}

impl EngineControl for Engine {
    fn devices(&self) -> Vec<DeviceInfo> {
        Engine::devices(self)
    }
    fn midi_ports(&self) -> Vec<String> {
        Engine::midi_ports(self)
    }
    fn midi_ports_listed(&self, ports: Vec<String>) {
        Engine::midi_ports_listed(self, ports)
    }
    fn status(&self) -> EngineStatus {
        Engine::status(self)
    }
    fn set_device(&self, device: Option<DeviceRef>) {
        Engine::set_device_ref(self, device)
    }
    fn set_routing(&self, map: &[cuebo_engine::ChannelSource]) {
        Engine::set_routing(self, map)
    }
    fn set_levels(&self, levels: Levels) {
        Engine::set_levels(self, levels)
    }
    fn set_mtc(&self, config: MtcConfig) {
        Engine::set_mtc(self, config)
    }
    fn set_artnet(&self, config: ArtnetConfig) {
        Engine::set_artnet(self, config)
    }
    fn load(&self, seq: u64, track: Option<TrackSpec>, next: Option<(TrackSpec, EndAction)>) {
        Engine::load_with_next(self, seq, track, next)
    }
    fn edit(
        &self,
        seq: u64,
        track: TrackSpec,
        next: Option<(TrackSpec, EndAction)>,
        resume: Option<Resume>,
    ) {
        Engine::edit(self, seq, track, next, resume)
    }
    fn play(&self, seq: u64) {
        Engine::play(self, seq)
    }
    fn pause(&self, seq: u64) {
        Engine::pause(self, seq)
    }
    fn seek(&self, seq: u64, position_samples: i64) {
        Engine::seek(self, seq, position_samples)
    }
    fn set_return_to_start(&self, seq: u64, enabled: bool) {
        Engine::set_return_to_start(self, seq, enabled)
    }
    fn set_next(&self, next: Option<TrackSpec>, end: EndAction) {
        Engine::set_next(self, next, end);
    }
    fn set_osc(&self, enabled: bool, muted: bool, destinations: Vec<OscDestination>) {
        Engine::set_osc(self, enabled, muted, destinations)
    }
    fn set_osc_events(&self, track_id: &str, events: Vec<OscEvent>) {
        Engine::set_osc_events(self, track_id, events)
    }
    fn set_osc_state(&self, packet: Option<Vec<u8>>) {
        Engine::set_osc_state(self, packet)
    }
    fn set_timecode_in(&self, setup: Option<ChaseSetup>) {
        Engine::set_timecode_in(self, setup);
    }
    fn set_chase(&self, config: ChaseConfig, mode: ChaseMode) {
        Engine::set_chase(self, config, mode);
    }
    fn close_timecode_in(&self) {
        Engine::close_timecode_in(self);
    }
    fn stop_chasing(&self) {
        Engine::stop_chasing(self);
    }
    fn set_loop(&self, range: Option<LoopRange>) {
        Engine::set_loop(self, range)
    }
    fn set_tracks(&self, tracks: Vec<TrackSpec>) {
        Engine::set_tracks(self, tracks);
    }
    fn set_ltc_slots(&self, slots: Vec<Option<LtcSlot>>) {
        Engine::set_ltc_slots(self, slots);
    }
    fn take_levels(&self) -> Vec<SlotLevels> {
        Engine::take_levels(self)
    }
    fn clear_cache(&self) -> std::io::Result<u64> {
        Engine::clear_cache(self)
    }
    fn set_cache_cap(&self, bytes: u64) -> std::io::Result<u64> {
        Engine::set_cache_cap(self, bytes)
    }
    fn set_slot_mix(&self, track_id: &str, mix: [SlotMix; 3]) {
        Engine::set_slot_mix(self, track_id, mix)
    }
    fn track_rate(&self) -> Option<u32> {
        let state = Engine::state(self);
        state.track_id.map(|_| state.sample_rate)
    }
}

/// The A–B loop of the loaded track as the window reports it, in seconds of the track.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopState {
    pub on: bool,
    pub start_seconds: f64,
    pub end_seconds: f64,
}

pub const LOOP_STATE_ADDRESS: &str = "/cuebo/abloop/state";

fn loop_state_packet(state: LoopState) -> Result<Vec<u8>, &'static str> {
    let time = |seconds: f64| {
        (seconds.is_finite() && seconds >= 0.0 && seconds <= f64::from(f32::MAX))
            .then_some(cuebo_osc::Arg::Float(seconds as f32))
    };
    let (Some(start), Some(end)) = (time(state.start_seconds), time(state.end_seconds)) else {
        return Err("a loop time is not a time");
    };
    let message = cuebo_osc::Message {
        address: LOOP_STATE_ADDRESS.into(),
        args: vec![cuebo_osc::Arg::Int(i32::from(state.on)), start, end],
    };
    let mut bytes = Vec::new();
    cuebo_osc::encode(&message, &mut bytes).map_err(|_| "the loop state cannot be written")?;
    Ok(bytes)
}

/// What the window reports for the status messages.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OscStatus {
    pub playing: bool,
    /// OUT on OSC's 0–255 scale.
    pub volume: u8,
    pub chasing: bool,
}

const STATUS_ADDRESSES: [&str; 3] = [
    "/cuebo/volume/state",
    "/cuebo/transport/state",
    "/cuebo/chase/state",
];

fn status_packets(status: OscStatus) -> [Vec<u8>; 3] {
    let values = [
        i32::from(status.volume),
        i32::from(status.playing),
        i32::from(status.chasing),
    ];
    std::array::from_fn(|n| {
        let message = cuebo_osc::Message {
            address: STATUS_ADDRESSES[n].into(),
            args: vec![cuebo_osc::Arg::Int(values[n])],
        };
        let mut bytes = Vec::new();
        // An address and one int always encode.
        let _ = cuebo_osc::encode(&message, &mut bytes);
        bytes
    })
}

/// One OSC message of a track, as the window writes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct OscEventText {
    /// In samples of the track.
    pub sample: i64,
    /// The destination by its place in the settings; a `[name]` in the text wins.
    pub dest: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OscEventsPayload {
    pub refused: usize,
}

/// The destinations of the settings, in order, each with its place in the engine's list.
/// `None`: it could not be given to the engine (no such interface, or a host that is not an
/// IPv4 address), and it shows as failed.
#[derive(Clone, Debug, Default, PartialEq)]
struct OscPlaces(Vec<(String, Option<u8>)>);

#[derive(Clone, Debug, PartialEq)]
struct OscOut {
    enabled: bool,
    muted: bool,
    send_state: bool,
    destinations: Vec<OscDestination>,
    places: OscPlaces,
}

fn osc_out_of(settings: &Settings, address_of: &dyn Fn(&str) -> Option<Ipv4Addr>) -> OscOut {
    let osc = &settings.osc;
    let mut destinations = Vec::new();
    let mut places = Vec::new();
    for one in &osc.destinations {
        let host = settings::destination_address(&one.host);
        let interface = match &one.interface {
            None => Some(None),
            Some(name) => address_of(name).map(Some),
        };
        let place = match (host, interface) {
            (Some(host), Some(interface)) => {
                destinations.push(OscDestination {
                    target: SocketAddrV4::new(host, one.port),
                    interface,
                    offset_ms: one.offset_ms,
                });
                u8::try_from(destinations.len() - 1).ok()
            }
            _ => None,
        };
        places.push((one.name.clone(), place));
    }
    OscOut {
        enabled: osc.send,
        muted: osc.muted,
        send_state: osc.send_state,
        destinations,
        places: OscPlaces(places),
    }
}

/// The engine's messages for one track, and how many cells could not be sent.
fn osc_events_of(texts: &[OscEventText], places: &OscPlaces) -> (Vec<OscEvent>, usize) {
    let mut events = Vec::new();
    let mut refused = 0;
    for one in texts {
        let Ok((name, message)) = cuebo_osc::parse_cell(&one.text) else {
            refused += 1;
            continue;
        };
        let place = match &name {
            Some(name) => places
                .0
                .iter()
                .find(|(own, _)| own.eq_ignore_ascii_case(name)),
            None => places.0.get(one.dest),
        };
        let Some((_, place)) = place else {
            refused += 1;
            continue;
        };
        let mut bytes = Vec::new();
        if cuebo_osc::encode(&message, &mut bytes).is_err() {
            refused += 1;
            continue;
        }
        // A destination that could not be opened shows as failed; its cells are not refused.
        if let Some(dest) = place {
            events.push(OscEvent {
                sample: one.sample,
                dest: *dest,
                bytes,
            });
        }
    }
    (events, refused)
}

fn out_status(places: &OscPlaces, engine: &[OscOutStatus]) -> Vec<OutStatus> {
    (places.0.iter())
        .map(|(name, place)| {
            let status = place.and_then(|place| engine.get(usize::from(place)));
            let state = match (place, status.map(|status| status.state)) {
                (None, _) => "failed",
                (_, Some(OscOutState::Sending)) => "sending",
                (_, Some(OscOutState::Failed)) => "failed",
                _ => "off",
            };
            OutStatus {
                name: name.clone(),
                state,
                sent: status.map_or(0, |status| status.sent),
                missed: status.map_or(0, |status| status.missed),
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransportPayload {
    pub seq: u64,
    pub status: &'static str,
    pub track_id: Option<String>,
    pub position_samples: i64,
    pub sample_rate: u32,
    pub driver: &'static str,
    #[serde(rename = "loop")]
    pub loop_seconds: Option<LoopSeconds>,
    pub heard_at_ms: Option<f64>,
    pub play_pending: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopSeconds {
    pub start_seconds: f64,
    pub end_seconds: f64,
}

/// A loop as the interface sends it, in seconds of the track.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopRequest {
    pub track_id: String,
    pub start_seconds: f64,
    pub end_seconds: f64,
}

/// What the shell knows of a track the engine took, to read a loop's seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnownTrack {
    pub sample_rate: u32,
    pub frames: u64,
}

/// In samples of the track, as a seek is; `known` is None when the engine never took it.
pub fn loop_range(
    request: LoopRequest,
    known: Option<KnownTrack>,
) -> Result<LoopRange, &'static str> {
    let known = known.ok_or("the engine has no such track")?;
    let sample = |seconds: f64| {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err("a loop time is not a time");
        }
        let sample = (seconds * f64::from(known.sample_rate)).round();
        // Checked before the cast, which would saturate a huge time into a wrong sample.
        if sample > known.frames as f64 {
            return Err("a loop time is past the end of the track");
        }
        Ok(sample as u64)
    };
    Ok(LoopRange {
        start_sample: sample(request.start_seconds)?,
        end_sample: sample(request.end_seconds)?,
        track_id: request.track_id,
        sample_rate: known.sample_rate,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemPayload {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<MediaReasonPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_seconds: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaReasonPayload {
    NoAudio,
    DiskFull,
    TooLong,
    NoLength,
    CacheRead,
    CacheTooLarge,
    CacheWrite,
}

impl From<MediaReason> for MediaReasonPayload {
    fn from(reason: MediaReason) -> MediaReasonPayload {
        match reason {
            MediaReason::NoAudio => MediaReasonPayload::NoAudio,
            MediaReason::DiskFull => MediaReasonPayload::DiskFull,
            MediaReason::TooLong => MediaReasonPayload::TooLong,
            MediaReason::NoLength => MediaReasonPayload::NoLength,
            MediaReason::CacheRead => MediaReasonPayload::CacheRead,
            MediaReason::CacheTooLarge => MediaReasonPayload::CacheTooLarge,
            MediaReason::CacheWrite => MediaReasonPayload::CacheWrite,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutputPayload {
    pub state: &'static str,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub device: Option<DevicePayload>,
    pub problem: Option<ProblemPayload>,
    /// The track's problem, also while a device problem is `problem`.
    pub media_problem: Option<ProblemPayload>,
    /// The cache's problem, also while another one is `problem`.
    pub cache_problem: Option<ProblemPayload>,
    pub mtc: OutputPayload,
    pub artnet: OutputPayload,
    pub virtual_midi: bool,
    /// Only the shell knows it: the engine's own status has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub osc: Option<OscPayload>,
    pub timecode_in: TimecodeInPayload,
    pub ltc_slots: Vec<LtcSlotPayload>,
    pub underruns: u64,
    pub preparing: Option<PreparingPayload>,
    pub music_slot: MusicSlotPayload,
    pub aux: [AuxPayload; 2],
    pub files: [Option<FilePayload>; 3],
    pub next_file: Option<FilePayload>,
    pub output_delay_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FilePayload {
    pub path: String,
    /// The same text as at the end of what `media_analyze` gives for this version of the file.
    pub stamp: String,
}

impl From<&ReadFile> for FilePayload {
    fn from(file: &ReadFile) -> FilePayload {
        FilePayload {
            path: file.path.to_string_lossy().into_owned(),
            stamp: file.stamp.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AuxPayload {
    Empty,
    Preparing { progress: f32 },
    Ready,
    Failed { reason: AuxFailurePayload },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuxFailurePayload {
    NoAudio,
    Unreadable,
    Damaged,
    DiskFull,
    TooLong,
    NotStarted,
}

impl From<&AuxState> for AuxPayload {
    fn from(state: &AuxState) -> AuxPayload {
        match state {
            AuxState::Empty => AuxPayload::Empty,
            AuxState::Preparing { progress } => AuxPayload::Preparing {
                progress: *progress,
            },
            AuxState::Ready => AuxPayload::Ready,
            AuxState::Failed(reason) => AuxPayload::Failed {
                reason: match reason {
                    AuxFailure::NoAudio => AuxFailurePayload::NoAudio,
                    AuxFailure::Unreadable => AuxFailurePayload::Unreadable,
                    AuxFailure::Damaged => AuxFailurePayload::Damaged,
                    AuxFailure::DiskFull => AuxFailurePayload::DiskFull,
                    AuxFailure::TooLong => AuxFailurePayload::TooLong,
                    AuxFailure::NotStarted => AuxFailurePayload::NotStarted,
                },
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicSlotPayload {
    pub state: &'static str,
    pub wanted: Option<String>,
    pub last_channels: Option<u16>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stand_in: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparingPayload {
    pub track_id: String,
    pub progress: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LtcSlotPayload {
    pub state: &'static str,
    pub device: Option<DevicePayload>,
    pub last_channels: Option<u16>,
    pub behind: bool,
    pub joining: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stand_in: bool,
}

const LTC_SLOTS: usize = 2;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimecodeInPayload {
    pub state: &'static str,
    pub rate: Option<&'static str>,
    pub timecode: Option<String>,
    pub problem: Option<&'static str>,
    pub other_track_id: Option<String>,
    /// The LTC input device open now, under its name in the list.
    pub device: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInputPayload {
    pub name: String,
    pub channels: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevicePayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub channels: u16,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NetworkInterfacePayload {
    pub name: String,
    pub address: String,
    pub broadcast: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineTrack {
    pub id: String,
    pub media_path: Option<String>,
    pub sample_rate: u32,
    pub frames: u64,
    pub pre_roll_samples: u64,
    pub frame_rate: String,
    pub offset_frames: u64,
    /// An absent list keeps all the channels.
    #[serde(default)]
    pub ltc_channels: Vec<u16>,
    #[serde(default)]
    pub main_gain_db: f64,
    #[serde(default)]
    pub aux: [Option<EngineAux>; 2],
}

/// How one slot sounds, as the window says it: `offsetSeconds` is later than the music.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotMixPayload {
    pub offset_seconds: f64,
    pub gain_db: f64,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineAux {
    pub path: String,
    #[serde(flatten)]
    pub mix: SlotMixPayload,
}

/// What happens at the end of the loaded track: `"stop" | "playNext" | "advance"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndActionPayload {
    Stop,
    PlayNext,
    Advance,
}

impl From<EndActionPayload> for EndAction {
    fn from(payload: EndActionPayload) -> EndAction {
        match payload {
            EndActionPayload::Stop => EndAction::Stop,
            EndActionPayload::PlayNext => EndAction::PlayNext,
            EndActionPayload::Advance => EndAction::Advance,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineLevels {
    pub volume_db: f32,
    pub ltc_level_db: f32,
    pub ltc_muted: bool,
}

pub fn transport_payload(state: &TransportState) -> TransportPayload {
    TransportPayload {
        seq: state.seq,
        status: match state.status {
            Status::Stopped => "stopped",
            Status::Playing => "playing",
            Status::Paused => "paused",
        },
        track_id: state.track_id.clone(),
        position_samples: state.position_samples,
        sample_rate: state.sample_rate,
        driver: match state.driver {
            Driver::App => "app",
            Driver::Chase => "chase",
        },
        loop_seconds: state.loop_range.map(|(start, end)| {
            let rate = f64::from(state.sample_rate.max(1));
            LoopSeconds {
                start_seconds: start as f64 / rate,
                end_seconds: end as f64 / rate,
            }
        }),
        heard_at_ms: state.heard_at_unix_ms,
        play_pending: state.play_pending,
    }
}

pub(crate) fn rate_label(rate: FrameRate) -> &'static str {
    match rate {
        FrameRate::F24 => "24",
        FrameRate::F25 => "25",
        FrameRate::F2997Df => "29.97",
        FrameRate::F30 => "30",
    }
}

/// `HH:MM:SS:FF`, or `HH:MM:SS;FF` for drop-frame.
fn timecode_label(frame: u64, rate: FrameRate) -> String {
    let tc = Timecode::from_frame_number(frame, rate);
    let mark = if rate.is_drop_frame() { ';' } else { ':' };
    format!(
        "{:02}:{:02}:{:02}{mark}{:02}",
        tc.hours, tc.minutes, tc.seconds, tc.frames
    )
}

pub fn timecode_in_payload(status: Option<&TimecodeInStatus>) -> TimecodeInPayload {
    let Some(status) = status else {
        return TimecodeInPayload {
            state: "off",
            rate: None,
            timecode: None,
            problem: None,
            other_track_id: None,
            device: None,
        };
    };
    let (state, rate) = match status.state {
        ChaseState::NoSignal => ("noSignal", None),
        ChaseState::Locking => ("locking", None),
        ChaseState::Locked { rate } => ("locked", Some(rate)),
        ChaseState::Freewheel { rate } => ("freewheel", Some(rate)),
        ChaseState::Stopped { rate, .. } => ("stopped", Some(rate)),
    };
    let (problem, other_track_id) = match &status.problem {
        None => (None, None),
        Some(InProblem::InputDevice) => (Some("inputDevice"), None),
        Some(InProblem::PortInUse) => (Some("portInUse"), None),
        Some(InProblem::RateMismatch) => (Some("rateMismatch"), None),
        Some(InProblem::OtherTrack { track_id }) => (Some("otherTrack"), Some(track_id.clone())),
    };
    TimecodeInPayload {
        state,
        rate: rate.map(rate_label),
        timecode: rate
            .zip(status.timecode)
            .map(|(rate, frame)| timecode_label(frame, rate)),
        problem,
        other_track_id,
        device: status.device.clone(),
    }
}

fn output_payload(state: &OutputState) -> OutputPayload {
    match state {
        OutputState::Off => OutputPayload {
            state: "off",
            message: None,
        },
        OutputState::Running => OutputPayload {
            state: "running",
            message: None,
        },
        OutputState::Failed(why) => OutputPayload {
            state: "failed",
            message: Some(why.clone()),
        },
    }
}

fn device_payload(device: &OpenDevice) -> DevicePayload {
    DevicePayload {
        id: device.id.clone(),
        name: device.name.clone(),
        channels: device.channels,
        sample_rate: device.sample_rate,
    }
}

fn ltc_slot_payload(slot: &LtcSlotStatus) -> LtcSlotPayload {
    LtcSlotPayload {
        state: match slot.state {
            LtcSlotState::Off => "off",
            LtcSlotState::Running => "running",
            LtcSlotState::Lost => "lost",
            LtcSlotState::Failed => "failed",
            // Both play through slot 1: the page tells its stand-in from `musicSlot.standIn`.
            LtcSlotState::SameAsMusic | LtcSlotState::WithMusicInstead => "sameAsMusic",
        },
        device: slot.device.as_ref().map(device_payload),
        last_channels: slot.last_channels,
        behind: slot.behind,
        joining: slot.joining,
        stand_in: slot.stand_in,
    }
}

fn music_slot_payload(slot: &MusicSlotStatus) -> MusicSlotPayload {
    MusicSlotPayload {
        state: match slot.state {
            MusicSlotState::Running => "running",
            MusicSlotState::NotConnected => "notConnected",
            MusicSlotState::Connecting => "connecting",
            MusicSlotState::Failed => "failed",
            MusicSlotState::NoDevice => "noDevice",
        },
        wanted: slot.wanted.clone(),
        last_channels: slot.last_channels,
        stand_in: slot.stand_in,
    }
}

fn device_line(name: Option<&str>, slot: Option<usize>, what: &str) -> String {
    let device = match (name, slot) {
        (Some(name), None) => format!("audio device {name}"),
        (Some(name), Some(slot)) => format!("audio device {name} (LTC slot {slot})"),
        (None, None) => "the system default audio device".to_string(),
        (None, Some(slot)) => format!("the audio device of LTC slot {slot}"),
    };
    format!("Cuebo: {device} {what}")
}

/// The lines to log for devices that went or came back; `ltc_devices` are the slots' chosen names.
pub fn device_log(
    before: &EngineStatus,
    after: &EngineStatus,
    ltc_devices: &[Option<String>],
) -> Option<String> {
    let open_name = |status: &EngineStatus| status.device.as_ref().map(|d| d.name.clone());
    let mut lines = Vec::new();
    let (was, now) = (&before.music_slot, &after.music_slot);
    if was.state != now.state {
        let name = now
            .wanted
            .clone()
            .or_else(|| open_name(after))
            .or_else(|| open_name(before));
        lines.push(match now.state {
            MusicSlotState::Running => device_line(name.as_deref(), None, "is back"),
            MusicSlotState::NotConnected => device_line(name.as_deref(), None, "is not connected"),
            MusicSlotState::Connecting => device_line(name.as_deref(), None, "is connecting"),
            MusicSlotState::Failed => device_line(name.as_deref(), None, "would not open"),
            MusicSlotState::NoDevice => "Cuebo: there is no audio output device".to_string(),
        });
    }
    use LtcSlotState::{Failed, Lost, Running};
    let off = LtcSlotStatus::default();
    for index in 0..before.ltc_slots.len().max(after.ltc_slots.len()) {
        let was = before.ltc_slots.get(index).unwrap_or(&off);
        let now = after.ltc_slots.get(index).unwrap_or(&off);
        // Turning a slot on or off is a setting, not a device coming or going.
        let what = match (&was.state, &now.state) {
            (a, b) if a == b => continue,
            (_, Lost) => "is not connected",
            (_, Failed) => "would not open",
            (Lost | Failed, Running) => "is back",
            _ => continue,
        };
        let name = ltc_devices.get(index).cloned().flatten().or_else(|| {
            [&now.device, &was.device]
                .into_iter()
                .flatten()
                .map(|d| d.name.clone())
                .next()
        });
        lines.push(device_line(name.as_deref(), Some(index + 2), what));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn problem_payload(problem: &Problem) -> ProblemPayload {
    let plain = |code, message: &str| ProblemPayload {
        code,
        message: message.to_string(),
        reason: None,
        limit_seconds: None,
    };
    match problem {
        Problem::NoDevice => plain("noDevice", "there is no audio output device"),
        Problem::DeviceOpen(why) => plain("deviceOpen", why),
        Problem::DeviceLost(why) => plain("deviceLost", why),
        Problem::Cache(why) => plain("cache", why),
        Problem::Media(media) => ProblemPayload {
            code: "media",
            message: media.message.clone(),
            reason: media.reason.map(MediaReasonPayload::from),
            limit_seconds: media.limit_seconds,
        },
    }
}

pub fn status_payload(status: &EngineStatus) -> StatusPayload {
    let off = LtcSlotStatus::default();
    StatusPayload {
        device: status.device.as_ref().map(device_payload),
        problem: status.problem.as_ref().map(problem_payload),
        media_problem: status.media_problem.as_ref().map(problem_payload),
        cache_problem: status.cache_problem.as_ref().map(problem_payload),
        mtc: output_payload(&status.mtc),
        artnet: output_payload(&status.artnet),
        virtual_midi: status.virtual_midi,
        osc: None,
        timecode_in: timecode_in_payload(status.timecode_in.as_ref()),
        ltc_slots: (0..LTC_SLOTS)
            .map(|index| ltc_slot_payload(status.ltc_slots.get(index).unwrap_or(&off)))
            .collect(),
        underruns: status.underruns,
        preparing: status.preparing.as_ref().map(|preparing| PreparingPayload {
            track_id: preparing.track_id.clone(),
            progress: preparing.progress,
        }),
        music_slot: music_slot_payload(&status.music_slot),
        aux: [
            AuxPayload::from(&status.aux[0]),
            AuxPayload::from(&status.aux[1]),
        ],
        files: status
            .files
            .each_ref()
            .map(|file| file.as_ref().map(FilePayload::from)),
        next_file: status.next_file.as_ref().map(FilePayload::from),
        output_delay_ms: status.output_delay_ms,
    }
}

fn frame_rate(text: &str) -> Option<FrameRate> {
    match text {
        "24" => Some(FrameRate::F24),
        "25" => Some(FrameRate::F25),
        "29.97" => Some(FrameRate::F2997Df),
        "30" => Some(FrameRate::F30),
        _ => None,
    }
}

/// `None` for a frame rate the engine does not know: the track is refused.
pub fn track_spec(track: EngineTrack) -> Option<TrackSpec> {
    Some(TrackSpec {
        rate: frame_rate(&track.frame_rate)?,
        id: track.id,
        media: track
            .media_path
            .filter(|path| !path.is_empty())
            .map(PathBuf::from),
        sample_rate: track.sample_rate,
        frames: track.frames,
        pre_roll_samples: track.pre_roll_samples,
        offset_frames: track.offset_frames,
        ltc_channels: track.ltc_channels,
        main_gain_db: slot_gain(track.main_gain_db),
        aux: track.aux.map(|aux| {
            let aux = aux.filter(|aux| !aux.path.is_empty())?;
            Some(AuxSpec {
                path: PathBuf::from(aux.path),
                mix: slot_mix(aux.mix, track.sample_rate),
            })
        }),
    })
}

fn slot_gain(db: f64) -> f64 {
    if db.is_finite() {
        db.clamp(
            cuebo_project::MIN_SLOT_GAIN_DB,
            cuebo_project::MAX_SLOT_GAIN_DB,
        )
    } else {
        0.0
    }
}

/// The offset in samples of the track at `rate`, as every position of a `TrackSpec` is.
pub fn slot_mix(mix: SlotMixPayload, rate: u32) -> SlotMix {
    let samples = mix.offset_seconds * f64::from(rate);
    SlotMix {
        offset_samples: if samples.is_finite() {
            samples.round() as i64
        } else {
            0
        },
        gain_db: slot_gain(mix.gain_db),
        muted: mix.muted,
    }
}

fn engine_source(source: settings::ChannelSource) -> cuebo_engine::ChannelSource {
    use cuebo_engine::ChannelSource as Engine;
    use settings::ChannelSource as Saved;
    match source {
        Saved::Mute => Engine::Mute,
        Saved::Left => Engine::Left,
        Saved::Right => Engine::Right,
        Saved::Mono => Engine::Mono,
        Saved::Ltc => Engine::Ltc,
    }
}

/// Saved under the chosen name, which the device may have opened under another.
fn routing_for(
    routes: &BTreeMap<String, Vec<settings::ChannelSource>>,
    device: &OpenDevice,
    wanted: Option<&str>,
) -> Vec<cuebo_engine::ChannelSource> {
    match routes.get(wanted.unwrap_or(&device.name)) {
        Some(saved) => saved.iter().copied().map(engine_source).collect(),
        None => cuebo_engine::default_routing(usize::from(device.channels)),
    }
}

/// Without music a slot gets only its LTC routes.
fn ltc_slots_of(settings: &Settings) -> Vec<Option<LtcSlot>> {
    let output = &settings.audio_output;
    output
        .ltc_slots
        .iter()
        .map(|slot| {
            let device = slot.device.clone().filter(|_| slot.enabled)?;
            let routes = output.routes.get(&device).map_or_else(Vec::new, |saved| {
                saved
                    .iter()
                    .map(|route| match route {
                        _ if slot.music => engine_source(*route),
                        settings::ChannelSource::Ltc => cuebo_engine::ChannelSource::Ltc,
                        _ => cuebo_engine::ChannelSource::Mute,
                    })
                    .collect()
            });
            Some(LtcSlot {
                device,
                device_id: slot.device_id.clone(),
                routes,
                delay_ms: slot.delay_ms,
                music: slot.music,
            })
        })
        .collect()
}

fn levels_of(settings: &Settings) -> Levels {
    let ltc = &settings.timecode.ltc;
    Levels {
        volume_db: settings.audio_output.volume_db as f32,
        ltc_level_db: ltc.level_db as f32,
        ltc_muted: ltc.muted,
    }
}

fn mtc_of(settings: &Settings) -> MtcConfig {
    let mtc = &settings.timecode.mtc;
    MtcConfig {
        enabled: mtc.enabled,
        port: mtc.port.clone(),
        offset_frames: mtc.offset_frames,
    }
}

/// The engine's Art-Net settings, and why they are off when the address cannot be used.
fn artnet_of(settings: &Settings) -> (ArtnetConfig, Option<String>) {
    let artnet = &settings.timecode.artnet;
    let mut config = ArtnetConfig {
        enabled: artnet.enabled,
        interface: artnet.interface.clone(),
        target: ArtnetTarget::Broadcast,
        offset_frames: artnet.offset_frames,
    };
    if artnet.mode == ArtnetMode::Unicast {
        match artnet.address.trim().parse::<Ipv4Addr>() {
            Ok(address) => config.target = ArtnetTarget::Unicast(address),
            Err(_) if artnet.enabled => {
                config.enabled = false;
                let why = format!("{} is not an IPv4 address", artnet.address);
                return (config, Some(why));
            }
            Err(_) => {}
        }
    }
    (config, None)
}

pub fn audio_device_payload(device: DeviceInfo) -> AudioDevicePayload {
    AudioDevicePayload {
        id: device.id,
        name: device.name,
        channels: device.channels,
        is_default: device.is_default,
    }
}

pub fn interface_payload(interface: InterfaceInfo) -> NetworkInterfacePayload {
    NetworkInterfacePayload {
        name: interface.name,
        address: interface.address.to_string(),
        broadcast: interface.broadcast.to_string(),
    }
}

/// A timecode input that could not be opened: it only tells why, for the window to show.
struct Unopened(InputProblem);

impl TimecodeSource for Unopened {
    fn poll(&mut self, _: &mut Vec<TimecodeSample>) {}
    fn problem(&self) -> Option<InputProblem> {
        Some(self.0)
    }
}

type Opener =
    Box<dyn Fn(&TimecodeIn) -> Result<Box<dyn TimecodeSource>, InputProblem> + Send + Sync>;

fn open_input(input: &TimecodeIn) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    match input.source {
        InSource::Disabled => Err(InputProblem::InputDevice),
        InSource::Ltc => cuebo_engine::open_ltc(input.ltc.device.as_deref(), input.ltc.channel),
        InSource::Mtc => cuebo_engine::open_mtc(input.mtc.port.as_deref()),
        InSource::Artnet => {
            let interface = match &input.artnet.interface {
                None => None,
                Some(name) => Some(
                    cuebo_engine::interfaces()
                        .into_iter()
                        .find(|interface| &interface.name == name)
                        .map(|interface| interface.address)
                        .ok_or(InputProblem::InputDevice)?,
                ),
            };
            cuebo_engine::open_artnet(interface, input.artnet.stream, None)
        }
    }
}

/// What the engine is told about timecode in, and whether it would hear its own MTC.
fn timecode_in_of(settings: &Settings) -> (TimecodeIn, bool) {
    (settings.timecode_in.clone(), settings.mtc_loops_back())
}

fn chase_setup(host: &AudioHost, input: &TimecodeIn, loops_back: bool) -> Option<ChaseSetup> {
    if input.source == InSource::Disabled {
        return None;
    }
    let source = if loops_back {
        Err(InputProblem::PortInUse)
    } else {
        (host.open_input)(input)
    };
    let source = source.unwrap_or_else(|problem| Box::new(Unopened(problem)));
    let (config, mode) = chase_of(input);
    Some((source, config, mode))
}

fn chase_of(input: &TimecodeIn) -> (ChaseConfig, ChaseMode) {
    let config = ChaseConfig {
        freewheel_frames: input.freewheel_frames,
        offset_frames: input.offset_frames,
    };
    let mode = match input.mode {
        InMode::Follow => ChaseMode::Follow,
        InMode::Chase => ChaseMode::Chase,
    };
    (config, mode)
}

/// What opens the source; the rest is changed on the open one.
fn same_source((a, a_loops): &(TimecodeIn, bool), (b, b_loops): &(TimecodeIn, bool)) -> bool {
    (a.source, &a.ltc, &a.mtc, &a.artnet, a_loops) == (b.source, &b.ltc, &b.mtc, &b.artnet, b_loops)
}

/// The engine, the settings applied to it, and what the shell adds to its status.
pub struct AudioHost {
    engine: RwLock<Option<Arc<dyn EngineControl>>>,
    /// Held while settings are applied, so two saves never interleave.
    applied: Mutex<Option<Settings>>,
    routes: Mutex<Routes>,
    artnet_problem: Mutex<Option<String>>,
    /// Whether the machine is kept awake, told to the thread that asks the system.
    awake: Mutex<(bool, mpsc::Sender<bool>)>,
    emit_status: OnceLock<Box<dyn Fn(StatusPayload) + Send + Sync>>,
    open_input: Opener,
    osc_in: OscIn,
    osc_out: Mutex<HeldOsc>,
    /// The tracks the engine took, to turn a loop's seconds into samples.
    known: Mutex<KnownTracks>,
    cache_dir: OnceLock<PathBuf>,
    /// The last status, to log only devices that changed.
    seen: Mutex<EngineStatus>,
    ltc_devices: Mutex<Vec<Option<String>>>,
    /// Given the stored ids of the open devices, off the engine's thread.
    learn: OnceLock<Box<dyn Fn(Vec<String>) + Send + Sync>>,
    /// Ids handed to `learn` since the settings last changed.
    ids_seen: Mutex<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheCleared {
    pub removed_bytes: u64,
    pub kept_bytes: u64,
    pub failed: Option<String>,
}

/// A cache, or one being made, as `pcm_cache.rs` names them: a stray file is not the cache.
fn is_cache_file(name: &str) -> bool {
    let (hash, rest) = name.split_at_checked(16).unwrap_or(("", ""));
    let hex = hash.len() == 16 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    hex && (rest == ".pcm" || (rest.starts_with(".pcm.") && rest.ends_with(".tmp")))
}

/// Loaded and next tracks outlive a new show list: the engine may still be playing one.
const RECENT_TRACKS: usize = 8;

#[derive(Default)]
struct KnownTracks {
    show: HashMap<String, KnownTrack>,
    /// Loaded or promised next, newest last.
    recent: VecDeque<(String, KnownTrack)>,
}

impl KnownTracks {
    fn get(&self, id: &str) -> Option<KnownTrack> {
        self.recent
            .iter()
            .rev()
            .find(|(other, _)| other == id)
            .map(|(_, known)| *known)
            .or_else(|| self.show.get(id).copied())
    }

    fn add(&mut self, id: String, known: KnownTrack) {
        self.recent.retain(|(other, _)| *other != id);
        self.recent.push_back((id, known));
        if self.recent.len() > RECENT_TRACKS {
            self.recent.pop_front();
        }
    }
}

/// Only a track the engine will take: `track_spec` refuses an unknown frame rate.
fn known_track(track: &EngineTrack) -> Option<(String, KnownTrack)> {
    frame_rate(&track.frame_rate)?;
    let known = KnownTrack {
        sample_rate: track.sample_rate,
        frames: track.frames,
    };
    Some((track.id.clone(), known))
}

/// What OSC out was last given, and the text of each track's messages to read again when the
/// destinations change.
#[derive(Default)]
struct HeldOsc {
    given: Option<OscOut>,
    texts: HashMap<String, Vec<OscEventText>>,
    /// The last `/cuebo/abloop/state`, kept while its box is off to send when it is ticked.
    loop_state: Option<Vec<u8>>,
    /// The last of each of `STATUS_ADDRESSES`, kept the same way.
    status: [Option<Vec<u8>>; 3],
}

impl HeldOsc {
    fn sending_state(&self) -> bool {
        self.given.as_ref().is_some_and(|osc| osc.send_state)
    }

    fn state_packets(&self) -> impl Iterator<Item = &Vec<u8>> {
        self.loop_state.iter().chain(self.status.iter().flatten())
    }
}

#[derive(Default)]
struct Routes {
    map: BTreeMap<String, Vec<settings::ChannelSource>>,
    /// The chosen name the routing was last set for.
    routed_for: Option<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AudioHost {
    pub fn new(engine: Arc<dyn EngineControl>, mut awake: Awake) -> AudioHost {
        let (tell, told) = mpsc::channel();
        // The system's answer can take a while: never on the engine's thread.
        let _ = std::thread::Builder::new()
            .name("cuebo-awake".into())
            .spawn(move || {
                for playing in told {
                    awake.update(playing);
                }
            });
        AudioHost {
            engine: RwLock::new(Some(engine)),
            applied: Mutex::new(None),
            routes: Mutex::default(),
            artnet_problem: Mutex::new(None),
            awake: Mutex::new((false, tell)),
            emit_status: OnceLock::new(),
            osc_in: OscIn::default(),
            osc_out: Mutex::default(),
            open_input: Box::new(open_input),
            known: Mutex::default(),
            cache_dir: OnceLock::new(),
            seen: Mutex::new(stopped_status().clone()),
            ltc_devices: Mutex::default(),
            learn: OnceLock::new(),
            ids_seen: Mutex::default(),
        }
    }

    fn remember_show(&self, tracks: &[EngineTrack]) {
        lock(&self.known).show = tracks.iter().filter_map(known_track).collect();
    }

    fn remember_playing(&self, track: Option<&EngineTrack>) {
        if let Some((id, known)) = track.and_then(known_track) {
            lock(&self.known).add(id, known);
        }
    }

    pub fn set_loop(&self, request: Option<LoopRequest>) -> Result<(), &'static str> {
        let range = match request {
            Some(request) => {
                let known = lock(&self.known).get(&request.track_id);
                Some(loop_range(request, known)?)
            }
            None => None,
        };
        with_engine(self, |engine| engine.set_loop(range));
        Ok(())
    }

    /// Replaces the messages of one track; gives how many cells were refused.
    pub fn set_osc_events(&self, track_id: &str, texts: Vec<OscEventText>) -> usize {
        let mut out = lock(&self.osc_out);
        let places = out
            .given
            .as_ref()
            .map(|osc| osc.places.clone())
            .unwrap_or_default();
        let (events, refused) = osc_events_of(&texts, &places);
        out.texts.insert(track_id.to_string(), texts);
        if let Some(engine) = self.engine() {
            engine.set_osc_events(track_id, events);
        }
        refused
    }

    fn set_osc_out(&self, engine: &dyn EngineControl, osc: OscOut) {
        let mut out = lock(&self.osc_out);
        let moved = out.given.as_ref().map(|old| &old.places) != Some(&osc.places);
        let was_sending_state = out.sending_state();
        // Off before new sockets open, which send the state the engine holds; on after.
        if was_sending_state && !osc.send_state {
            engine.set_osc_state(None);
        }
        engine.set_osc(osc.enabled, osc.muted, osc.destinations.clone());
        if moved {
            for (track_id, texts) in &out.texts {
                engine.set_osc_events(track_id, osc_events_of(texts, &osc.places).0);
            }
        }
        // The engine holds one packet and sends it again itself; the whole set is sent again here,
        // after `set_osc`, so the sockets it opens are there to send it.
        let place = |osc: &OscOut| -> Vec<_> {
            (osc.destinations.iter())
                .map(|to| (to.target, to.interface))
                .collect()
        };
        // The same settings again are a retry of a destination that failed.
        let reopened = out.given.as_ref().is_none_or(|old| {
            *old == osc
                || old.enabled != osc.enabled
                || place(old) != place(&osc)
                || (old.muted && !osc.muted)
        });
        if osc.send_state && (!was_sending_state || reopened) {
            for packet in out.state_packets() {
                engine.set_osc_state(Some(packet.clone()));
            }
        }
        out.given = Some(osc);
    }

    /// Each message whose value changed goes to the engine, which sends it at once.
    pub fn set_status(&self, status: OscStatus) {
        let mut out = lock(&self.osc_out);
        let sending = out.sending_state();
        let engine = self.engine();
        for (held, packet) in out.status.iter_mut().zip(status_packets(status)) {
            if held.as_ref() == Some(&packet) {
                continue;
            }
            *held = Some(packet.clone());
            if let (true, Some(engine)) = (sending, &engine) {
                engine.set_osc_state(Some(packet));
            }
        }
    }

    pub fn set_loop_state(&self, state: LoopState) -> Result<(), &'static str> {
        let packet = loop_state_packet(state)?;
        let mut out = lock(&self.osc_out);
        if out.loop_state.as_ref() == Some(&packet) {
            return Ok(());
        }
        out.loop_state = Some(packet.clone());
        if out.sending_state() {
            if let Some(engine) = self.engine() {
                engine.set_osc_state(Some(packet));
            }
        }
        Ok(())
    }

    pub fn osc_in(&self) -> &OscIn {
        &self.osc_in
    }

    fn engine(&self) -> Option<Arc<dyn EngineControl>> {
        self.engine
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn engine_control(&self) -> Option<Arc<dyn EngineControl>> {
        self.engine()
    }

    pub fn set_cache_dir(&self, dir: PathBuf) {
        let _ = self.cache_dir.set(dir);
    }

    /// Clears the long tracks' cache, but for the files the engine holds.
    pub fn clear_cache(&self) -> std::io::Result<CacheCleared> {
        let engine = self.engine().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "the engine is not running",
            )
        })?;
        let before = self.cache_bytes();
        let cleared = engine.clear_cache();
        let kept_bytes = self.cache_bytes();
        Ok(match cleared {
            Ok(removed_bytes) => CacheCleared {
                removed_bytes,
                kept_bytes,
                failed: None,
            },
            // A file that stays makes the engine drop its count: the folder tells what went.
            Err(error) => CacheCleared {
                removed_bytes: before.saturating_sub(kept_bytes),
                kept_bytes,
                failed: Some(error.to_string()),
            },
        })
    }

    fn cache_bytes(&self) -> u64 {
        let Some(Ok(entries)) = self.cache_dir.get().map(std::fs::read_dir) else {
            return 0;
        };
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_str().is_some_and(is_cache_file))
            .filter_map(|entry| entry.metadata().ok())
            .filter(|metadata| metadata.is_file())
            .map(|metadata| metadata.len())
            .sum()
    }

    /// The peaks since the last read; none while the engine is not there.
    pub fn take_levels(&self) -> Vec<SlotLevels> {
        self.engine()
            .map(|engine| engine.take_levels())
            .unwrap_or_default()
    }

    pub fn status(&self) -> StatusPayload {
        let status = self.engine().map(|engine| engine.status());
        status.map_or_else(
            || self.with_shell(stopped_status()),
            |s| self.with_shell(&s),
        )
    }

    /// The engine's status with what only the shell knows.
    pub fn with_shell(&self, status: &EngineStatus) -> StatusPayload {
        let mut payload = status_payload(status);
        if let Some(why) = lock(&self.artnet_problem).clone() {
            payload.artnet = OutputPayload {
                state: "failed",
                message: Some(why),
            };
        }
        let mut osc = self.osc_in.payload();
        if let Some(out) = &lock(&self.osc_out).given {
            osc.out = out_status(&out.places, &status.osc);
        }
        payload.osc = Some(osc);
        payload
    }

    pub fn on_status_change(&self, emit: Box<dyn Fn(StatusPayload) + Send + Sync>) {
        let _ = self.emit_status.set(emit);
    }

    pub fn on_open_ids(&self, learn: Box<dyn Fn(Vec<String>) + Send + Sync>) {
        let _ = self.learn.set(learn);
    }

    pub fn midi_ports(&self) -> Vec<String> {
        let Some(engine) = self.engine_control() else {
            return Vec::new();
        };
        let ports = engine.midi_ports();
        engine.midi_ports_listed(ports.clone());
        ports
    }

    /// A chosen MTC-in port that would not open is opened again once a refresh lists it.
    pub fn reopen_mtc_in(&self, ports: &[String]) {
        let Some(engine) = self.engine_control() else {
            return;
        };
        // Read under the lock: a second refresh then sees the input the first one opened.
        let applied = lock(&self.applied);
        let unopened = engine.status().timecode_in.is_some_and(|input| {
            matches!(
                input.problem,
                Some(InProblem::InputDevice | InProblem::PortInUse)
            )
        });
        let listed = |input: &TimecodeIn| {
            input.source == InSource::Mtc
                && input
                    .mtc
                    .port
                    .as_ref()
                    .is_some_and(|port| ports.contains(port))
        };
        // On the MTC out port it can never open.
        let input = applied
            .as_ref()
            .map(timecode_in_of)
            .filter(|(input, loops_back)| unopened && !loops_back && listed(input));
        if let Some((input, _)) = input {
            engine.close_timecode_in();
            engine.set_timecode_in(chase_setup(self, &input, false));
        }
    }

    pub fn applied(&self) -> Option<Settings> {
        lock(&self.applied).clone()
    }

    /// The ids of open devices that the saved labels name by their raw id; the engine is not told.
    pub fn learn_ids(&self, open: &[String]) -> bool {
        let mut applied = lock(&self.applied);
        let Some(settings) = applied.as_mut() else {
            return false;
        };
        let audio = &mut settings.audio_output;
        let mut learnt = false;
        let slots = audio
            .ltc_slots
            .iter_mut()
            .map(|slot| (&slot.device, &mut slot.device_id));
        for (label, id) in std::iter::once((&audio.device, &mut audio.device_id)).chain(slots) {
            let Some(label) = label.as_deref().filter(|_| id.is_none()) else {
                continue;
            };
            *id = open.iter().find_map(|open| learnt_id(label, Some(open)));
            learnt |= id.is_some();
        }
        learnt
    }

    /// From the engine's control thread.
    pub fn on_event(&self, event: &EngineEvent) {
        match event {
            EngineEvent::Transport(state) => {
                let playing = state.status == Status::Playing;
                let mut awake = lock(&self.awake);
                if awake.0 != playing {
                    awake.0 = playing;
                    let _ = awake.1.send(playing);
                }
            }
            EngineEvent::Status(status) => {
                // Not here: a save may hold the settings while it waits for this thread.
                let ids = open_ids(status);
                let fresh = {
                    let mut seen = lock(&self.ids_seen);
                    let fresh: Vec<String> = ids
                        .iter()
                        .filter(|id| !seen.contains(id))
                        .cloned()
                        .collect();
                    seen.extend(fresh.iter().cloned());
                    !fresh.is_empty()
                };
                if let (true, Some(learn)) = (fresh, self.learn.get()) {
                    learn(ids);
                }
                if let Some(lines) = self.log_devices(status) {
                    crate::log::line(format_args!("{lines}"));
                }
                self.route(
                    status.device.as_ref(),
                    status.music_slot.wanted.as_deref(),
                    false,
                );
            }
        }
    }

    fn log_devices(&self, status: &EngineStatus) -> Option<String> {
        let names = lock(&self.ltc_devices).clone();
        let mut seen = lock(&self.seen);
        let lines = device_log(&seen, status, &names);
        *seen = status.clone();
        lines
    }

    /// Sets the routing saved for the open device, when it changed or `again` asks.
    fn route(&self, device: Option<&OpenDevice>, wanted: Option<&str>, again: bool) {
        let Some(engine) = self.engine() else {
            return;
        };
        let mut routes = lock(&self.routes);
        let Some(device) = device else {
            routes.routed_for = None;
            return;
        };
        let name = wanted.unwrap_or(&device.name);
        if !again && routes.routed_for.as_deref() == Some(name) {
            return;
        }
        routes.routed_for = Some(name.to_string());
        // Sent under the lock, so an older map never lands after a newer one.
        engine.set_routing(&routing_for(&routes.map, device, wanted));
    }

    fn set_artnet_problem(&self, why: Option<String>) {
        let changed = {
            let mut problem = lock(&self.artnet_problem);
            let changed = *problem != why;
            *problem = why;
            changed
        };
        if let (true, Some(emit)) = (changed, self.emit_status.get()) {
            emit(self.status());
        }
    }

    /// Settings read at start, unless a save got there first.
    pub fn apply_initial(&self, settings: Settings) {
        let mut applied = lock(&self.applied);
        if applied.is_none() {
            lock(&self.ids_seen).clear();
            apply(self, None, &settings);
            *applied = Some(settings);
        }
    }

    /// The settings as applied, which is what to save.
    pub fn apply_saved(&self, settings: &Settings) -> Settings {
        let mut applied = lock(&self.applied);
        let mut settings = settings.clone();
        settings::checked_ids(&mut settings.audio_output);
        if let Some(before) = applied.as_ref() {
            kept_ids(before, &mut settings);
        }
        lock(&self.ids_seen).clear();
        apply(self, applied.as_ref(), &settings);
        *applied = Some(settings.clone());
        settings
    }

    /// Stops the engine, so no sound thread outlives the window.
    pub fn shutdown(&self) {
        self.osc_in.stop();
        let engine = self
            .engine
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some(engine) = engine else {
            return;
        };
        // A command or an event may still hold it for a moment.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while Arc::strong_count(&engine) > 1 && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        drop(engine);
    }
}

fn stopped_status() -> &'static EngineStatus {
    static STOPPED: OnceLock<EngineStatus> = OnceLock::new();
    STOPPED.get_or_init(|| EngineStatus {
        device: None,
        problem: None,
        media_problem: None,
        cache_problem: None,
        mtc: OutputState::Off,
        artnet: OutputState::Off,
        virtual_midi: false,
        timecode_in: None,
        ltc_slots: Vec::new(),
        underruns: 0,
        preparing: None,
        music_slot: Default::default(),
        osc: Vec::new(),
        aux: Default::default(),
        files: Default::default(),
        next_file: None,
        output_delay_ms: 0,
    })
}

fn open_ids(status: &EngineStatus) -> Vec<String> {
    let ltc = status
        .ltc_slots
        .iter()
        .filter_map(|slot| slot.device.as_ref());
    status
        .device
        .iter()
        .chain(ltc)
        .filter_map(|device| device.id.clone())
        .collect()
}

/// The page's copy lacks the ids the shell learnt since: one it sends without is kept while the
/// label is the same. An id the page chose itself is in its copy, so sent without, it is dropped.
fn kept_ids(before: &Settings, after: &mut Settings) {
    let keep = |old: (&Option<String>, &Option<String>),
                new: (&Option<String>, &mut Option<String>)| {
        let learnt = old
            .0
            .as_deref()
            .zip(old.1.as_deref())
            .and_then(|(label, id)| learnt_id(label, Some(id)));
        if new.1.is_none() && new.0 == old.0 && learnt.is_some() {
            *new.1 = learnt;
        }
    };
    let (old, new) = (&before.audio_output, &mut after.audio_output);
    keep(
        (&old.device, &old.device_id),
        (&new.device, &mut new.device_id),
    );
    for (old, new) in old.ltc_slots.iter().zip(&mut new.ltc_slots) {
        keep(
            (&old.device, &old.device_id),
            (&new.device, &mut new.device_id),
        );
    }
}

/// An id added under a label that carries its raw id is the device the engine has open. A plain
/// label may have opened its twin, so an id added to it is opened again.
fn same_choice<T: PartialEq + Clone>(
    before: &T,
    after: &T,
    label: impl Fn(&T) -> Option<String>,
    id: impl Fn(&T) -> Option<String>,
    with_id: impl Fn(&T, Option<String>) -> T,
) -> bool {
    let named = |label: Option<String>, id: Option<String>| {
        label.is_some_and(|label| learnt_id(&label, id.as_deref()).is_some())
    };
    before == after
        || (id(before).is_none()
            && named(label(after), id(after))
            && with_id(before, id(after)) == *after)
}

/// Everything at start (`before` is `None`), then only what differs.
pub fn apply(host: &AudioHost, before: Option<&Settings>, after: &Settings) {
    let Some(engine) = host.engine() else {
        return;
    };
    let output = &after.audio_output;
    host.osc_in
        .apply(&after.osc.listen, &osc_in::interface_address);
    let chosen = |audio: &settings::AudioOutput| (audio.device.clone(), audio.device_id.clone());
    let device_changed = before.is_none_or(|b| {
        !same_choice(
            &chosen(&b.audio_output),
            &chosen(output),
            |(label, _)| label.clone(),
            |(_, id)| id.clone(),
            |(label, _), id| (label.clone(), id),
        )
    });
    let routes_changed = before.map(|b| &b.audio_output.routes) != Some(&output.routes);
    if routes_changed {
        lock(&host.routes).map = output.routes.clone();
    }
    if device_changed {
        engine.set_device(output.device.as_deref().map(|label| DeviceRef {
            id: output.device_id.clone(),
            ..label.into()
        }));
    }
    let music = engine.status();
    let open = music.device.as_ref();
    let wanted = music.music_slot.wanted.as_deref();
    // Routes saved for an LTC slot's device are not the music device's business.
    let own_routes_changed = open.is_some_and(|open| {
        let name = wanted.unwrap_or(&open.name);
        before.map(|b| b.audio_output.routes.get(name)) != Some(output.routes.get(name))
    });
    if device_changed || own_routes_changed {
        host.route(open, wanted, true);
    }
    // The engine started with the saved cap; a smaller one clears old caches at once.
    let cap = cache_cap_bytes(after);
    if before.is_some_and(|before| cache_cap_bytes(before) != cap) {
        if let Err(error) = engine.set_cache_cap(cap) {
            crate::log::line(format_args!("Cuebo could not apply the cache cap: {error}"));
        }
    }
    let levels = levels_of(after);
    if before.map(levels_of) != Some(levels) {
        engine.set_levels(levels);
    }
    let slots = ltc_slots_of(after);
    *lock(&host.ltc_devices) = slots
        .iter()
        .map(|slot| slot.as_ref().map(|slot| slot.device.clone()))
        .collect();
    let slots_changed = before.is_none_or(|b| {
        let old = ltc_slots_of(b);
        old.len() != slots.len()
            || !old.iter().zip(&slots).all(|(old, new)| {
                same_choice(
                    old,
                    new,
                    |slot| slot.as_ref().map(|slot| slot.device.clone()),
                    |slot| slot.as_ref().and_then(|slot| slot.device_id.clone()),
                    |slot, device_id| slot.clone().map(|slot| LtcSlot { device_id, ..slot }),
                )
            })
    });
    if slots_changed {
        engine.set_ltc_slots(slots);
    }
    // A failed output is opened again by saving the same settings: the way to retry it.
    let status = engine.status();
    let failed = |state: &OutputState| matches!(state, OutputState::Failed(_));
    let mtc = mtc_of(after);
    if before.map(mtc_of) != Some(mtc.clone()) || failed(&status.mtc) {
        engine.set_mtc(mtc);
    }
    let (artnet, problem) = artnet_of(after);
    if before.map(artnet_of) != Some((artnet.clone(), problem.clone())) || failed(&status.artnet) {
        engine.set_artnet(artnet);
        host.set_artnet_problem(problem);
    }
    let osc = osc_out_of(after, &osc_in::interface_address);
    let osc_failed = status
        .osc
        .iter()
        .any(|out| out.state == OscOutState::Failed)
        || osc.places.0.iter().any(|(_, place)| place.is_none());
    if lock(&host.osc_out).given.as_ref() != Some(&osc) || osc_failed {
        host.set_osc_out(engine.as_ref(), osc);
    }
    // Only a change of this section touches the input: a retry of an unopened one would chase
    // again from a saved Chase the user has since stopped.
    let input = timecode_in_of(after);
    let was = before.map(timecode_in_of);
    if was.as_ref() == Some(&input) {
        return;
    }
    let unopened = status.timecode_in.as_ref().is_some_and(|input| {
        matches!(
            input.problem,
            Some(InProblem::InputDevice | InProblem::PortInUse)
        )
    });
    match was {
        Some(was) if !unopened && same_source(&was, &input) => {
            let (config, mode) = chase_of(&input.0);
            engine.set_chase(config, mode);
        }
        Some(_) => {
            // The old source holds the port the new one may need.
            engine.close_timecode_in();
            engine.set_timecode_in(chase_setup(host, &input.0, input.1));
        }
        None => engine.set_timecode_in(chase_setup(host, &input.0, input.1)),
    }
}

/// The cache gets a folder of its own: clearing it removes every file in that folder.
pub fn stream_config(data_dir: Option<PathBuf>, settings: &Settings) -> StreamConfig {
    let Some(dir) = data_dir else {
        return StreamConfig::in_memory_only();
    };
    StreamConfig {
        cache_cap_bytes: cache_cap_bytes(settings),
        ..StreamConfig::new(dir.join("pcm-cache"))
    }
}

fn cache_cap_bytes(settings: &Settings) -> u64 {
    let gib = settings.audio_output.cache_cap_gb.clamp(1.0, 1024.0);
    (gib * f64::from(1u32 << 30)) as u64
}

fn send(app: &AppHandle, event: &'static str, payload: impl Serialize + Clone + Send + 'static) {
    let app = app.clone();
    post(move || {
        let _ = app.emit(event, payload);
    });
}

/// Starts the engine, its events going to the window, and applies the saved settings.
pub fn start(app: &AppHandle, settings: Settings) {
    let data_dir = app
        .path()
        .app_data_dir()
        .inspect_err(|error| {
            crate::log::line(format_args!(
                "Cuebo has no data folder for the music cache: {error}"
            ));
        })
        .ok();
    let stream = stream_config(data_dir, &settings);
    let cache_dir = stream.has_cache().then(|| stream.cache_dir.clone());
    let events = app.clone();
    let engine = Engine::start_with_devices(
        Arc::new(cuebo_engine::load_media),
        cuebo_engine::system_devices(),
        stream,
        move |event| {
            let host = events.try_state::<AudioHost>();
            if let Some(host) = &host {
                host.on_event(&event);
            }
            match &event {
                EngineEvent::Transport(state) => {
                    let payload = transport_payload(state);
                    if let Some(video) = events.try_state::<VideoFeedState>() {
                        video.remember_transport(&payload);
                    }
                    send(&events, "transport://state", payload);
                }
                EngineEvent::Status(status) => {
                    let payload = match &host {
                        Some(host) => host.with_shell(status),
                        None => status_payload(status),
                    };
                    send(&events, "engine://status", payload);
                }
            }
        },
    );
    let host = AudioHost::new(Arc::new(engine), Awake::system());
    let saver = app.clone();
    host.on_open_ids(Box::new(move |ids| {
        let app = saver.clone();
        std::thread::spawn(move || crate::commands::learn_ids(&app, &ids));
    }));
    if let Some(dir) = cache_dir {
        host.set_cache_dir(dir);
    }
    let emitter = app.clone();
    host.on_status_change(Box::new(move |payload| {
        send(&emitter, "engine://status", payload);
    }));
    let told = app.clone();
    let heard = app.clone();
    host.osc_in().connect(
        Box::new(move |command| {
            send(&heard, "osc://command", command);
        }),
        Box::new(move || {
            if let Some(host) = told.try_state::<AudioHost>() {
                send(&told, "engine://status", host.status());
            }
        }),
    );
    app.manage(host);
    let starting = app.clone();
    // Opening the device takes a moment; the window does not wait for it.
    std::thread::spawn(move || starting.state::<AudioHost>().apply_initial(settings));
}

fn with_engine<T>(host: &AudioHost, ask: impl FnOnce(&dyn EngineControl) -> T) -> Option<T> {
    host.engine_control().map(|engine| ask(engine.as_ref()))
}

#[tauri::command(async)]
pub fn audio_devices(host: State<'_, AudioHost>) -> Vec<AudioDevicePayload> {
    with_engine(&host, |engine| engine.devices())
        .unwrap_or_default()
        .into_iter()
        .map(audio_device_payload)
        .collect()
}

#[tauri::command(async)]
pub fn midi_ports(host: State<'_, AudioHost>) -> Vec<String> {
    host.midi_ports()
}

#[tauri::command(async)]
pub fn audio_input_devices() -> Vec<AudioInputPayload> {
    cuebo_engine::ltc_input_devices()
        .into_iter()
        .map(|device| AudioInputPayload {
            name: device.name,
            channels: device.channels,
        })
        .collect()
}

#[tauri::command(async)]
pub fn midi_input_ports(host: State<'_, AudioHost>) -> Vec<String> {
    let ports = cuebo_engine::mtc_input_ports();
    host.reopen_mtc_in(&ports);
    ports
}

#[tauri::command]
pub fn engine_stop_chasing(host: State<'_, AudioHost>) {
    with_engine(&host, |engine| engine.stop_chasing());
}

pub fn set_tracks(host: &AudioHost, tracks: Vec<EngineTrack>) {
    host.remember_show(&tracks);
    let specs = tracks.into_iter().filter_map(track_spec).collect();
    with_engine(host, |engine| engine.set_tracks(specs));
}

/// The show's tracks, so the engine can name the one timecode coming in belongs to.
#[tauri::command]
pub fn engine_set_tracks(host: State<'_, AudioHost>, tracks: Vec<EngineTrack>) {
    set_tracks(&host, tracks);
}

#[tauri::command]
pub fn engine_set_loop(
    host: State<'_, AudioHost>,
    range: Option<LoopRequest>,
) -> Result<(), CommandError> {
    host.set_loop(range)
        .map_err(|why| CommandError::new("invalid", why))
}

#[tauri::command]
pub fn engine_set_slot_mix(host: State<'_, AudioHost>, track_id: String, mix: [SlotMixPayload; 3]) {
    set_slot_mix(&host, &track_id, mix);
}

/// The engine leaves it alone unless `track_id` is the track it has now.
pub fn set_slot_mix(host: &AudioHost, track_id: &str, mix: [SlotMixPayload; 3]) {
    with_engine(host, |engine| {
        if let Some(rate) = engine.track_rate() {
            engine.set_slot_mix(track_id, mix.map(|slot| slot_mix(slot, rate)));
        }
    });
}

// Async: removing many GB of files takes a while.
#[tauri::command(async)]
pub fn engine_clear_cache(host: State<'_, AudioHost>) -> Result<CacheCleared, CommandError> {
    host.clear_cache()
        .map_err(|error| CommandError::new("io", error))
}

#[tauri::command]
pub fn network_interfaces() -> Vec<NetworkInterfacePayload> {
    cuebo_engine::interfaces()
        .into_iter()
        .map(interface_payload)
        .collect()
}

#[tauri::command]
pub fn osc_set_events(
    host: State<'_, AudioHost>,
    track_id: String,
    events: Vec<OscEventText>,
) -> OscEventsPayload {
    OscEventsPayload {
        refused: host.set_osc_events(&track_id, events),
    }
}

#[tauri::command]
pub fn osc_send_loop_state(
    host: State<'_, AudioHost>,
    state: LoopState,
) -> Result<(), CommandError> {
    host.set_loop_state(state)
        .map_err(|why| CommandError::new("invalid", why))
}

#[tauri::command]
pub fn osc_send_status(host: State<'_, AudioHost>, status: OscStatus) {
    host.set_status(status);
}

#[tauri::command]
pub fn engine_status(host: State<'_, AudioHost>) -> StatusPayload {
    host.status()
}

#[tauri::command]
pub fn engine_levels(host: State<'_, AudioHost>, levels: EngineLevels) {
    with_engine(&host, |engine| {
        engine.set_levels(Levels {
            volume_db: levels.volume_db,
            ltc_level_db: levels.ltc_level_db,
            ltc_muted: levels.ltc_muted,
        })
    });
}

#[tauri::command]
pub fn transport_load(
    host: State<'_, AudioHost>,
    seq: u64,
    track: Option<EngineTrack>,
    next: Option<EngineTrack>,
    end_action: Option<EndActionPayload>,
) {
    load(&host, seq, track, next, end_action);
}

pub fn load(
    host: &AudioHost,
    seq: u64,
    track: Option<EngineTrack>,
    next: Option<EngineTrack>,
    end_action: Option<EndActionPayload>,
) {
    host.remember_playing(track.as_ref());
    host.remember_playing(next.as_ref());
    let next = next_spec(next, end_action);
    with_engine(host, |engine| {
        engine.load(seq, track.and_then(track_spec), next)
    });
}

#[tauri::command]
pub fn transport_edit(
    host: State<'_, AudioHost>,
    seq: u64,
    track: EngineTrack,
    next: Option<EngineTrack>,
    end_action: Option<EndActionPayload>,
    resume: Option<ResumePayload>,
) {
    edit(&host, seq, track, next, end_action, resume);
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumePayload {
    position_samples: i64,
    play: bool,
}

pub fn edit(
    host: &AudioHost,
    seq: u64,
    track: EngineTrack,
    next: Option<EngineTrack>,
    end_action: Option<EndActionPayload>,
    resume: Option<ResumePayload>,
) {
    host.remember_playing(Some(&track));
    host.remember_playing(next.as_ref());
    let next = next_spec(next, end_action);
    let resume = resume.map(|resume| Resume {
        position_samples: resume.position_samples,
        play: resume.play,
    });
    with_engine(host, |engine| match track_spec(track) {
        Some(track) => engine.edit(seq, track, next, resume),
        None => engine.load(seq, None, None),
    });
}

fn next_spec(
    next: Option<EngineTrack>,
    end: Option<EndActionPayload>,
) -> Option<(TrackSpec, EndAction)> {
    let (next, end) = next.zip(end)?;
    Some((track_spec(next)?, end.into()))
}

#[tauri::command]
pub fn transport_play(host: State<'_, AudioHost>, seq: u64) {
    with_engine(&host, |engine| engine.play(seq));
}

#[tauri::command]
pub fn transport_pause(host: State<'_, AudioHost>, seq: u64) {
    with_engine(&host, |engine| engine.pause(seq));
}

#[tauri::command]
pub fn transport_seek(host: State<'_, AudioHost>, seq: u64, position_samples: i64) {
    with_engine(&host, |engine| engine.seek(seq, position_samples));
}

#[tauri::command]
pub fn transport_return_to_start(host: State<'_, AudioHost>, seq: u64, enabled: bool) {
    with_engine(&host, |engine| engine.set_return_to_start(seq, enabled));
}

pub fn set_next(host: &AudioHost, next: Option<EngineTrack>, end_action: EndActionPayload) {
    host.remember_playing(next.as_ref());
    with_engine(host, |engine| {
        engine.set_next(next.and_then(track_spec), end_action.into())
    });
}

#[tauri::command]
pub fn transport_set_next(
    host: State<'_, AudioHost>,
    next: Option<EngineTrack>,
    end_action: EndActionPayload,
) {
    set_next(&host, next, end_action);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuebo_engine::{FileStamp, MediaProblem, Preparing};
    use serde_json::{json, Value};
    use settings::ChannelSource as Route;

    type Load = (u64, Option<TrackSpec>, Option<(TrackSpec, EndAction)>);
    type Edit = (
        u64,
        TrackSpec,
        Option<(TrackSpec, EndAction)>,
        Option<Resume>,
    );

    /// A device set: its id and label.
    type Chosen = Option<(Option<String>, String)>;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        status: Mutex<Option<EngineStatus>>,
        routings: Mutex<Vec<Vec<cuebo_engine::ChannelSource>>>,
        artnet: Mutex<Vec<ArtnetConfig>>,
        nexts: Mutex<Vec<(Option<TrackSpec>, EndAction)>>,
        loads: Mutex<Vec<Load>>,
        edits: Mutex<Vec<Edit>>,
        osc: Mutex<Vec<(bool, bool, Vec<OscDestination>)>>,
        osc_events: Mutex<Vec<(String, Vec<OscEvent>)>>,
        /// Each with how many `set_osc` came before it.
        osc_states: Mutex<Vec<(usize, Option<Vec<u8>>)>>,
        inputs: Mutex<Inputs>,
        /// The open source, kept as the engine keeps it.
        held: Mutex<Option<Box<dyn TimecodeSource>>>,
        chases: Mutex<Vec<(ChaseConfig, ChaseMode)>>,
        tracks: Mutex<Vec<Vec<TrackSpec>>>,
        ltc_slots: Mutex<Vec<Vec<Option<LtcSlot>>>>,
        devices: Mutex<Vec<Chosen>>,
        loops: Mutex<Vec<Option<LoopRange>>>,
        cache_caps: Mutex<Vec<u64>>,
        cap_refused: Mutex<bool>,
        mixes: Mutex<Vec<(String, [SlotMix; 3])>>,
        track_rate: Mutex<Option<u32>>,
        /// A folder whose files named 0… `clear_cache` removes; one named f… makes it fail.
        clearing: Mutex<Option<PathBuf>>,
        midi: Mutex<Vec<String>>,
        listed: Mutex<Vec<Vec<String>>>,
    }

    impl Fake {
        fn call(&self, name: &str) {
            lock(&self.calls).push(name.into());
        }

        fn calls(&self) -> Vec<String> {
            lock(&self.calls).clone()
        }

        fn open(&self, name: &str, channels: u16) {
            let mut status = self.status();
            status.device = Some(OpenDevice {
                id: None,
                name: name.into(),
                channels,
                sample_rate: 48_000,
            });
            *lock(&self.status) = Some(status);
        }
    }

    impl EngineControl for Fake {
        fn devices(&self) -> Vec<DeviceInfo> {
            Vec::new()
        }
        fn midi_ports(&self) -> Vec<String> {
            lock(&self.midi).clone()
        }
        fn midi_ports_listed(&self, ports: Vec<String>) {
            lock(&self.listed).push(ports);
        }
        fn status(&self) -> EngineStatus {
            lock(&self.status).clone().unwrap_or(EngineStatus {
                device: None,
                problem: None,
                media_problem: None,
                cache_problem: None,
                mtc: OutputState::Off,
                artnet: OutputState::Off,
                virtual_midi: true,
                timecode_in: None,
                ltc_slots: Vec::new(),
                underruns: 0,
                preparing: None,
                music_slot: Default::default(),
                osc: Vec::new(),
                aux: Default::default(),
                files: Default::default(),
                next_file: None,
                output_delay_ms: 0,
            })
        }
        fn set_device(&self, device: Option<DeviceRef>) {
            self.call("set_device");
            lock(&self.devices).push(device.map(|device| (device.id, device.label)));
        }
        fn set_routing(&self, map: &[cuebo_engine::ChannelSource]) {
            self.call("set_routing");
            lock(&self.routings).push(map.to_vec());
        }
        fn set_levels(&self, _: Levels) {
            self.call("set_levels");
        }
        fn set_mtc(&self, _: MtcConfig) {
            self.call("set_mtc");
        }
        fn set_artnet(&self, config: ArtnetConfig) {
            self.call("set_artnet");
            lock(&self.artnet).push(config);
        }
        fn load(&self, seq: u64, track: Option<TrackSpec>, next: Option<(TrackSpec, EndAction)>) {
            lock(&self.loads).push((seq, track, next));
        }
        fn edit(
            &self,
            seq: u64,
            track: TrackSpec,
            next: Option<(TrackSpec, EndAction)>,
            resume: Option<Resume>,
        ) {
            lock(&self.edits).push((seq, track, next, resume));
        }
        fn play(&self, _: u64) {}
        fn pause(&self, _: u64) {}
        fn seek(&self, _: u64, _: i64) {}
        fn set_return_to_start(&self, _: u64, _: bool) {}
        fn set_next(&self, next: Option<TrackSpec>, end: EndAction) {
            lock(&self.nexts).push((next, end));
        }
        fn set_osc(&self, enabled: bool, muted: bool, destinations: Vec<OscDestination>) {
            lock(&self.osc).push((enabled, muted, destinations));
        }
        fn set_osc_events(&self, track_id: &str, events: Vec<OscEvent>) {
            lock(&self.osc_events).push((track_id.into(), events));
        }
        fn set_osc_state(&self, packet: Option<Vec<u8>>) {
            let before = lock(&self.osc).len();
            lock(&self.osc_states).push((before, packet));
        }
        fn set_timecode_in(&self, setup: Option<ChaseSetup>) {
            self.call("set_timecode_in");
            let (record, source) = match setup {
                Some((source, config, mode)) => {
                    (Some((source.problem(), config, mode)), Some(source))
                }
                None => (None, None),
            };
            lock(&self.inputs).push(record);
            *lock(&self.held) = source;
        }
        fn set_chase(&self, config: ChaseConfig, mode: ChaseMode) {
            self.call("set_chase");
            lock(&self.chases).push((config, mode));
        }
        fn close_timecode_in(&self) {
            self.call("close_timecode_in");
            *lock(&self.held) = None;
        }
        fn stop_chasing(&self) {
            self.call("stop_chasing");
        }
        fn set_tracks(&self, tracks: Vec<TrackSpec>) {
            lock(&self.tracks).push(tracks);
        }
        fn set_ltc_slots(&self, slots: Vec<Option<LtcSlot>>) {
            self.call("set_ltc_slots");
            lock(&self.ltc_slots).push(slots);
        }
        fn set_loop(&self, range: Option<LoopRange>) {
            lock(&self.loops).push(range);
        }
        fn take_levels(&self) -> Vec<SlotLevels> {
            vec![SlotLevels {
                slot: 2,
                live: false,
                peaks: vec![0.5],
            }]
        }
        fn clear_cache(&self) -> std::io::Result<u64> {
            self.call("clear_cache");
            let Some(dir) = lock(&self.clearing).clone() else {
                return Ok(4096);
            };
            let mut removed = 0;
            let mut stuck = false;
            for entry in std::fs::read_dir(&dir)? {
                let path = entry?.path();
                let name = path.file_name().unwrap().to_string_lossy().to_string();
                if !path.is_file() {
                    continue;
                }
                if name.starts_with('0') {
                    removed += std::fs::metadata(&path)?.len();
                    std::fs::remove_file(&path)?;
                }
                stuck |= name.starts_with('f');
            }
            if stuck {
                return Err(std::io::Error::other(
                    "1 file in the cache could not be removed",
                ));
            }
            Ok(removed)
        }
        fn set_slot_mix(&self, track_id: &str, mix: [SlotMix; 3]) {
            lock(&self.mixes).push((track_id.into(), mix));
        }
        fn track_rate(&self) -> Option<u32> {
            *lock(&self.track_rate)
        }
        fn set_cache_cap(&self, bytes: u64) -> std::io::Result<u64> {
            self.call("set_cache_cap");
            lock(&self.cache_caps).push(bytes);
            if *lock(&self.cap_refused) {
                return Err(std::io::Error::other("disk gone"));
            }
            Ok(0)
        }
    }

    fn osc_settings(destinations: serde_json::Value) -> Settings {
        let mut settings = Settings::default();
        settings.osc.send = true;
        settings.osc.destinations = serde_json::from_value(destinations).unwrap();
        settings
    }

    fn qlab_and_lights() -> Settings {
        osc_settings(json!([
            { "name": "QLab", "host": "10.0.0.2", "port": 53000 },
            { "name": "Lights", "host": "localhost", "port": 8001, "offsetMs": -40 },
        ]))
    }

    fn text(sample: i64, dest: usize, text: &str) -> OscEventText {
        OscEventText {
            sample,
            dest,
            text: text.into(),
        }
    }

    fn bytes(address: &str, args: Vec<cuebo_osc::Arg>) -> Vec<u8> {
        let mut out = Vec::new();
        let message = cuebo_osc::Message {
            address: address.into(),
            args,
        };
        cuebo_osc::encode(&message, &mut out).unwrap();
        out
    }

    #[test]
    fn the_destinations_go_to_the_engine_in_their_order() {
        let (host, fake) = host();
        host.apply_initial(qlab_and_lights());
        let osc = lock(&fake.osc).clone();
        assert_eq!(osc.len(), 1);
        let (enabled, muted, destinations) = &osc[0];
        assert!(*enabled && !*muted);
        assert_eq!(
            destinations,
            &[
                OscDestination {
                    target: "10.0.0.2:53000".parse().unwrap(),
                    interface: None,
                    offset_ms: 0,
                },
                OscDestination {
                    target: "127.0.0.1:8001".parse().unwrap(),
                    interface: None,
                    offset_ms: -40,
                },
            ]
        );
        // Saving the same settings again leaves what is being sent alone.
        host.apply_saved(&qlab_and_lights());
        assert_eq!(lock(&fake.osc).len(), 1);
    }

    fn loop_state(on: bool, start_seconds: f64, end_seconds: f64) -> LoopState {
        LoopState {
            on,
            start_seconds,
            end_seconds,
        }
    }

    #[test]
    fn the_loop_state_is_one_int_and_two_floats() {
        let packet = loop_state_packet(loop_state(true, 12.5, 30.0)).unwrap();
        let messages = cuebo_osc::decode(&packet).unwrap();
        let [message] = messages.as_slice() else {
            panic!("not one message");
        };
        assert_eq!(message.address, "/cuebo/abloop/state");
        assert_eq!(
            message.args,
            [
                cuebo_osc::Arg::Int(1),
                cuebo_osc::Arg::Float(12.5),
                cuebo_osc::Arg::Float(30.0)
            ]
        );
        let sent: LoopState =
            serde_json::from_value(json!({ "on": true, "startSeconds": 12.5, "endSeconds": 30 }))
                .unwrap();
        assert_eq!(sent, loop_state(true, 12.5, 30.0));
        for (start, end) in [(-1.0, 2.0), (0.0, f64::NAN), (f64::INFINITY, 1.0)] {
            assert!(loop_state_packet(loop_state(true, start, end)).is_err());
        }
    }

    #[test]
    fn the_loop_state_goes_to_the_engine_only_while_its_box_is_ticked() {
        let (host, fake) = host();
        host.apply_initial(qlab_and_lights());
        host.set_loop_state(loop_state(true, 1.0, 2.0)).unwrap();
        assert!(lock(&fake.osc_states).is_empty());
        let mut ticked = qlab_and_lights();
        ticked.osc.send_state = true;
        host.apply_saved(&ticked);
        let held = loop_state_packet(loop_state(true, 1.0, 2.0)).unwrap();
        let states = |fake: &Fake| -> Vec<Option<Vec<u8>>> {
            lock(&fake.osc_states)
                .iter()
                .map(|(_, packet)| packet.clone())
                .collect()
        };
        assert_eq!(states(&fake), [Some(held)]);
        host.set_loop_state(loop_state(false, 1.0, 2.0)).unwrap();
        // The same state again is not sent again.
        host.set_loop_state(loop_state(false, 1.0, 2.0)).unwrap();
        assert_eq!(states(&fake).len(), 2);
        host.apply_saved(&qlab_and_lights());
        assert_eq!(states(&fake).last(), Some(&None));
        host.set_loop_state(loop_state(true, 3.0, 4.0)).unwrap();
        assert_eq!(states(&fake).len(), 3);
    }

    #[test]
    fn unticking_the_loop_state_stops_it_before_new_destinations_open() {
        let (host, fake) = host();
        let mut ticked = qlab_and_lights();
        ticked.osc.send_state = true;
        host.apply_initial(ticked);
        host.set_loop_state(loop_state(true, 1.0, 2.0)).unwrap();
        let moved = osc_settings(json!([{ "name": "QLab", "host": "10.0.0.3", "port": 53000 }]));
        host.apply_saved(&moved);
        assert_eq!(lock(&fake.osc).len(), 2);
        assert_eq!(lock(&fake.osc_states).last(), Some(&(1, None)));
    }

    fn status(playing: bool, volume: u8, chasing: bool) -> OscStatus {
        OscStatus {
            playing,
            volume,
            chasing,
        }
    }

    #[test]
    fn the_status_is_three_messages_of_one_int() {
        let packets = status_packets(status(true, 128, false));
        let messages: Vec<_> = packets
            .iter()
            .map(|packet| cuebo_osc::decode(packet).unwrap().remove(0))
            .collect();
        let pairs: Vec<_> = messages
            .iter()
            .map(|m| (m.address.as_str(), m.args.clone()))
            .collect();
        use cuebo_osc::Arg::Int;
        assert_eq!(
            pairs,
            [
                ("/cuebo/volume/state", vec![Int(128)]),
                ("/cuebo/transport/state", vec![Int(1)]),
                ("/cuebo/chase/state", vec![Int(0)]),
            ]
        );
        let sent: OscStatus =
            serde_json::from_value(json!({ "playing": true, "volume": 255, "chasing": true }))
                .unwrap();
        assert_eq!(sent, status(true, 255, true));
        assert!(serde_json::from_value::<OscStatus>(
            json!({ "playing": true, "volume": 256, "chasing": true })
        )
        .is_err());
    }

    #[test]
    fn a_changed_status_message_goes_alone_and_the_set_goes_again_after_set_osc() {
        let (host, fake) = host();
        let states = |fake: &Fake| lock(&fake.osc_states).clone();
        host.apply_initial(qlab_and_lights());
        host.set_loop_state(loop_state(true, 1.0, 2.0)).unwrap();
        host.set_status(status(true, 128, false));
        assert!(states(&fake).is_empty());
        let mut ticked = qlab_and_lights();
        ticked.osc.send_state = true;
        host.apply_saved(&ticked);
        let opened = lock(&fake.osc).len();
        let loop_packet = loop_state_packet(loop_state(true, 1.0, 2.0)).unwrap();
        let [volume, transport, chase] = status_packets(status(true, 128, false));
        let set = |at: usize| {
            [&loop_packet, &volume, &transport, &chase].map(|packet| (at, Some(packet.clone())))
        };
        assert_eq!(states(&fake), set(opened));
        host.set_status(status(true, 128, false));
        assert_eq!(states(&fake).len(), 4);
        host.set_status(status(true, 130, false));
        let [louder, _, _] = status_packets(status(true, 130, false));
        assert_eq!(states(&fake)[4..], [(opened, Some(louder.clone()))]);
        let mut muted = ticked.clone();
        muted.osc.muted = true;
        host.apply_saved(&muted);
        host.set_status(status(false, 130, false));
        let [_, stopped, _] = status_packets(status(false, 130, false));
        assert_eq!(states(&fake)[5..], [(opened + 1, Some(stopped.clone()))]);
        host.apply_saved(&ticked);
        let unmuted = lock(&fake.osc).len();
        assert_eq!(unmuted, opened + 2);
        // Each after the engine was given the sockets again, the loop state among them.
        let again: Vec<_> = [&loop_packet, &louder, &stopped, &chase]
            .map(|packet| (unmuted, Some(packet.clone())))
            .into();
        assert_eq!(states(&fake)[6..], again);
        // Saving the same settings again sends nothing, nor does an offset, which opens nothing.
        host.apply_saved(&ticked);
        assert_eq!(states(&fake).len(), 10);
        let mut later = ticked.clone();
        later.osc.destinations[0].offset_ms = 25;
        host.apply_saved(&later);
        assert_eq!(states(&fake).len(), 10);
        // The same settings given again, as a retry of a failed destination is, send the set.
        host.set_osc_out(fake.as_ref(), osc_out_of(&later, &|_| None));
        assert_eq!(states(&fake).len(), 14);
    }

    fn heard(socket: &std::net::UdpSocket) -> Vec<cuebo_osc::Message> {
        let mut buffer = [0u8; 2048];
        let mut messages = Vec::new();
        while let Ok(length) = socket.recv(&mut buffer) {
            messages.extend(cuebo_osc::decode(&buffer[..length]).unwrap());
        }
        messages
    }

    fn addresses(messages: &[cuebo_osc::Message]) -> std::collections::BTreeSet<&str> {
        messages.iter().map(|m| m.address.as_str()).collect()
    }

    #[test]
    fn the_engine_sends_every_status_message_and_all_of_them_again_when_unmuted() {
        use std::time::Duration;
        let theirs = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        theirs
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let port = theirs.local_addr().unwrap().port();
        let loader: cuebo_engine::Loader = Arc::new(
            |_: &std::path::Path, _: &[u16], _: u32, _: &std::sync::atomic::AtomicBool| {
                unreachable!("no track")
            },
        );
        let engine: Arc<dyn EngineControl> =
            Arc::new(cuebo_engine::Engine::start_with(loader, |_| {}));
        let awake = Awake::new(Box::new(|| Err("not in tests".into())));
        let host = AudioHost::new(engine.clone(), awake);
        let mut settings =
            osc_settings(json!([{ "name": "Here", "host": "127.0.0.1", "port": port }]));
        settings.osc.send_state = true;
        let out = |settings: &Settings| osc_out_of(settings, &|_| None);
        host.set_osc_out(engine.as_ref(), out(&settings));
        host.set_loop_state(loop_state(true, 1.0, 2.0)).unwrap();
        host.set_status(status(true, 128, false));
        let all = std::collections::BTreeSet::from([
            "/cuebo/abloop/state",
            "/cuebo/chase/state",
            "/cuebo/transport/state",
            "/cuebo/volume/state",
        ]);
        // Four in a row, each sent as it came.
        assert_eq!(addresses(&heard(&theirs)), all);
        settings.osc.muted = true;
        host.set_osc_out(engine.as_ref(), out(&settings));
        host.set_status(status(false, 128, false));
        assert!(heard(&theirs).is_empty());
        settings.osc.muted = false;
        host.set_osc_out(engine.as_ref(), out(&settings));
        let again = heard(&theirs);
        assert_eq!(addresses(&again), all);
        let playing = again
            .iter()
            .rev()
            .find(|m| m.address == "/cuebo/transport/state")
            .unwrap();
        assert_eq!(playing.args, [cuebo_osc::Arg::Int(0)]);
    }

    #[test]
    fn osc_events_are_encoded_and_bad_cells_counted() {
        let (host, fake) = host();
        host.apply_initial(qlab_and_lights());
        let refused = host.set_osc_events(
            "t1",
            vec![
                text(100, 0, "/go 1"),
                text(200, 0, "[lights] /cue \"a b\""),
                text(300, 1, "/go 1,5"),
                text(400, 0, "[Sound] /go"),
                text(500, 7, "/go"),
                text(600, 0, ""),
            ],
        );
        assert_eq!(refused, 4);
        let events = lock(&fake.osc_events).clone();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, "t1");
        assert_eq!(
            events[0].1,
            [
                OscEvent {
                    sample: 100,
                    dest: 0,
                    bytes: bytes("/go", vec![cuebo_osc::Arg::Int(1)]),
                },
                OscEvent {
                    sample: 200,
                    dest: 1,
                    bytes: bytes("/cue", vec![cuebo_osc::Arg::Str("a b".into())]),
                },
            ]
        );
    }

    #[test]
    fn new_destinations_send_the_held_messages_again_with_their_places() {
        let (host, fake) = host();
        host.apply_initial(qlab_and_lights());
        host.set_osc_events("t1", vec![text(100, 1, "/go"), text(200, 0, "[QLab] /go")]);
        // Lights moved to the front.
        let swapped = osc_settings(json!([
            { "name": "Lights", "host": "localhost", "port": 8001 },
            { "name": "QLab", "host": "10.0.0.2", "port": 53000 },
        ]));
        host.apply_saved(&swapped);
        let events = lock(&fake.osc_events).clone();
        assert_eq!(events.len(), 2);
        let dests: Vec<u8> = events[1].1.iter().map(|event| event.dest).collect();
        assert_eq!(dests, [1, 1]);
    }

    #[test]
    fn a_destination_on_a_missing_interface_is_failed_and_the_others_keep_their_place() {
        let (host, fake) = host();
        let settings = osc_settings(json!([
            { "name": "Far", "host": "10.0.0.9", "port": 9000, "interface": "eth-gone" },
            { "name": "Near", "host": "127.0.0.1", "port": 9001 },
        ]));
        host.apply_initial(settings);
        let destinations = lock(&fake.osc)[0].2.clone();
        assert_eq!(destinations.len(), 1);
        assert_eq!(destinations[0].target, "127.0.0.1:9001".parse().unwrap());
        let refused = host.set_osc_events("t", vec![text(1, 0, "/far"), text(2, 1, "/near")]);
        assert_eq!(refused, 0);
        let events = lock(&fake.osc_events)[0].1.clone();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].dest, 0);
        *lock(&fake.status) = Some(EngineStatus {
            ltc_slots: Vec::new(),
            osc: vec![OscOutStatus {
                state: OscOutState::Sending,
                sent: 3,
                missed: 1,
            }],
            ..fake.status()
        });
        let out = host.status().osc.unwrap().out;
        let json = serde_json::to_value(&out).unwrap();
        assert_eq!(
            json,
            json!([
                { "name": "Far", "state": "failed", "sent": 0, "missed": 0 },
                { "name": "Near", "state": "sending", "sent": 3, "missed": 1 },
            ])
        );
    }

    #[test]
    fn osc_off_shows_each_destination_off() {
        let (host, fake) = host();
        let mut settings = qlab_and_lights();
        settings.osc.send = false;
        host.apply_initial(settings);
        assert!(!lock(&fake.osc)[0].0);
        *lock(&fake.status) = Some(EngineStatus {
            ltc_slots: Vec::new(),
            osc: vec![
                OscOutStatus {
                    state: OscOutState::Off,
                    sent: 0,
                    missed: 0,
                };
                2
            ],
            ..fake.status()
        });
        let out = host.status().osc.unwrap().out;
        assert!(out.iter().all(|one| one.state == "off"), "{out:?}");
    }

    #[test]
    fn levels_come_from_the_engine_and_none_once_it_stopped() {
        let (host, _) = host();
        let levels = host.take_levels();
        assert_eq!(levels.len(), 1);
        assert_eq!((levels[0].slot, levels[0].live), (2, false));
        assert_eq!(levels[0].peaks, [0.5]);
        host.shutdown();
        assert!(host.take_levels().is_empty());
    }

    #[test]
    fn the_cache_has_a_folder_of_its_own_and_the_cap_of_the_settings() {
        let mut settings = Settings::default();
        let stream = stream_config(Some(PathBuf::from("/data/cuebo")), &settings);
        assert_eq!(stream.cache_dir, PathBuf::from("/data/cuebo/pcm-cache"));
        assert_eq!(stream.cache_cap_bytes, 20 << 30);
        assert_eq!(
            stream,
            StreamConfig {
                cache_dir: PathBuf::from("/data/cuebo/pcm-cache"),
                ..StreamConfig::new(PathBuf::new())
            }
        );
        settings.audio_output.cache_cap_gb = 2.5;
        let stream = stream_config(Some(PathBuf::from("/data/cuebo")), &settings);
        assert_eq!(stream.cache_cap_bytes, 5 << 29);
        // Without a folder of its own the engine keeps every track in memory.
        assert_eq!(
            stream_config(None, &settings),
            StreamConfig::in_memory_only()
        );
    }

    #[test]
    fn clearing_the_cache_says_what_is_kept_and_what_went_when_some_would_not() {
        let (host, fake) = host();
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: usize| std::fs::write(dir.path().join(name), vec![0; bytes]);
        const OLD: &str = "0000000000000000.pcm";
        file("1111111111111111.pcm", 3000).unwrap();
        file(OLD, 5000).unwrap();
        // The next track's cache being made is kept; a file of someone else's is not the cache.
        file("2222222222222222.pcm.4242-0.tmp", 700).unwrap();
        file("notes.txt", 100_000).unwrap();
        std::fs::create_dir(dir.path().join("0000000000000001.pcm")).unwrap();
        host.set_cache_dir(dir.path().to_path_buf());
        *lock(&fake.clearing) = Some(dir.path().to_path_buf());
        let cleared = host.clear_cache().unwrap();
        assert_eq!(
            cleared,
            CacheCleared {
                removed_bytes: 5000,
                kept_bytes: 3700,
                failed: None,
            }
        );
        assert_eq!(
            serde_json::to_value(&cleared).unwrap(),
            json!({ "removedBytes": 5000, "keptBytes": 3700, "failed": null })
        );

        // The engine gives no count when a file stays: the folder says what went.
        file(OLD, 4000).unwrap();
        file("ffffffffffffffff.pcm", 2000).unwrap();
        assert_eq!(
            host.clear_cache().unwrap(),
            CacheCleared {
                removed_bytes: 4000,
                kept_bytes: 5700,
                failed: Some("1 file in the cache could not be removed".into()),
            }
        );
    }

    #[test]
    fn the_cache_is_cleared_by_the_engine_and_not_once_it_is_gone() {
        let (host, fake) = host();
        assert_eq!(
            host.clear_cache().unwrap(),
            CacheCleared {
                removed_bytes: 4096,
                kept_bytes: 0,
                failed: None,
            }
        );
        assert!(fake.calls().contains(&"clear_cache".to_string()));
        host.shutdown();
        assert!(host.clear_cache().is_err());
    }

    fn host() -> (AudioHost, Arc<Fake>) {
        let fake = Arc::new(Fake::default());
        let awake = Awake::new(Box::new(|| Err("not in tests".into())));
        (AudioHost::new(fake.clone(), awake), fake)
    }

    #[test]
    fn playing_keeps_the_machine_awake_off_the_engine_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let awake = Awake::new(Box::new(move || {
            // A desktop bus can take this long to answer.
            std::thread::sleep(std::time::Duration::from_millis(300));
            count.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(()) as Box<dyn std::any::Any + Send>)
        }));
        let host = AudioHost::new(Arc::new(Fake::default()), awake);
        let state = |status| {
            EngineEvent::Transport(TransportState {
                seq: 1,
                status,
                track_id: None,
                position_samples: 0,
                sample_rate: 48_000,
                driver: cuebo_engine::Driver::App,
                loop_range: None,
                heard_at_unix_ms: None,
                play_pending: false,
            })
        };
        let began = std::time::Instant::now();
        for _ in 0..20 {
            host.on_event(&state(Status::Playing));
        }
        host.on_event(&state(Status::Paused));
        host.on_event(&state(Status::Playing));
        assert!(began.elapsed() < std::time::Duration::from_millis(100));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while asked.load(Ordering::SeqCst) < 2 && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn transport_event_has_the_contract_shape() {
        let state = TransportState {
            seq: 3,
            status: Status::Playing,
            track_id: Some("t1".into()),
            position_samples: 4800,
            sample_rate: 48_000,
            driver: cuebo_engine::Driver::App,
            loop_range: None,
            heard_at_unix_ms: Some(1_765_000_000_123.5),
            play_pending: false,
        };
        assert_eq!(
            serde_json::to_value(transport_payload(&state)).unwrap(),
            json!({"seq": 3, "status": "playing", "trackId": "t1", "positionSamples": 4800, "sampleRate": 48000, "driver": "app", "loop": null, "heardAtMs": 1_765_000_000_123.5, "playPending": false})
        );
        let looping = TransportState {
            loop_range: Some((72_000, 192_000)),
            ..state.clone()
        };
        assert_eq!(
            serde_json::to_value(transport_payload(&looping)).unwrap()["loop"],
            json!({ "startSeconds": 1.5, "endSeconds": 4.0 })
        );
        let stopped = TransportState {
            status: Status::Stopped,
            heard_at_unix_ms: None,
            play_pending: false,
            ..state.clone()
        };
        assert_eq!(
            serde_json::to_value(transport_payload(&stopped)).unwrap()["heardAtMs"],
            json!(null)
        );
        let waiting = TransportState {
            status: Status::Stopped,
            heard_at_unix_ms: None,
            play_pending: true,
            ..state.clone()
        };
        assert_eq!(
            serde_json::to_value(transport_payload(&waiting)).unwrap()["playPending"],
            json!(true)
        );
        let chasing = TransportState {
            driver: Driver::Chase,
            ..state
        };
        assert_eq!(
            serde_json::to_value(transport_payload(&chasing)).unwrap()["driver"],
            json!("chase")
        );
    }

    fn input_status(state: ChaseState, timecode: Option<u64>, problem: Option<InProblem>) -> Value {
        let status = TimecodeInStatus {
            state,
            timecode,
            problem,
            device: None,
        };
        serde_json::to_value(timecode_in_payload(Some(&status))).unwrap()
    }

    #[test]
    fn the_open_ltc_input_is_named() {
        let status = TimecodeInStatus {
            state: ChaseState::NoSignal,
            timecode: None,
            problem: None,
            device: Some("USB Audio".into()),
        };
        let value = serde_json::to_value(timecode_in_payload(Some(&status))).unwrap();
        assert_eq!(value["device"], json!("USB Audio"));
    }

    #[test]
    fn the_timecode_in_status_has_the_contract_shape() {
        assert_eq!(
            serde_json::to_value(timecode_in_payload(None)).unwrap(),
            json!({"state": "off", "rate": null, "timecode": null, "problem": null, "otherTrackId": null, "device": null})
        );
        let hour = |rate| {
            Timecode::parse("01:00:00:00", rate)
                .unwrap()
                .to_frame_number(rate)
                .unwrap()
        };
        assert_eq!(
            input_status(
                ChaseState::Locked {
                    rate: FrameRate::F25
                },
                Some(hour(FrameRate::F25) + 3),
                None
            ),
            json!({"state": "locked", "rate": "25", "timecode": "01:00:00:03", "problem": null, "otherTrackId": null, "device": null})
        );
        let df = FrameRate::F2997Df;
        assert_eq!(
            input_status(
                ChaseState::Freewheel { rate: df },
                Some(hour(df) + 5),
                Some(InProblem::OtherTrack {
                    track_id: "t2".into()
                })
            ),
            json!({"state": "freewheel", "rate": "29.97", "timecode": "01:00:00;05", "problem": "otherTrack", "otherTrackId": "t2", "device": null})
        );
        let stopped = input_status(
            ChaseState::Stopped {
                rate: FrameRate::F30,
                frame: 9,
            },
            Some(9),
            Some(InProblem::RateMismatch),
        );
        assert_eq!(stopped["state"], json!("stopped"));
        assert_eq!(stopped["timecode"], json!("00:00:00:09"));
        assert_eq!(stopped["problem"], json!("rateMismatch"));
        for (state, label) in [
            (ChaseState::NoSignal, "noSignal"),
            (ChaseState::Locking, "locking"),
        ] {
            let value = input_status(state, Some(100), Some(InProblem::InputDevice));
            assert_eq!(value["state"], json!(label));
            assert_eq!(value["rate"], json!(null));
            assert_eq!(value["timecode"], json!(null));
            assert_eq!(value["problem"], json!("inputDevice"));
        }
        let busy = input_status(ChaseState::NoSignal, None, Some(InProblem::PortInUse));
        assert_eq!(busy["problem"], json!("portInUse"));
    }

    #[test]
    fn status_event_has_the_contract_shape() {
        let status = EngineStatus {
            device: None,
            problem: Some(Problem::NoDevice),
            media_problem: None,
            cache_problem: None,
            mtc: OutputState::Off,
            artnet: OutputState::Failed("no route".into()),
            virtual_midi: true,
            timecode_in: None,
            ltc_slots: Vec::new(),
            underruns: 0,
            preparing: None,
            music_slot: Default::default(),
            osc: Vec::new(),
            aux: Default::default(),
            files: Default::default(),
            next_file: None,
            output_delay_ms: 0,
        };
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["device"], json!(null));
        assert_eq!(value["problem"]["code"], json!("noDevice"));
        assert!(value["problem"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty()));
        assert_eq!(value["mtc"], json!({"state": "off", "message": null}));
        assert_eq!(
            value["artnet"],
            json!({"state": "failed", "message": "no route"})
        );
        assert_eq!(value["virtualMidi"], json!(true));
        assert_eq!(value["timecodeIn"]["state"], json!("off"));
        assert_eq!(value["underruns"], json!(0));
        assert_eq!(value["preparing"], json!(null));
        let caching = EngineStatus {
            underruns: 3,
            preparing: Some(Preparing {
                track_id: "t1".into(),
                progress: 0.25,
            }),
            ..status.clone()
        };
        let value = serde_json::to_value(status_payload(&caching)).unwrap();
        assert_eq!(value["underruns"], json!(3));
        assert_eq!(
            value["preparing"],
            json!({"trackId": "t1", "progress": 0.25})
        );
        let open = EngineStatus {
            device: Some(OpenDevice {
                id: None,
                name: "Speakers".into(),
                channels: 2,
                sample_rate: 44_100,
            }),
            problem: None,
            mtc: OutputState::Running,
            ..status
        };
        let value = serde_json::to_value(status_payload(&open)).unwrap();
        assert_eq!(
            value["device"],
            json!({"name": "Speakers", "channels": 2, "sampleRate": 44100})
        );
        assert_eq!(value["problem"], json!(null));
        assert_eq!(value["mtc"], json!({"state": "running", "message": null}));
    }

    #[test]
    fn problems_map_to_their_codes() {
        let code = |problem: Problem| {
            let status = EngineStatus {
                device: None,
                problem: Some(problem),
                media_problem: None,
                cache_problem: None,
                mtc: OutputState::Off,
                artnet: OutputState::Off,
                virtual_midi: false,
                timecode_in: None,
                ltc_slots: Vec::new(),
                underruns: 0,
                preparing: None,
                osc: Vec::new(),
                music_slot: Default::default(),
                aux: Default::default(),
                files: Default::default(),
                next_file: None,
                output_delay_ms: 0,
            };
            let problem = status_payload(&status).problem.unwrap();
            (problem.code, problem.message)
        };
        assert_eq!(code(Problem::NoDevice).0, "noDevice");
        assert_eq!(
            code(Problem::DeviceOpen("busy".into())),
            ("deviceOpen", "busy".into())
        );
        assert_eq!(
            code(Problem::DeviceLost("unplugged".into())),
            ("deviceLost", "unplugged".into())
        );
        assert_eq!(
            code(Problem::Media(MediaProblem::plain("bad"))),
            ("media", "bad".into())
        );
    }

    #[test]
    fn a_media_problem_is_sent_beside_a_device_problem() {
        let mut status = Fake::default().status();
        status.problem = Some(Problem::DeviceOpen("not here".into()));
        status.media_problem = Some(Problem::Media(MediaProblem::plain("bad")));
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["problem"]["code"], json!("deviceOpen"));
        assert_eq!(value["mediaProblem"]["code"], json!("media"));
        assert_eq!(value["mediaProblem"]["message"], json!("bad"));
        status.media_problem = None;
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["mediaProblem"], json!(null));
    }

    #[test]
    fn a_cache_problem_is_sent_beside_another_problem() {
        let mut status = Fake::default().status();
        status.problem = Some(Problem::Media(MediaProblem::plain("bad")));
        status.cache_problem = Some(Problem::Cache("could not remove".into()));
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["problem"]["code"], json!("media"));
        assert_eq!(value["cacheProblem"]["code"], json!("cache"));
        assert_eq!(value["cacheProblem"]["message"], json!("could not remove"));
        status.cache_problem = None;
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["cacheProblem"], json!(null));
    }

    #[test]
    fn a_media_problem_carries_its_reason_and_limit() {
        let mut status = Fake::default().status();
        let problem = |status: &EngineStatus| {
            serde_json::to_value(status_payload(status)).unwrap()["problem"].clone()
        };
        status.problem = Some(Problem::Media(MediaProblem {
            message: "longer than 4 hours".into(),
            reason: Some(MediaReason::TooLong),
            limit_seconds: Some(14_400),
        }));
        assert_eq!(
            problem(&status),
            json!({
                "code": "media",
                "message": "longer than 4 hours",
                "reason": "tooLong",
                "limitSeconds": 14_400
            })
        );
        status.problem = Some(Problem::Media(MediaProblem {
            message: "not enough disk space for the cache".into(),
            reason: Some(MediaReason::DiskFull),
            limit_seconds: None,
        }));
        assert_eq!(
            problem(&status),
            json!({
                "code": "media",
                "message": "not enough disk space for the cache",
                "reason": "diskFull"
            })
        );
        status.problem = Some(Problem::Media(MediaProblem::plain("bad")));
        assert_eq!(
            problem(&status),
            json!({ "code": "media", "message": "bad" })
        );
        status.problem = Some(Problem::DeviceLost("unplugged".into()));
        assert_eq!(
            problem(&status),
            json!({ "code": "deviceLost", "message": "unplugged" })
        );
    }

    fn union_in_port(name: &str) -> Vec<String> {
        let port = include_str!("../../src/backend/port.ts");
        let head = format!("export type {name} =");
        let start = port.find(&head).unwrap_or_else(|| panic!("{head}")) + head.len();
        let end = start + port[start..].find(';').unwrap();
        port[start..end]
            .split('|')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(String::from)
            .collect()
    }

    #[test]
    fn media_reasons_and_aux_failures_are_those_of_the_interface() {
        let reasons: Vec<String> = [
            MediaReason::NoAudio,
            MediaReason::DiskFull,
            MediaReason::TooLong,
            MediaReason::NoLength,
            MediaReason::CacheRead,
            MediaReason::CacheTooLarge,
            MediaReason::CacheWrite,
        ]
        .into_iter()
        .map(|reason| {
            serde_json::to_value(MediaReasonPayload::from(reason))
                .unwrap()
                .to_string()
        })
        .collect();
        assert_eq!(union_in_port("MediaReason"), reasons);
        let failures: Vec<String> = [
            AuxFailure::NoAudio,
            AuxFailure::Unreadable,
            AuxFailure::Damaged,
            AuxFailure::DiskFull,
            AuxFailure::TooLong,
            AuxFailure::NotStarted,
        ]
        .into_iter()
        .map(|failure| {
            serde_json::to_value(AuxPayload::from(&AuxState::Failed(failure))).unwrap()["reason"]
                .to_string()
        })
        .collect();
        assert_eq!(union_in_port("AuxFailure"), failures);
    }

    fn track(frame_rate: &str, media_path: Option<&str>) -> EngineTrack {
        EngineTrack {
            id: "t1".into(),
            media_path: media_path.map(str::to_string),
            sample_rate: 44_100,
            frames: 441_000,
            pre_roll_samples: 88_200,
            frame_rate: frame_rate.into(),
            offset_frames: 108_000,
            ltc_channels: vec![],
            main_gain_db: 0.0,
            aux: [None, None],
        }
    }

    #[test]
    fn engine_track_converts_to_a_track_spec() {
        let spec = track_spec(track("29.97", Some("/music/a.wav"))).unwrap();
        assert_eq!(
            spec,
            TrackSpec {
                id: "t1".into(),
                media: Some(PathBuf::from("/music/a.wav")),
                sample_rate: 44_100,
                frames: 441_000,
                pre_roll_samples: 88_200,
                rate: FrameRate::F2997Df,
                offset_frames: 108_000,
                ltc_channels: vec![],
                main_gain_db: 0.0,
                aux: [None, None],
            }
        );
        for (text, rate) in [
            ("24", FrameRate::F24),
            ("25", FrameRate::F25),
            ("30", FrameRate::F30),
        ] {
            assert_eq!(track_spec(track(text, None)).unwrap().rate, rate);
        }
        assert_eq!(track_spec(track("30", None)).unwrap().media, None);
        assert_eq!(track_spec(track("30", Some(""))).unwrap().media, None);
        assert_eq!(track_spec(track("29.97df", Some("a.wav"))), None);
        let parsed: EngineTrack = serde_json::from_value(json!({
            "id": "t1", "mediaPath": null, "sampleRate": 48000, "frames": 0,
            "preRollSamples": 0, "frameRate": "25", "offsetFrames": 0
        }))
        .unwrap();
        assert_eq!(parsed.media_path, None);
    }

    fn aux(path: &str, offset_seconds: f64, gain_db: f64, muted: bool) -> EngineAux {
        EngineAux {
            path: path.into(),
            mix: SlotMixPayload {
                offset_seconds,
                gain_db,
                muted,
            },
        }
    }

    #[test]
    fn engine_track_converts_aux() {
        let mut track = track("25", Some("/music/a.wav"));
        track.sample_rate = 48_000;
        track.main_gain_db = -6.0;
        track.aux = [
            Some(aux("/video/a.mp4", 0.5, -3.0, false)),
            Some(aux("/music/b.wav", -0.25, -60.0, true)),
        ];
        let spec = track_spec(track.clone()).unwrap();
        assert_eq!(spec.main_gain_db, -6.0);
        assert_eq!(
            spec.aux,
            [
                Some(AuxSpec {
                    path: PathBuf::from("/video/a.mp4"),
                    mix: SlotMix {
                        offset_samples: 24_000,
                        gain_db: -3.0,
                        muted: false,
                    },
                }),
                Some(AuxSpec {
                    path: PathBuf::from("/music/b.wav"),
                    mix: SlotMix {
                        offset_samples: -12_000,
                        gain_db: -60.0,
                        muted: true,
                    },
                }),
            ]
        );
        // Samples of the track, not of the device it plays on.
        track.sample_rate = 44_100;
        let at_44 = track_spec(track.clone()).unwrap();
        assert_eq!(at_44.aux[0].as_ref().unwrap().mix.offset_samples, 22_050);
        track.aux = [Some(aux("", 1.0, 0.0, false)), None];
        assert_eq!(track_spec(track.clone()).unwrap().aux, [None, None]);
        track.aux = [Some(aux("/a.mp4", f64::NAN, f64::INFINITY, false)), None];
        track.main_gain_db = -90.0;
        let odd = track_spec(track).unwrap();
        assert_eq!(odd.main_gain_db, -60.0);
        let mix = odd.aux[0].as_ref().unwrap().mix;
        assert_eq!((mix.offset_samples, mix.gain_db), (0, 0.0));
        let parsed: EngineTrack = serde_json::from_value(json!({
            "id": "t1", "mediaPath": "/a.wav", "sampleRate": 48000, "frames": 0,
            "preRollSamples": 0, "frameRate": "25", "offsetFrames": 0, "mainGainDb": -1.5,
            "aux": [null, { "path": "/v.mov", "offsetSeconds": 2, "gainDb": -3, "muted": true }]
        }))
        .unwrap();
        assert_eq!(parsed.main_gain_db, -1.5);
        assert_eq!(parsed.aux, [None, Some(aux("/v.mov", 2.0, -3.0, true))]);
    }

    #[test]
    fn set_slot_mix_reaches_engine() {
        let (host, fake) = host();
        let mix = [
            SlotMixPayload {
                offset_seconds: 3.0,
                gain_db: -2.0,
                muted: true,
            },
            SlotMixPayload {
                offset_seconds: 0.5,
                gain_db: 0.0,
                muted: false,
            },
            SlotMixPayload {
                offset_seconds: -0.25,
                gain_db: -12.5,
                muted: true,
            },
        ];
        // Nothing loaded: nothing to mix.
        set_slot_mix(&host, "t", mix);
        assert!(lock(&fake.mixes).is_empty());
        *lock(&fake.track_rate) = Some(48_000);
        set_slot_mix(&host, "t", mix);
        let slot = |offset_samples, gain_db, muted| SlotMix {
            offset_samples,
            gain_db,
            muted,
        };
        assert_eq!(
            *lock(&fake.mixes),
            [(
                "t".to_string(),
                [
                    slot(144_000, -2.0, true),
                    slot(24_000, 0.0, false),
                    slot(-12_000, -12.5, true)
                ]
            )]
        );
    }

    #[test]
    fn status_carries_aux_state() {
        let mut status = Fake::default().status();
        status.aux = [
            AuxState::Preparing { progress: 0.5 },
            AuxState::Failed(AuxFailure::NoAudio),
        ];
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(
            value["aux"],
            json!([
                { "state": "preparing", "progress": 0.5 },
                { "state": "failed", "reason": "noAudio" }
            ])
        );
        for (reason, name) in [
            (AuxFailure::Unreadable, "unreadable"),
            (AuxFailure::Damaged, "damaged"),
            (AuxFailure::DiskFull, "diskFull"),
            (AuxFailure::TooLong, "tooLong"),
            (AuxFailure::NotStarted, "notStarted"),
        ] {
            status.aux[0] = AuxState::Failed(reason);
            let value = serde_json::to_value(status_payload(&status)).unwrap();
            assert_eq!(
                value["aux"][0],
                json!({ "state": "failed", "reason": name })
            );
        }
        status.aux = [AuxState::Empty, AuxState::Ready];
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(
            value["aux"],
            json!([{ "state": "empty" }, { "state": "ready" }])
        );
    }

    #[test]
    fn status_says_which_version_of_each_file_was_read() {
        let file = |path: &str| ReadFile {
            path: path.into(),
            stamp: FileStamp {
                size: 12,
                modified_ns: 1_766_550_000_123_456_789,
            },
        };
        let mut status = Fake::default().status();
        status.files = [Some(file("/a.wav")), None, None];
        status.next_file = Some(file("/b.wav"));
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        let stamp = "12@1766550000123456789";
        assert_eq!(
            value["files"],
            json!([{ "path": "/a.wav", "stamp": stamp }, null, null])
        );
        assert_eq!(
            value["nextFile"],
            json!({ "path": "/b.wav", "stamp": stamp })
        );
    }

    #[test]
    fn end_action_reads_the_three_names() {
        for (name, action) in [
            ("stop", EndAction::Stop),
            ("playNext", EndAction::PlayNext),
            ("advance", EndAction::Advance),
        ] {
            let payload: EndActionPayload = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(EndAction::from(payload), action);
        }
    }

    #[test]
    fn an_unknown_end_action_is_refused() {
        for name in ["loop", "PlayNext", "play_next", ""] {
            assert!(serde_json::from_value::<EndActionPayload>(json!(name)).is_err());
        }
    }

    #[test]
    fn set_next_reaches_the_engine() {
        let (host, fake) = host();
        set_next(
            &host,
            Some(track("30", Some("/music/b.wav"))),
            EndActionPayload::PlayNext,
        );
        set_next(&host, None, EndActionPayload::Stop);
        let nexts = lock(&fake.nexts).clone();
        assert_eq!(
            nexts,
            vec![
                (
                    track_spec(track("30", Some("/music/b.wav"))),
                    EndAction::PlayNext
                ),
                (None, EndAction::Stop),
            ]
        );
    }

    #[test]
    fn a_load_carries_its_next_track_to_the_engine() {
        let (host, fake) = host();
        let next = EngineTrack {
            id: "b".into(),
            ..track("30", Some("/music/b.wav"))
        };
        load(
            &host,
            1,
            Some(track("30", Some("/music/a.wav"))),
            Some(next.clone()),
            Some(EndActionPayload::Advance),
        );
        load(
            &host,
            2,
            Some(track("30", Some("/music/a.wav"))),
            None,
            None,
        );
        // A next track with no end action is none.
        load(
            &host,
            3,
            Some(track("30", Some("/music/a.wav"))),
            Some(next.clone()),
            None,
        );
        assert_eq!(
            lock(&fake.loads).clone(),
            vec![
                (
                    1,
                    track_spec(track("30", Some("/music/a.wav"))),
                    Some((track_spec(next).unwrap(), EndAction::Advance)),
                ),
                (2, track_spec(track("30", Some("/music/a.wav"))), None),
                (3, track_spec(track("30", Some("/music/a.wav"))), None),
            ]
        );
    }

    #[test]
    fn an_edit_reaches_the_engine_as_one_not_as_a_load() {
        let (host, fake) = host();
        let a = track("30", Some("/music/a.wav"));
        let b = track("30", Some("/music/b.wav"));
        let resume: ResumePayload =
            serde_json::from_str(r#"{ "positionSamples": 480, "play": true }"#).unwrap();
        let next = Some(EndActionPayload::PlayNext);
        edit(&host, 1, a.clone(), None, None, None);
        edit(&host, 3, a.clone(), Some(b.clone()), next, Some(resume));
        let (a, b) = (track_spec(a).unwrap(), track_spec(b).unwrap());
        let resume = Resume {
            position_samples: 480,
            play: true,
        };
        assert_eq!(
            lock(&fake.edits).clone(),
            [
                (1, a.clone(), None, None),
                (3, a, Some((b, EndAction::PlayNext)), Some(resume)),
            ]
        );
        assert!(lock(&fake.loads).is_empty());
        // A frame rate the engine does not know is no track, as in a load.
        edit(
            &host,
            4,
            track("31", Some("/music/a.wav")),
            None,
            None,
            None,
        );
        assert_eq!(lock(&fake.loads).clone(), [(4, None, None)]);
    }

    fn device(name: &str, channels: u16) -> OpenDevice {
        OpenDevice {
            id: None,
            name: name.into(),
            channels,
            sample_rate: 48_000,
        }
    }

    #[test]
    fn routing_comes_from_the_device_entry_or_the_default() {
        use cuebo_engine::ChannelSource as Engine;
        let mut routes = BTreeMap::new();
        routes.insert(
            "Desk".to_string(),
            vec![Route::Mono, Route::Mute, Route::Ltc],
        );
        assert_eq!(
            routing_for(&routes, &device("Desk", 4), None),
            [Engine::Mono, Engine::Mute, Engine::Ltc]
        );
        assert_eq!(
            routing_for(&routes, &device("Speakers", 4), None),
            cuebo_engine::default_routing(4)
        );
        assert_eq!(
            routing_for(&routes, &device("Desk (2)", 4), Some("Desk")),
            [Engine::Mono, Engine::Mute, Engine::Ltc]
        );
    }

    #[test]
    fn routing_follows_the_open_device() {
        let (host, fake) = host();
        let mut settings = Settings::default();
        settings
            .audio_output
            .routes
            .insert("Desk".into(), vec![Route::Ltc, Route::Left]);
        apply(&host, None, &settings);
        let status = |name: &str| {
            EngineEvent::Status(EngineStatus {
                device: Some(device(name, 2)),
                ..fake.status()
            })
        };
        let before = lock(&fake.routings).len();
        host.on_event(&status("Desk"));
        host.on_event(&status("Desk"));
        host.on_event(&status("Speakers"));
        let routings = lock(&fake.routings)[before..].to_vec();
        use cuebo_engine::ChannelSource as Engine;
        assert_eq!(
            routings,
            [
                vec![Engine::Ltc, Engine::Left],
                cuebo_engine::default_routing(2)
            ]
        );
    }

    #[test]
    fn levels_come_from_both_sections() {
        let mut settings = Settings::default();
        settings.audio_output.volume_db = -60.0;
        settings.timecode.ltc.level_db = -12.0;
        settings.timecode.ltc.muted = true;
        assert_eq!(
            levels_of(&settings),
            Levels {
                volume_db: -60.0,
                ltc_level_db: -12.0,
                ltc_muted: true,
            }
        );
    }

    #[test]
    fn everything_is_applied_at_start() {
        let (host, fake) = host();
        fake.open("Desk", 2);
        apply(&host, None, &Settings::default());
        let mut calls = fake.calls();
        calls.sort();
        assert_eq!(
            calls,
            [
                "set_artnet",
                "set_device",
                "set_levels",
                "set_ltc_slots",
                "set_mtc",
                "set_routing",
                "set_timecode_in"
            ]
        );
    }

    fn ltc_slot(device: &str, delay_ms: i32) -> settings::LtcSlotSetting {
        settings::LtcSlotSetting {
            enabled: true,
            device: Some(device.into()),
            device_id: None,
            delay_ms,
            music: false,
        }
    }

    #[test]
    fn a_slot_plays_only_the_channels_routed_to_ltc_on_its_device() {
        use cuebo_engine::ChannelSource::{Ltc, Mute};
        let mut settings = Settings::default();
        settings.audio_output.routes.insert(
            "Desk".into(),
            vec![Route::Left, Route::Ltc, Route::Mono, Route::Ltc],
        );
        settings.audio_output.ltc_slots = vec![ltc_slot("Desk", -20), ltc_slot("Spare", 7)];
        assert_eq!(
            ltc_slots_of(&settings),
            vec![
                Some(LtcSlot {
                    device: "Desk".into(),
                    device_id: None,
                    routes: vec![Mute, Ltc, Mute, Ltc],
                    delay_ms: -20,
                    music: false,
                }),
                Some(LtcSlot {
                    device: "Spare".into(),
                    device_id: None,
                    routes: Vec::new(),
                    delay_ms: 7,
                    music: false,
                }),
            ]
        );
        settings.audio_output.ltc_slots[0].enabled = false;
        settings.audio_output.ltc_slots[1].device = None;
        assert_eq!(ltc_slots_of(&settings), vec![None, None]);
    }

    #[test]
    fn a_slot_that_plays_music_gets_its_routes_whole() {
        use cuebo_engine::ChannelSource::{Left, Ltc, Mono};
        let mut settings = Settings::default();
        settings.audio_output.routes.insert(
            "Desk".into(),
            vec![Route::Left, Route::Ltc, Route::Mono, Route::Ltc],
        );
        settings.audio_output.ltc_slots = vec![
            settings::LtcSlotSetting {
                music: true,
                ..ltc_slot("Desk", 0)
            },
            ltc_slot("Spare", 0),
        ];
        let slots = ltc_slots_of(&settings);
        let desk = slots[0].as_ref().unwrap();
        assert!(desk.music);
        assert_eq!(desk.routes, vec![Left, Ltc, Mono, Ltc]);
        assert!(!slots[1].as_ref().unwrap().music);
    }

    #[test]
    fn a_change_of_slots_leaves_the_music_device_alone() {
        use cuebo_engine::ChannelSource::{Ltc, Mute};
        let (host, fake) = host();
        fake.open("Speakers", 2);
        let settings = Settings::default();
        apply(&host, None, &settings);
        assert_eq!(lock(&fake.ltc_slots).clone(), [vec![None, None]]);
        let start = fake.calls().len();
        let mut with_slot = settings.clone();
        with_slot.audio_output.ltc_slots[0] = ltc_slot("Desk", 0);
        with_slot
            .audio_output
            .routes
            .insert("Desk".into(), vec![Route::Mute, Route::Ltc]);
        apply(&host, Some(&settings), &with_slot);
        assert_eq!(fake.calls()[start..], ["set_ltc_slots"]);
        assert_eq!(
            lock(&fake.ltc_slots).last().unwrap()[0]
                .as_ref()
                .map(|slot| slot.routes.clone()),
            Some(vec![Mute, Ltc])
        );
        let start = fake.calls().len();
        apply(&host, Some(&with_slot), &with_slot);
        assert_eq!(fake.calls()[start..], [] as [String; 0]);
    }

    #[test]
    fn turning_a_slots_music_on_sends_the_slots_again() {
        let (host, fake) = host();
        fake.open("Speakers", 2);
        let mut settings = Settings::default();
        settings.audio_output.ltc_slots[0] = ltc_slot("Desk", 0);
        apply(&host, None, &settings);
        let start = fake.calls().len();
        let mut with_music = settings.clone();
        with_music.audio_output.ltc_slots[0].music = true;
        apply(&host, Some(&settings), &with_music);
        assert_eq!(fake.calls()[start..], ["set_ltc_slots"]);
        assert!(lock(&fake.ltc_slots).last().unwrap()[0]
            .as_ref()
            .is_some_and(|slot| slot.music));
    }

    fn on_device(label: &str, id: Option<&str>) -> Settings {
        let mut settings = Settings::default();
        settings.audio_output.device = Some(label.into());
        settings.audio_output.device_id = id.map(Into::into);
        settings
    }

    fn opened(label: &str, id: &str) -> OpenDevice {
        OpenDevice {
            id: Some(id.into()),
            name: label.into(),
            channels: 2,
            sample_rate: 48_000,
        }
    }

    fn engine_calls(fake: &Fake, start: usize) -> Vec<String> {
        fake.calls()[start..]
            .iter()
            .filter(|call| *call == "set_device" || *call == "set_ltc_slots")
            .cloned()
            .collect()
    }

    #[test]
    fn the_saved_id_goes_to_the_engine_with_the_label() {
        let (host, fake) = host();
        let mut settings = on_device("USB (id1)", Some("fake:id1"));
        settings.audio_output.ltc_slots[0] = settings::LtcSlotSetting {
            device_id: Some("fake:id2".into()),
            ..ltc_slot("USB (id2)", 0)
        };
        apply(&host, None, &settings);
        assert_eq!(
            lock(&fake.devices).clone(),
            [Some((
                Some("fake:id1".to_string()),
                "USB (id1)".to_string()
            ))]
        );
        assert_eq!(
            lock(&fake.ltc_slots).last().unwrap()[0]
                .as_ref()
                .map(|slot| slot.device_id.clone()),
            Some(Some("fake:id2".to_string()))
        );
    }

    #[test]
    fn an_id_added_under_the_same_label_changes_nothing_in_the_engine() {
        let (host, fake) = host();
        let mut before = on_device("USB (id1)", None);
        before.audio_output.ltc_slots[0] = ltc_slot("USB (id2)", 0);
        apply(&host, None, &before);
        let mut after = before.clone();
        after.audio_output.device_id = Some("fake:id1".into());
        after.audio_output.ltc_slots[0].device_id = Some("fake:id2".into());
        let start = fake.calls().len();
        apply(&host, Some(&before), &after);
        assert_eq!(engine_calls(&fake, start), [] as [String; 0]);
    }

    #[test]
    fn another_id_under_the_same_label_is_opened_again() {
        let (host, fake) = host();
        let mut before = on_device("USB", Some("fake:id1"));
        before.audio_output.ltc_slots[0] = settings::LtcSlotSetting {
            device_id: Some("fake:id2".into()),
            ..ltc_slot("Desk", 0)
        };
        apply(&host, None, &before);
        let mut after = before.clone();
        after.audio_output.device_id = Some("fake:id4".into());
        after.audio_output.ltc_slots[0].device_id = Some("fake:id5".into());
        let start = fake.calls().len();
        apply(&host, Some(&before), &after);
        assert_eq!(engine_calls(&fake, start), ["set_device", "set_ltc_slots"]);
    }

    #[test]
    fn an_id_added_under_a_plain_label_is_opened_by_that_id() {
        let (host, fake) = host();
        let mut before = on_device("USB", None);
        before.audio_output.ltc_slots[0] = ltc_slot("Desk", 0);
        apply(&host, None, &before);
        let mut after = before.clone();
        after.audio_output.device_id = Some("fake:id2".into());
        after.audio_output.ltc_slots[0].device_id = Some("fake:id5".into());
        let start = fake.calls().len();
        apply(&host, Some(&before), &after);
        assert_eq!(engine_calls(&fake, start), ["set_device", "set_ltc_slots"]);
    }

    #[test]
    fn an_id_the_page_sends_is_checked_as_one_read_from_the_file() {
        let (host, fake) = host();
        host.apply_initial(on_device("USB", None));
        let mut page = on_device("USB", Some("no host"));
        page.audio_output.ltc_slots[0] = settings::LtcSlotSetting {
            device_id: Some("fake:id5".into()),
            ..ltc_slot("Desk", 0)
        };
        page.audio_output.ltc_slots[1] = settings::LtcSlotSetting {
            device_id: Some("fake:id6".into()),
            device: None,
            ..ltc_slot("Desk", 0)
        };
        let applied = host.apply_saved(&page);
        assert_eq!(applied.audio_output.device_id, None);
        assert_eq!(
            applied.audio_output.ltc_slots[0].device_id.as_deref(),
            Some("fake:id5")
        );
        assert_eq!(applied.audio_output.ltc_slots[1].device_id, None);
        assert_eq!(
            lock(&fake.devices).last().unwrap().clone(),
            Some((None, "USB".to_string()))
        );
    }

    type Handed = Arc<Mutex<Vec<Vec<String>>>>;

    fn learning(settings: &Settings) -> (AudioHost, Arc<Fake>, Handed) {
        let (host, fake) = host();
        host.apply_initial(settings.clone());
        let handed = Handed::default();
        let given = handed.clone();
        host.on_open_ids(Box::new(move |ids| lock(&given).push(ids)));
        (host, fake, handed)
    }

    /// As the shell does it: the ids a status hands over, learnt on the side.
    fn learnt_after(host: &AudioHost, handed: &Handed, status: &EngineEvent) -> bool {
        host.on_event(status);
        let ids = lock(handed).pop();
        ids.is_some_and(|ids| host.learn_ids(&ids))
    }

    fn running_on(device: OpenDevice, ltc: Vec<Option<OpenDevice>>) -> EngineEvent {
        EngineEvent::Status(EngineStatus {
            device: Some(device),
            ltc_slots: ltc
                .into_iter()
                .map(|device| LtcSlotStatus {
                    device,
                    ..LtcSlotStatus::default()
                })
                .collect(),
            ..stopped_status().clone()
        })
    }

    /// A save holds the settings while it waits on the engine's thread, which sends statuses.
    #[test]
    fn a_status_does_not_wait_for_the_settings_a_save_holds() {
        let (host, _fake) = host();
        host.apply_initial(on_device("USB (id1)", None));
        let status = running_on(opened("USB (id1)", "fake:id1"), vec![None, None]);
        let held = lock(&host.applied);
        let (done, told) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                host.on_event(&status);
                let _ = done.send(());
            });
            let returned = told.recv_timeout(std::time::Duration::from_secs(1));
            drop(held);
            assert!(returned.is_ok(), "the status waited for the settings");
        });
    }

    #[test]
    fn an_id_is_learnt_from_the_device_its_label_names() {
        let mut settings = on_device("USB (id2)", None);
        settings.audio_output.ltc_slots[0] = ltc_slot("USB (id1)", 0);
        let (host, fake, handed) = learning(&settings);
        let start = fake.calls().len();
        let status = running_on(
            opened("USB (id2)", "fake:id2"),
            vec![Some(opened("USB (id1)", "fake:id1")), None],
        );
        assert!(learnt_after(&host, &handed, &status));
        let audio = host.applied().unwrap().audio_output;
        assert_eq!(audio.device_id.as_deref(), Some("fake:id2"));
        assert_eq!(audio.ltc_slots[0].device_id.as_deref(), Some("fake:id1"));
        host.on_event(&status);
        assert!(lock(&handed).is_empty(), "the same ids handed again");
        assert_eq!(engine_calls(&fake, start), [] as [String; 0]);
        host.apply_saved(&settings);
        host.on_event(&status);
        assert_eq!(
            lock(&handed).len(),
            1,
            "handed again once the settings changed"
        );
    }

    #[test]
    fn a_slot_with_the_music_learns_its_id_from_slot_1s_device() {
        let mut settings = on_device("USB (id2)", None);
        settings.audio_output.ltc_slots[0] = ltc_slot("USB (id2)", 0);
        let (host, fake, handed) = learning(&settings);
        let status = running_on(opened("USB (id2)", "fake:id2"), vec![None, None]);
        assert!(learnt_after(&host, &handed, &status));
        let learnt = host.applied().unwrap();
        assert_eq!(
            learnt.audio_output.ltc_slots[0].device_id.as_deref(),
            Some("fake:id2")
        );
        // The page's copy has no ids yet: saving it keeps them and leaves the slots be.
        let start = fake.calls().len();
        let mut page = settings.clone();
        page.audio_output.volume_db = -6.0;
        let saved = host.apply_saved(&page);
        assert_eq!(saved.audio_output.device_id.as_deref(), Some("fake:id2"));
        assert_eq!(
            saved.audio_output.ltc_slots[0].device_id.as_deref(),
            Some("fake:id2")
        );
        assert_eq!(engine_calls(&fake, start), [] as [String; 0]);
    }

    #[test]
    fn no_id_is_learnt_from_a_plain_label_a_stand_in_or_system_default() {
        for (settings, device, why) in [
            (
                on_device("USB", None),
                opened("USB", "fake:id1"),
                "plain label",
            ),
            (
                on_device("USB (id1)", None),
                opened("USB", "fake:id3"),
                "stand-in",
            ),
            (
                on_device("USB (id1)", None),
                opened("USB (id3)", "fake:id3"),
                "a twin",
            ),
            (
                Settings::default(),
                opened("USB (id1)", "fake:id1"),
                "System default",
            ),
        ] {
            let (host, _fake, handed) = learning(&settings);
            let status = running_on(device, vec![None, None]);
            assert!(!learnt_after(&host, &handed, &status), "{why}");
            assert_eq!(host.applied().unwrap(), settings, "{why}");
        }
    }

    /// An id the page chose itself is in its copy: sent without, under the same plain label, the
    /// page picked a device listed without one.
    #[test]
    fn a_plain_label_sent_without_the_id_the_page_chose_drops_it() {
        let mut settings = on_device("USB", Some("fake:idA"));
        settings.audio_output.ltc_slots[0] = settings::LtcSlotSetting {
            device_id: Some("fake:idB".into()),
            ..ltc_slot("Desk", 0)
        };
        let (host, fake, _handed) = learning(&settings);
        let mut page = settings.clone();
        page.audio_output.device_id = None;
        page.audio_output.ltc_slots[0].device_id = None;
        let start = fake.calls().len();
        let saved = host.apply_saved(&page);
        assert_eq!(saved.audio_output.device_id, None);
        assert_eq!(saved.audio_output.ltc_slots[0].device_id, None);
        assert_eq!(engine_calls(&fake, start), ["set_device", "set_ltc_slots"]);
        assert_eq!(
            lock(&fake.devices).last().unwrap().clone(),
            Some((None, "USB".to_string()))
        );
    }

    #[test]
    fn a_save_under_another_device_drops_the_id() {
        let mut settings = on_device("USB (id1)", Some("fake:id1"));
        settings.audio_output.ltc_slots[0] = settings::LtcSlotSetting {
            device_id: Some("fake:id2".into()),
            ..ltc_slot("USB (id2)", 0)
        };
        let (host, fake, _handed) = learning(&settings);
        for (label, ltc) in [(Some("Desk"), "Spare"), (None, "Desk")] {
            let mut page = settings.clone();
            page.audio_output.device = label.map(Into::into);
            page.audio_output.device_id = None;
            page.audio_output.ltc_slots[0] = ltc_slot(ltc, 0);
            let start = fake.calls().len();
            let saved = host.apply_saved(&page);
            assert_eq!(saved.audio_output.device_id, None, "{label:?}");
            assert_eq!(saved.audio_output.ltc_slots[0].device_id, None, "{ltc}");
            assert_eq!(engine_calls(&fake, start), ["set_device", "set_ltc_slots"]);
            host.apply_saved(&settings);
        }
    }

    #[test]
    fn the_status_says_how_late_every_output_plays_and_which_slot_is_behind() {
        let status = EngineStatus {
            output_delay_ms: 42,
            ltc_slots: vec![LtcSlotStatus {
                state: LtcSlotState::Running,
                behind: true,
                ..LtcSlotStatus::default()
            }],
            ..stopped_status().clone()
        };
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["outputDelayMs"], json!(42));
        assert_eq!(value["ltcSlots"][0]["state"], json!("running"));
        assert_eq!(value["ltcSlots"][0]["behind"], json!(true));
        assert_eq!(value["ltcSlots"][1]["behind"], json!(false));
        let waiting = EngineStatus {
            ltc_slots: vec![LtcSlotStatus {
                joining: true,
                ..LtcSlotStatus::default()
            }],
            ..stopped_status().clone()
        };
        let value = serde_json::to_value(status_payload(&waiting)).unwrap();
        assert_eq!(value["ltcSlots"][0]["joining"], json!(true));
        assert_eq!(value["ltcSlots"][1]["joining"], json!(false));
    }

    #[test]
    fn the_status_lists_two_slots_in_the_windows_names() {
        let device = OpenDevice {
            id: None,
            name: "Desk".into(),
            channels: 4,
            sample_rate: 48_000,
        };
        let status = EngineStatus {
            ltc_slots: vec![LtcSlotStatus {
                state: LtcSlotState::Running,
                device: Some(device),
                last_channels: Some(4),
                behind: false,
                joining: false,
                stand_in: false,
            }],
            ..stopped_status().clone()
        };
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(
            value["ltcSlots"],
            json!([
                {
                    "state": "running",
                    "device": { "name": "Desk", "channels": 4, "sampleRate": 48_000 },
                    "lastChannels": 4,
                    "behind": false,
                    "joining": false
                },
                {
                    "state": "off",
                    "device": null,
                    "lastChannels": null,
                    "behind": false,
                    "joining": false
                }
            ])
        );
        for (state, name) in [
            (LtcSlotState::Off, "off"),
            (LtcSlotState::Running, "running"),
            (LtcSlotState::Lost, "lost"),
            (LtcSlotState::Failed, "failed"),
            (LtcSlotState::SameAsMusic, "sameAsMusic"),
        ] {
            let status = EngineStatus {
                ltc_slots: vec![LtcSlotStatus {
                    state,
                    ..LtcSlotStatus::default()
                }],
                ..stopped_status().clone()
            };
            let value = serde_json::to_value(status_payload(&status)).unwrap();
            assert_eq!(value["ltcSlots"][0]["state"], json!(name));
        }
    }

    #[test]
    fn the_status_tells_the_ids_of_open_devices_and_their_stand_ins() {
        let status = EngineStatus {
            device: Some(opened("USB (id4)", "fake:id4")),
            music_slot: MusicSlotStatus {
                stand_in: true,
                ..music_slot(MusicSlotState::Running, Some("USB (id1)"))
            },
            ltc_slots: vec![
                LtcSlotStatus {
                    state: LtcSlotState::Running,
                    device: Some(opened("USB (id3)", "fake:id3")),
                    stand_in: true,
                    ..LtcSlotStatus::default()
                },
                LtcSlotStatus {
                    state: LtcSlotState::Running,
                    device: Some(opened("Desk", "fake:id5")),
                    ..LtcSlotStatus::default()
                },
            ],
            ..stopped_status().clone()
        };
        let value = serde_json::to_value(status_payload(&status)).unwrap();
        assert_eq!(value["device"]["id"], json!("fake:id4"));
        assert_eq!(value["musicSlot"]["standIn"], json!(true));
        assert_eq!(value["ltcSlots"][0]["device"]["id"], json!("fake:id3"));
        assert_eq!(value["ltcSlots"][0]["standIn"], json!(true));
        assert_eq!(value["ltcSlots"][1]["device"]["id"], json!("fake:id5"));
        assert_eq!(value["ltcSlots"][1].get("standIn"), None);
        let value = serde_json::to_value(status_payload(stopped_status())).unwrap();
        assert_eq!(value["musicSlot"].get("standIn"), None);
    }

    #[test]
    fn a_listed_device_carries_its_id() {
        let listed = |id: Option<&str>| {
            serde_json::to_value(audio_device_payload(DeviceInfo {
                name: "USB (id1)".into(),
                id: id.map(Into::into),
                channels: 2,
                is_default: false,
            }))
            .unwrap()
        };
        assert_eq!(
            listed(Some("fake:id1")),
            json!({"id": "fake:id1", "name": "USB (id1)", "channels": 2, "isDefault": false})
        );
        assert_eq!(
            listed(None),
            json!({"name": "USB (id1)", "channels": 2, "isDefault": false})
        );
    }

    fn music_slot(state: MusicSlotState, wanted: Option<&str>) -> MusicSlotStatus {
        MusicSlotStatus {
            state,
            wanted: wanted.map(Into::into),
            last_channels: Some(2),
            stand_in: false,
        }
    }

    #[test]
    fn status_carries_the_music_slot() {
        for (state, name) in [
            (MusicSlotState::Running, "running"),
            (MusicSlotState::NotConnected, "notConnected"),
            (MusicSlotState::Connecting, "connecting"),
            (MusicSlotState::Failed, "failed"),
            (MusicSlotState::NoDevice, "noDevice"),
        ] {
            let status = EngineStatus {
                music_slot: music_slot(state, Some("Desk")),
                ..stopped_status().clone()
            };
            let value = serde_json::to_value(status_payload(&status)).unwrap();
            assert_eq!(
                value["musicSlot"],
                json!({ "state": name, "wanted": "Desk", "lastChannels": 2 })
            );
        }
        let value = serde_json::to_value(status_payload(stopped_status())).unwrap();
        assert_eq!(
            value["musicSlot"],
            json!({ "state": "running", "wanted": null, "lastChannels": null })
        );
    }

    /// The page reads what the shell sends: every state and field, under the same names.
    #[test]
    fn the_music_slot_is_sent_as_the_page_reads_it() {
        let port = include_str!("../../src/backend/port.ts");
        let union = port
            .lines()
            .find(|line| line.starts_with("export type MusicSlotState ="))
            .unwrap();
        let mut read: Vec<&str> = union.split('"').skip(1).step_by(2).collect();
        let mut sent: Vec<&str> = [
            MusicSlotState::Running,
            MusicSlotState::NotConnected,
            MusicSlotState::Connecting,
            MusicSlotState::Failed,
            MusicSlotState::NoDevice,
        ]
        .map(|state| music_slot_payload(&music_slot(state, None)).state)
        .to_vec();
        read.sort();
        sent.sort();
        assert_eq!(read, sent);

        // A field left out when false is sent here, so every name is compared.
        let sent = music_slot_payload(&MusicSlotStatus {
            stand_in: true,
            ..music_slot(MusicSlotState::Running, None)
        });
        assert_eq!(page_fields(port, "MusicSlotStatus"), sent_fields(sent));
    }

    /// The names of the fields of a type in port.ts.
    fn page_fields<'a>(port: &'a str, name: &str) -> Vec<&'a str> {
        let body = port
            .split(&format!("export interface {name} {{"))
            .nth(1)
            .unwrap();
        let mut fields: Vec<&str> = body[..body.find('}').unwrap()]
            .lines()
            .filter_map(|line| line.trim().split_once(':').map(|(name, _)| name))
            .filter(|name| !name.starts_with('/') && !name.starts_with('*'))
            .map(|name| name.trim_end_matches('?'))
            .collect();
        fields.sort();
        fields
    }

    fn sent_fields(payload: impl Serialize) -> Vec<String> {
        let value = serde_json::to_value(payload).unwrap();
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }

    /// Every field the shell may send, ids and stand-ins too, under the name the page reads.
    #[test]
    fn the_devices_and_ltc_slots_are_sent_as_the_page_reads_them() {
        let port = include_str!("../../src/backend/port.ts");
        let open = OpenDevice {
            id: Some("fake:id1".into()),
            name: "USB".into(),
            channels: 2,
            sample_rate: 48_000,
        };
        assert_eq!(
            page_fields(port, "OpenDevice"),
            sent_fields(device_payload(&open))
        );
        let listed = audio_device_payload(DeviceInfo {
            id: Some("fake:id1".into()),
            name: "USB".into(),
            channels: 2,
            is_default: false,
        });
        assert_eq!(page_fields(port, "AudioDevice"), sent_fields(listed));
        let slot = ltc_slot_payload(&LtcSlotStatus {
            device: Some(open),
            stand_in: true,
            ..LtcSlotStatus::default()
        });
        assert_eq!(page_fields(port, "LtcSlotStatus"), sent_fields(slot));
    }

    fn with_slots(
        music: MusicSlotStatus,
        device: Option<OpenDevice>,
        ltc: Vec<LtcSlotStatus>,
    ) -> EngineStatus {
        EngineStatus {
            device,
            music_slot: music,
            ltc_slots: ltc,
            ..stopped_status().clone()
        }
    }

    fn ltc_status(state: LtcSlotState, device: Option<OpenDevice>) -> LtcSlotStatus {
        LtcSlotStatus {
            state,
            device,
            last_channels: None,
            behind: false,
            joining: false,
            stand_in: false,
        }
    }

    #[test]
    fn the_log_says_when_the_music_device_goes_and_comes_back() {
        use MusicSlotState::*;
        let on = with_slots(
            music_slot(Running, Some("Desk")),
            Some(device("Desk", 2)),
            vec![],
        );
        let gone = with_slots(music_slot(NotConnected, Some("Desk")), None, vec![]);
        let refused = with_slots(music_slot(Failed, Some("Desk")), None, vec![]);
        let none = with_slots(music_slot(NoDevice, None), None, vec![]);
        let default = with_slots(
            music_slot(Running, None),
            Some(device("Speakers", 2)),
            vec![],
        );
        let log = |before, after| device_log(before, after, &[]);
        assert_eq!(
            log(&on, &gone).as_deref(),
            Some("Cuebo: audio device Desk is not connected")
        );
        assert_eq!(
            log(&gone, &refused).as_deref(),
            Some("Cuebo: audio device Desk would not open")
        );
        let connecting = with_slots(music_slot(Connecting, Some("Desk")), None, vec![]);
        assert_eq!(
            log(&gone, &connecting).as_deref(),
            Some("Cuebo: audio device Desk is connecting")
        );
        assert_eq!(
            log(&connecting, &on).as_deref(),
            Some("Cuebo: audio device Desk is back")
        );
        assert_eq!(
            log(&refused, &on).as_deref(),
            Some("Cuebo: audio device Desk is back")
        );
        assert_eq!(
            log(&default, &none).as_deref(),
            Some("Cuebo: there is no audio output device")
        );
        assert_eq!(
            log(&none, &default).as_deref(),
            Some("Cuebo: audio device Speakers is back")
        );
        assert_eq!(log(&on, &on), None);
        assert_eq!(log(&gone, &gone), None);
        // A first status: the device may already be missing at start.
        assert_eq!(
            log(stopped_status(), &gone).as_deref(),
            Some("Cuebo: audio device Desk is not connected")
        );
        assert_eq!(log(stopped_status(), &on), None);
    }

    #[test]
    fn the_log_says_when_a_slot_device_goes_and_comes_back() {
        use LtcSlotState::*;
        let music = music_slot(MusicSlotState::Running, None);
        let slots = |a: LtcSlotStatus, b: LtcSlotStatus| {
            with_slots(music.clone(), Some(device("Speakers", 2)), vec![a, b])
        };
        let names = [Some("Desk".to_string()), Some("Spare".to_string())];
        let on = slots(
            ltc_status(Running, Some(device("Desk", 4))),
            ltc_status(Off, None),
        );
        let gone = slots(ltc_status(Lost, None), ltc_status(Off, None));
        let both = slots(ltc_status(Lost, None), ltc_status(Failed, None));
        assert_eq!(
            device_log(&on, &gone, &names).as_deref(),
            Some("Cuebo: audio device Desk (LTC slot 2) is not connected")
        );
        assert_eq!(
            device_log(&gone, &both, &names).as_deref(),
            Some("Cuebo: audio device Spare (LTC slot 3) would not open")
        );
        assert_eq!(
            device_log(&both, &on, &names).as_deref(),
            Some("Cuebo: audio device Desk (LTC slot 2) is back")
        );
        assert_eq!(device_log(&gone, &gone, &names), None);
        // Turning a slot on or off is a setting, not a device coming or going.
        let off = slots(ltc_status(Off, None), ltc_status(Off, None));
        let same = slots(ltc_status(SameAsMusic, None), ltc_status(Off, None));
        assert_eq!(device_log(&off, &on, &names), None);
        assert_eq!(device_log(&on, &off, &names), None);
        assert_eq!(device_log(&off, &same, &names), None);
        // Both slots and the music at once: one line each.
        let all_gone = with_slots(
            music_slot(MusicSlotState::NotConnected, Some("Speakers")),
            None,
            vec![ltc_status(Lost, None), ltc_status(Lost, None)],
        );
        let before = slots(
            ltc_status(Running, Some(device("Desk", 4))),
            ltc_status(Running, Some(device("Spare", 2))),
        );
        assert_eq!(
            device_log(&before, &all_gone, &[]).as_deref(),
            Some(
                "Cuebo: audio device Speakers is not connected\n\
                 Cuebo: audio device Desk (LTC slot 2) is not connected\n\
                 Cuebo: audio device Spare (LTC slot 3) is not connected"
            )
        );
    }

    #[test]
    fn losing_the_device_never_picks_another() {
        let (host, fake) = host();
        fake.open("Desk", 2);
        let mut settings = Settings::default();
        settings.audio_output.device = Some("Desk".into());
        apply(&host, None, &settings);
        let start = fake.calls().len();
        let lost = EngineStatus {
            device: None,
            problem: Some(Problem::DeviceLost("unplugged".into())),
            music_slot: music_slot(MusicSlotState::NotConnected, Some("Desk")),
            ..fake.status()
        };
        *lock(&fake.status) = Some(lost.clone());
        host.on_event(&EngineEvent::Status(lost));
        apply(&host, Some(&settings), &settings);
        assert!(!fake.calls()[start..].contains(&"set_device".to_string()));
        assert!(!fake.calls()[start..].contains(&"set_routing".to_string()));
        let back = EngineStatus {
            music_slot: music_slot(MusicSlotState::Running, Some("Desk")),
            ..fake.status()
        };
        host.on_event(&EngineEvent::Status(EngineStatus {
            device: Some(device("Desk", 2)),
            problem: None,
            ..back
        }));
        let calls = fake.calls()[start..].to_vec();
        assert_eq!(calls, ["set_routing"]);
    }

    #[test]
    fn the_host_logs_a_change_once() {
        let (host, _fake) = host();
        let lost = with_slots(
            music_slot(MusicSlotState::NotConnected, Some("Desk")),
            None,
            vec![],
        );
        let back = with_slots(
            music_slot(MusicSlotState::Running, Some("Desk")),
            Some(device("Desk", 2)),
            vec![],
        );
        assert_eq!(
            host.log_devices(&lost).as_deref(),
            Some("Cuebo: audio device Desk is not connected")
        );
        assert_eq!(host.log_devices(&lost), None);
        assert_eq!(
            host.log_devices(&back).as_deref(),
            Some("Cuebo: audio device Desk is back")
        );
        assert_eq!(host.log_devices(&back), None);
    }

    #[test]
    fn routing_follows_the_wanted_name_when_the_device_opens_under_another() {
        use cuebo_engine::ChannelSource as Engine;
        let (host, fake) = host();
        let mut settings = Settings::default();
        settings.audio_output.device = Some("USB (id1)".into());
        settings
            .audio_output
            .routes
            .insert("USB (id1)".into(), vec![Route::Ltc, Route::Left]);
        settings
            .audio_output
            .routes
            .insert("USB".into(), vec![Route::Mute, Route::Mute]);
        let opened = EngineStatus {
            device: Some(device("USB", 2)),
            music_slot: music_slot(MusicSlotState::Running, Some("USB (id1)")),
            ..fake.status()
        };
        *lock(&fake.status) = Some(opened.clone());
        apply(&host, None, &settings);
        assert_eq!(
            lock(&fake.routings).last().cloned(),
            Some(vec![Engine::Ltc, Engine::Left])
        );
        let before = lock(&fake.routings).len();
        host.on_event(&EngineEvent::Status(opened.clone()));
        assert_eq!(lock(&fake.routings).len(), before);
        let mut changed = settings.clone();
        changed
            .audio_output
            .routes
            .insert("USB (id1)".into(), vec![Route::Right, Route::Ltc]);
        apply(&host, Some(&settings), &changed);
        assert_eq!(
            lock(&fake.routings).last().cloned(),
            Some(vec![Engine::Right, Engine::Ltc])
        );
        // The routes of the name it opened under are someone else's.
        let before = lock(&fake.routings).len();
        let mut other = changed.clone();
        other
            .audio_output
            .routes
            .insert("USB".into(), vec![Route::Left, Route::Left]);
        apply(&host, Some(&changed), &other);
        assert_eq!(lock(&fake.routings).len(), before);
    }

    #[test]
    fn only_changed_parts_are_applied() {
        let (host, fake) = host();
        fake.open("Desk", 2);
        let settings = Settings::default();
        apply(&host, None, &settings);
        let start = fake.calls().len();
        apply(&host, Some(&settings), &settings);
        assert_eq!(fake.calls()[start..], [] as [String; 0]);
        let mut louder = settings.clone();
        louder.audio_output.volume_db = -6.0;
        apply(&host, Some(&settings), &louder);
        assert_eq!(fake.calls()[start..], ["set_levels"]);
    }

    #[test]
    fn a_new_cache_cap_goes_to_the_engine_at_once_and_a_refusal_stops_nothing_else() {
        let (host, fake) = host();
        fake.open("Desk", 2);
        let settings = Settings::default();
        // The engine started with the saved cap.
        apply(&host, None, &settings);
        assert!(lock(&fake.cache_caps).is_empty());
        let mut smaller = settings.clone();
        smaller.audio_output.cache_cap_gb = 2.5;
        let start = fake.calls().len();
        apply(&host, Some(&settings), &smaller);
        assert_eq!(fake.calls()[start..], ["set_cache_cap"]);
        assert_eq!(*lock(&fake.cache_caps), [5 << 29]);
        apply(&host, Some(&smaller), &smaller);
        assert_eq!(lock(&fake.cache_caps).len(), 1);
        *lock(&fake.cap_refused) = true;
        let mut both = smaller.clone();
        both.audio_output.cache_cap_gb = 64.0;
        both.audio_output.volume_db = -6.0;
        let start = fake.calls().len();
        apply(&host, Some(&smaller), &both);
        assert_eq!(fake.calls()[start..], ["set_cache_cap", "set_levels"]);
    }

    #[test]
    fn a_failed_output_is_tried_again_when_the_same_settings_are_saved() {
        let (host, fake) = host();
        let mut settings = Settings::default();
        settings.timecode.mtc.enabled = true;
        settings.timecode.artnet.enabled = true;
        apply(&host, None, &settings);
        *lock(&fake.status) = Some(EngineStatus {
            mtc: OutputState::Failed("gone".into()),
            artnet: OutputState::Failed("gone".into()),
            ..fake.status()
        });
        let start = fake.calls().len();
        apply(&host, Some(&settings), &settings);
        assert_eq!(fake.calls()[start..], ["set_mtc", "set_artnet"]);
    }

    #[test]
    fn a_refresh_tells_the_engine_which_midi_ports_it_lists() {
        let (host, fake) = host();
        *lock(&fake.midi) = vec!["loopMIDI Port cuebo-mtc".into()];
        assert_eq!(host.midi_ports(), ["loopMIDI Port cuebo-mtc"]);
        assert_eq!(*lock(&fake.listed), [["loopMIDI Port cuebo-mtc"]]);
    }

    #[test]
    fn a_bad_unicast_address_turns_artnet_off_with_a_message() {
        let (host, fake) = host();
        let mut settings = Settings::default();
        settings.timecode.artnet.enabled = true;
        settings.timecode.artnet.mode = ArtnetMode::Unicast;
        settings.timecode.artnet.address = "10.0.0.300".into();
        apply(&host, None, &settings);
        assert!(!lock(&fake.artnet).last().unwrap().enabled);
        let artnet = host.status().artnet;
        assert_eq!(artnet.state, "failed");
        assert!(artnet.message.is_some_and(|m| m.contains("10.0.0.300")));

        settings.timecode.artnet.address = "10.0.0.30".into();
        apply(&host, None, &settings);
        let sent = lock(&fake.artnet).last().unwrap().clone();
        assert!(sent.enabled);
        assert_eq!(
            sent.target,
            ArtnetTarget::Unicast(Ipv4Addr::new(10, 0, 0, 30))
        );
        assert_eq!(host.status().artnet.state, "off");
    }

    struct Quiet;

    impl TimecodeSource for Quiet {
        fn poll(&mut self, _: &mut Vec<TimecodeSample>) {}
        fn problem(&self) -> Option<InputProblem> {
            None
        }
    }

    type Inputs = Vec<Option<(Option<InputProblem>, ChaseConfig, ChaseMode)>>;

    fn opening(
        host: &mut AudioHost,
        result: Result<(), InputProblem>,
    ) -> Arc<Mutex<Vec<InSource>>> {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let record = opened.clone();
        host.open_input = Box::new(move |input: &TimecodeIn| {
            lock(&record).push(input.source);
            result.map(|()| Box::new(Quiet) as Box<dyn TimecodeSource>)
        });
        opened
    }

    fn with_input(change: impl FnOnce(&mut TimecodeIn)) -> Settings {
        let mut settings = Settings::default();
        change(&mut settings.timecode_in);
        settings
    }

    #[test]
    fn timecode_in_is_opened_with_its_mode_and_config() {
        let (mut host, fake) = host();
        let opened = opening(&mut host, Ok(()));
        host.apply_initial(Settings::default());
        let chase = with_input(|input| {
            input.source = InSource::Artnet;
            input.mode = InMode::Chase;
            input.offset_frames = -3;
            input.freewheel_frames = 40;
        });
        host.apply_saved(&chase);
        host.apply_saved(&chase);
        host.apply_saved(&Settings::default());
        let inputs: Inputs = lock(&fake.inputs).clone();
        let config = ChaseConfig {
            freewheel_frames: 40,
            offset_frames: -3,
        };
        assert_eq!(
            inputs,
            [None, Some((None, config, ChaseMode::Chase)), None],
            "the same settings again open nothing"
        );
        assert_eq!(*lock(&opened), [InSource::Artnet]);
    }

    fn port_in_use(fake: &Fake) {
        *lock(&fake.status) = Some(EngineStatus {
            timecode_in: Some(TimecodeInStatus {
                state: ChaseState::NoSignal,
                timecode: None,
                problem: Some(InProblem::PortInUse),
                device: None,
            }),
            ..fake.status()
        });
    }

    #[test]
    fn an_input_that_cannot_open_is_tried_again_when_its_settings_change() {
        let (mut host, fake) = host();
        let opened = opening(&mut host, Err(InputProblem::PortInUse));
        let follow = with_input(|input| input.source = InSource::Artnet);
        host.apply_initial(follow.clone());
        port_in_use(&fake);
        host.apply_saved(&follow);
        assert_eq!(lock(&opened).len(), 1, "the same settings open nothing");

        let chase = with_input(|input| {
            input.source = InSource::Artnet;
            input.mode = InMode::Chase;
        });
        host.apply_saved(&chase);
        let inputs: Inputs = lock(&fake.inputs).clone();
        let config = ChaseConfig {
            freewheel_frames: 10,
            offset_frames: 0,
        };
        assert_eq!(
            inputs,
            [
                Some((Some(InputProblem::PortInUse), config, ChaseMode::Follow)),
                Some((Some(InputProblem::PortInUse), config, ChaseMode::Chase)),
            ]
        );
        assert_eq!(lock(&opened).len(), 2);
    }

    #[test]
    fn a_lost_input_is_not_set_chasing_again_by_another_save() {
        let (mut host, fake) = host();
        opening(&mut host, Err(InputProblem::PortInUse));
        let chase = with_input(|input| {
            input.source = InSource::Artnet;
            input.mode = InMode::Chase;
        });
        host.apply_initial(chase.clone());
        port_in_use(&fake);
        // Play while chasing stops it in the engine.
        fake.stop_chasing();
        let mut louder = chase;
        louder.audio_output.volume_db = -3.0;
        let before = fake.calls().len();
        host.apply_saved(&louder);
        let after = fake.calls()[before..].to_vec();
        assert!(
            after
                .iter()
                .all(|call| !call.contains("timecode_in") && call != "set_chase"),
            "{after:?}"
        );
    }

    struct Port(Arc<std::sync::atomic::AtomicBool>);

    impl TimecodeSource for Port {
        fn poll(&mut self, _: &mut Vec<TimecodeSample>) {}
        fn problem(&self) -> Option<InputProblem> {
            None
        }
    }

    impl Drop for Port {
        fn drop(&mut self) {
            self.0.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Opens like an Art-Net socket: one at a time on the port.
    fn exclusive(host: &mut AudioHost) -> Arc<Mutex<Vec<InSource>>> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let bound = Arc::new(AtomicBool::new(false));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let record = opened.clone();
        host.open_input = Box::new(move |input: &TimecodeIn| {
            lock(&record).push(input.source);
            bound
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .map(|_| Box::new(Port(bound.clone())) as Box<dyn TimecodeSource>)
                .map_err(|_| InputProblem::PortInUse)
        });
        opened
    }

    #[test]
    fn a_new_source_opens_after_the_old_one_is_closed() {
        let (mut host, fake) = host();
        let opened = exclusive(&mut host);
        host.apply_initial(with_input(|input| input.source = InSource::Artnet));
        host.apply_saved(&with_input(|input| {
            input.source = InSource::Artnet;
            input.artnet.interface = Some("eth1".into());
        }));
        let inputs: Inputs = lock(&fake.inputs).clone();
        let problems: Vec<_> = inputs
            .iter()
            .map(|input| input.as_ref().unwrap().0)
            .collect();
        assert_eq!(problems, [None, None]);
        assert_eq!(lock(&opened).len(), 2);
    }

    #[test]
    fn a_new_mode_or_config_keeps_the_input_open() {
        let (mut host, fake) = host();
        let opened = exclusive(&mut host);
        host.apply_initial(with_input(|input| input.source = InSource::Artnet));
        host.apply_saved(&with_input(|input| {
            input.source = InSource::Artnet;
            input.mode = InMode::Chase;
            input.offset_frames = 5;
        }));
        assert_eq!(lock(&opened).len(), 1);
        let config = ChaseConfig {
            freewheel_frames: 10,
            offset_frames: 5,
        };
        assert_eq!(*lock(&fake.chases), [(config, ChaseMode::Chase)]);
        assert_eq!(lock(&fake.inputs).len(), 1);
    }

    fn input_on(
        source: InSource,
        port: &str,
        problem: Option<InProblem>,
    ) -> (AudioHost, Arc<Fake>) {
        let (mut host, fake) = host();
        opening(&mut host, Err(InputProblem::InputDevice));
        host.apply_initial(with_input(|input| {
            input.source = source;
            input.mtc.port = Some(port.into());
        }));
        *lock(&fake.status) = Some(EngineStatus {
            timecode_in: Some(TimecodeInStatus {
                state: ChaseState::NoSignal,
                timecode: None,
                problem,
                device: None,
            }),
            ..fake.status()
        });
        (host, fake)
    }

    #[test]
    fn an_mtc_in_port_that_would_not_open_is_opened_again_once_a_refresh_lists_it() {
        // Missing at first, or held by another program that has let it go.
        for problem in [InProblem::InputDevice, InProblem::PortInUse] {
            let (mut host, fake) = input_on(
                InSource::Mtc,
                "loopMIDI Port cuebo-in",
                Some(problem.clone()),
            );
            let opened = opening(&mut host, Ok(()));
            let start = fake.calls().len();
            host.reopen_mtc_in(&["loopMIDI Port cuebo-in".into()]);
            assert_eq!(
                fake.calls()[start..],
                ["close_timecode_in", "set_timecode_in"],
                "{problem:?}"
            );
            assert_eq!(*lock(&opened), [InSource::Mtc], "{problem:?}");
        }
    }

    #[test]
    fn a_refresh_does_not_retry_mtc_in_on_the_mtc_out_port() {
        let (host, fake) = host();
        let mut looped = with_input(|input| {
            input.source = InSource::Mtc;
            input.mtc.port = Some("loopMIDI Port cuebo".into());
        });
        looped.timecode.mtc.enabled = true;
        looped.timecode.mtc.port = Some("loopMIDI Port cuebo".into());
        host.apply_initial(looped);
        *lock(&fake.status) = Some(EngineStatus {
            timecode_in: Some(TimecodeInStatus {
                state: ChaseState::NoSignal,
                timecode: None,
                problem: Some(InProblem::PortInUse),
                device: None,
            }),
            ..fake.status()
        });
        let start = fake.calls().len();
        host.reopen_mtc_in(&["loopMIDI Port cuebo".into()]);
        assert!(fake.calls()[start..].is_empty());
    }

    #[test]
    fn a_refresh_leaves_mtc_in_alone_while_its_port_is_missing_or_it_listens() {
        let (mut host, fake) = input_on(
            InSource::Mtc,
            "loopMIDI Port cuebo-in",
            Some(InProblem::InputDevice),
        );
        let opened = opening(&mut host, Ok(()));
        let start = fake.calls().len();
        host.reopen_mtc_in(&["Desk out".into()]);
        assert!(fake.calls()[start..].is_empty());
        assert!(lock(&opened).is_empty());

        let (listening, quiet) = input_on(InSource::Mtc, "loopMIDI Port cuebo-in", None);
        let start = quiet.calls().len();
        listening.reopen_mtc_in(&["loopMIDI Port cuebo-in".into()]);
        assert!(quiet.calls()[start..].is_empty());

        // LTC in keeps an MTC port saved from before: a refresh of MIDI ports is not its retry.
        let (ltc, other) = input_on(
            InSource::Ltc,
            "loopMIDI Port cuebo-in",
            Some(InProblem::InputDevice),
        );
        let start = other.calls().len();
        ltc.reopen_mtc_in(&["loopMIDI Port cuebo-in".into()]);
        assert!(other.calls()[start..].is_empty());
    }

    #[test]
    fn mtc_in_on_the_mtc_out_port_is_refused_without_opening_it() {
        let (mut host, fake) = host();
        let opened = opening(&mut host, Ok(()));
        let mut looped = with_input(|input| {
            input.source = InSource::Mtc;
            input.mtc.port = Some("Desk".into());
        });
        looped.timecode.mtc.enabled = true;
        looped.timecode.mtc.port = Some("Desk".into());
        host.apply_initial(looped);
        let inputs: Inputs = lock(&fake.inputs).clone();
        assert_eq!(
            inputs[0].as_ref().map(|(problem, ..)| *problem),
            Some(Some(InputProblem::PortInUse))
        );
        assert!(lock(&opened).is_empty());
    }

    #[test]
    fn a_ninth_track_pushes_the_oldest_out_of_the_recent_ones() {
        let known = |frames| KnownTrack {
            sample_rate: 48_000,
            frames,
        };
        let mut tracks = KnownTracks::default();
        tracks.show.insert("t0".into(), known(1));
        for i in 0..=RECENT_TRACKS as u64 {
            tracks.add(format!("t{i}"), known(100 + i));
        }
        assert_eq!(tracks.recent.len(), RECENT_TRACKS);
        // Out of the recent ones, the show's own length is read again.
        assert_eq!(tracks.get("t0"), Some(known(1)));
        assert_eq!(tracks.get("t1"), Some(known(101)));
        // Loaded again, a track takes no second place and is the newest.
        tracks.add("t1".into(), known(201));
        tracks.add("t1".into(), known(201));
        assert_eq!(tracks.get("t2"), Some(known(102)));
        tracks.add("t9".into(), known(109));
        assert_eq!(tracks.get("t1"), Some(known(201)));
        assert_eq!(tracks.get("t2"), None);
        assert_eq!(tracks.recent.len(), RECENT_TRACKS);
    }

    fn request(track_id: &str, start_seconds: f64, end_seconds: f64) -> LoopRequest {
        LoopRequest {
            track_id: track_id.into(),
            start_seconds,
            end_seconds,
        }
    }

    #[test]
    fn a_loop_is_turned_into_samples_of_its_own_track() {
        let (host, fake) = host();
        let at = |id: &str, sample_rate| EngineTrack {
            id: id.into(),
            sample_rate,
            ..track("25", None)
        };
        set_tracks(&host, vec![at("a", 48_000), at("b", 44_100)]);
        set_next(&host, Some(at("c", 96_000)), EndActionPayload::Stop);
        host.set_loop(Some(request("a", 1.5, 4.0))).unwrap();
        host.set_loop(Some(request("b", 1.5, 4.0))).unwrap();
        host.set_loop(Some(request("c", 0.0, 0.5))).unwrap();
        host.set_loop(None).unwrap();
        let range = |id: &str, sample_rate, start_sample, end_sample| {
            Some(LoopRange {
                track_id: id.into(),
                sample_rate,
                start_sample,
                end_sample,
            })
        };
        assert_eq!(
            *lock(&fake.loops),
            [
                range("a", 48_000, 72_000, 192_000),
                range("b", 44_100, 66_150, 176_400),
                range("c", 96_000, 0, 48_000),
                None
            ]
        );
    }

    #[test]
    fn a_loop_on_an_unknown_track_or_at_no_time_is_refused() {
        let (host, fake) = host();
        set_tracks(&host, vec![track("25", None)]);
        for bad in [
            request("gone", 1.0, 2.0),
            request("t1", -1.0, 2.0),
            request("t1", 1.0, f64::NAN),
            request("t1", f64::INFINITY, 2.0),
        ] {
            assert!(host.set_loop(Some(bad)).is_err());
        }
        // The show's list replaces the last one.
        set_tracks(&host, vec![]);
        assert!(host.set_loop(Some(request("t1", 1.0, 2.0))).is_err());
        assert!(lock(&fake.loops).is_empty());
    }

    #[test]
    fn a_loop_time_past_the_track_is_refused_not_wrapped() {
        let (host, fake) = host();
        // 441 000 samples at 44.1 kHz: ten seconds.
        set_tracks(&host, vec![track("25", None)]);
        for bad in [
            request("t1", 1.0, 1e30),
            request("t1", 1.0, 3e38),
            request("t1", 1e30, 2.0),
            request("t1", 1.0, 10.001),
        ] {
            assert!(host.set_loop(Some(bad)).is_err());
        }
        assert!(lock(&fake.loops).is_empty());
        host.set_loop(Some(request("t1", 1.000_01, 10.0))).unwrap();
        assert_eq!(
            *lock(&fake.loops),
            [Some(LoopRange {
                track_id: "t1".into(),
                sample_rate: 44_100,
                start_sample: 44_100,
                end_sample: 441_000,
            })]
        );
    }

    #[test]
    fn a_new_show_list_keeps_the_loaded_and_next_tracks() {
        let (host, fake) = host();
        let at = |id: &str| EngineTrack {
            id: id.into(),
            ..track("25", None)
        };
        load(&host, 1, Some(at("playing")), None, None);
        set_next(&host, Some(at("next")), EndActionPayload::PlayNext);
        set_tracks(&host, vec![at("other")]);
        host.set_loop(Some(request("playing", 1.0, 2.0))).unwrap();
        host.set_loop(Some(request("next", 1.0, 2.0))).unwrap();
        host.set_loop(Some(request("other", 1.0, 2.0))).unwrap();
        assert_eq!(lock(&fake.loops).len(), 3);
    }

    #[test]
    fn the_next_track_a_load_carries_takes_a_loop() {
        let (host, _) = host();
        let at = |id: &str| EngineTrack {
            id: id.into(),
            ..track("30", Some("/music/x.wav"))
        };
        load(
            &host,
            1,
            Some(at("playing")),
            Some(at("next")),
            Some(EndActionPayload::PlayNext),
        );
        host.set_loop(Some(request("next", 1.0, 2.0))).unwrap();
    }

    #[test]
    fn a_track_the_engine_refuses_takes_no_loop() {
        let (host, fake) = host();
        let odd = EngineTrack {
            id: "odd".into(),
            ..track("23.976", None)
        };
        set_tracks(&host, vec![odd.clone()]);
        load(&host, 1, Some(odd.clone()), None, None);
        set_next(&host, Some(odd), EndActionPayload::Stop);
        assert!(host.set_loop(Some(request("odd", 1.0, 2.0))).is_err());
        assert!(lock(&fake.loops).is_empty());
    }

    #[test]
    fn a_relinked_track_is_read_at_its_new_rate() {
        let (host, fake) = host();
        load(&host, 1, Some(track("25", None)), None, None);
        load(
            &host,
            2,
            Some(EngineTrack {
                sample_rate: 48_000,
                frames: 480_000,
                ..track("25", None)
            }),
            None,
            None,
        );
        host.set_loop(Some(request("t1", 1.0, 2.0))).unwrap();
        assert_eq!(
            *lock(&fake.loops),
            [Some(LoopRange {
                track_id: "t1".into(),
                sample_rate: 48_000,
                start_sample: 48_000,
                end_sample: 96_000,
            })]
        );
    }

    #[test]
    fn the_show_tracks_reach_the_engine_without_unknown_rates() {
        let (host, fake) = host();
        let track = |id: &str, rate: &str| EngineTrack {
            id: id.into(),
            media_path: Some("/m/a.wav".into()),
            sample_rate: 48_000,
            frames: 480_000,
            pre_roll_samples: 0,
            frame_rate: rate.into(),
            offset_frames: 90_000,
            ltc_channels: vec![],
            main_gain_db: 0.0,
            aux: [None, None],
        };
        set_tracks(
            &host,
            vec![track("a", "25"), track("b", "23.976"), track("c", "30")],
        );
        let sent = lock(&fake.tracks).clone();
        let ids: Vec<Vec<&str>> = sent
            .iter()
            .map(|tracks| tracks.iter().map(|track| track.id.as_str()).collect())
            .collect();
        assert_eq!(ids, [["a", "c"]]);
    }

    #[test]
    fn stop_chasing_reaches_the_engine() {
        let (host, fake) = host();
        with_engine(&host, |engine| engine.stop_chasing());
        assert_eq!(fake.calls(), ["stop_chasing"]);
    }
}
