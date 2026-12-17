//! The playback engine seen from the window: commands, events, and the settings it follows.

use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, OnceLock, PoisonError, RwLock};

use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, DeviceInfo, EndAction, Engine, EngineEvent, EngineStatus,
    InterfaceInfo, Levels, MtcConfig, OpenDevice, OscDestination, OscEvent, OscOutState,
    OscOutStatus, OutputState, Problem, Status, TrackSpec, TransportState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use timecode::FrameRate;

use crate::awake::Awake;
use crate::osc_in::{self, OscIn, OscPayload, OutStatus};
use crate::settings::{self, ArtnetMode, Settings};

/// What the shell asks of the engine, so the settings logic can be tested on a fake one.
pub trait EngineControl: Send + Sync {
    fn devices(&self) -> Vec<DeviceInfo>;
    fn midi_ports(&self) -> Vec<String>;
    fn status(&self) -> EngineStatus;
    fn set_device(&self, name: Option<&str>);
    fn set_routing(&self, map: &[cuebo_engine::ChannelSource]);
    fn set_levels(&self, levels: Levels);
    fn set_mtc(&self, config: MtcConfig);
    fn set_artnet(&self, config: ArtnetConfig);
    fn load(&self, seq: u64, track: Option<TrackSpec>);
    fn play(&self, seq: u64);
    fn pause(&self, seq: u64);
    fn seek(&self, seq: u64, position_samples: i64);
    fn set_return_to_start(&self, seq: u64, enabled: bool);
    fn set_next(&self, next: Option<TrackSpec>, end: EndAction);
    fn set_osc(&self, enabled: bool, muted: bool, destinations: Vec<OscDestination>);
    fn set_osc_events(&self, track_id: &str, events: Vec<OscEvent>);
}

impl EngineControl for Engine {
    fn devices(&self) -> Vec<DeviceInfo> {
        Engine::devices(self)
    }
    fn midi_ports(&self) -> Vec<String> {
        Engine::midi_ports(self)
    }
    fn status(&self) -> EngineStatus {
        Engine::status(self)
    }
    fn set_device(&self, name: Option<&str>) {
        Engine::set_device(self, name)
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
    fn load(&self, seq: u64, track: Option<TrackSpec>) {
        Engine::load(self, seq, track)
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
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePayload {
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProblemPayload {
    pub code: &'static str,
    pub message: String,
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
    pub mtc: OutputPayload,
    pub artnet: OutputPayload,
    pub virtual_midi: bool,
    /// Only the shell knows it: the engine's own status has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub osc: Option<OscPayload>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevicePayload {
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
    /// The interface does not send it yet; an absent list keeps all the channels.
    #[serde(default)]
    pub ltc_channels: Vec<u16>,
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

pub fn status_payload(status: &EngineStatus) -> StatusPayload {
    StatusPayload {
        device: status.device.as_ref().map(|device| DevicePayload {
            name: device.name.clone(),
            channels: device.channels,
            sample_rate: device.sample_rate,
        }),
        problem: status.problem.as_ref().map(|problem| {
            let (code, message) = match problem {
                Problem::NoDevice => ("noDevice", "there is no audio output device".to_string()),
                Problem::DeviceOpen(why) => ("deviceOpen", why.clone()),
                Problem::DeviceLost(why) => ("deviceLost", why.clone()),
                Problem::Media(why) => ("media", why.clone()),
            };
            ProblemPayload { code, message }
        }),
        mtc: output_payload(&status.mtc),
        artnet: output_payload(&status.artnet),
        virtual_midi: status.virtual_midi,
        osc: None,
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
    })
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

fn routing_for(
    routes: &BTreeMap<String, Vec<settings::ChannelSource>>,
    device: &OpenDevice,
) -> Vec<cuebo_engine::ChannelSource> {
    match routes.get(&device.name) {
        Some(saved) => saved.iter().copied().map(engine_source).collect(),
        None => cuebo_engine::default_routing(usize::from(device.channels)),
    }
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
    osc_in: OscIn,
    osc_out: Mutex<HeldOsc>,
}

/// What OSC out was last given, and the text of each track's messages to read again when the
/// destinations change.
#[derive(Default)]
struct HeldOsc {
    given: Option<OscOut>,
    texts: HashMap<String, Vec<OscEventText>>,
}

#[derive(Default)]
struct Routes {
    map: BTreeMap<String, Vec<settings::ChannelSource>>,
    /// The open device the routing was last set for.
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
        }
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
        engine.set_osc(osc.enabled, osc.muted, osc.destinations.clone());
        if moved {
            for (track_id, texts) in &out.texts {
                engine.set_osc_events(track_id, osc_events_of(texts, &osc.places).0);
            }
        }
        out.given = Some(osc);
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
            EngineEvent::Status(status) => self.route(status.device.as_ref(), false),
        }
    }

    /// Sets the routing saved for the open device, when it changed or `again` asks.
    fn route(&self, device: Option<&OpenDevice>, again: bool) {
        let Some(engine) = self.engine() else {
            return;
        };
        let mut routes = lock(&self.routes);
        let Some(device) = device else {
            routes.routed_for = None;
            return;
        };
        if !again && routes.routed_for.as_deref() == Some(device.name.as_str()) {
            return;
        }
        routes.routed_for = Some(device.name.clone());
        // Sent under the lock, so an older map never lands after a newer one.
        engine.set_routing(&routing_for(&routes.map, device));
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
            apply(self, None, &settings);
            *applied = Some(settings);
        }
    }

    pub fn apply_saved(&self, settings: &Settings) {
        let mut applied = lock(&self.applied);
        apply(self, applied.as_ref(), settings);
        *applied = Some(settings.clone());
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
        mtc: OutputState::Off,
        artnet: OutputState::Off,
        virtual_midi: false,
        timecode_in: None,
        osc: Vec::new(),
    })
}

/// Everything at start (`before` is `None`), then only what differs.
pub fn apply(host: &AudioHost, before: Option<&Settings>, after: &Settings) {
    let Some(engine) = host.engine() else {
        return;
    };
    let output = &after.audio_output;
    host.osc_in
        .apply(&after.osc.listen, &osc_in::interface_address);
    let device_changed = before.map(|b| &b.audio_output.device) != Some(&output.device);
    let routes_changed = before.map(|b| &b.audio_output.routes) != Some(&output.routes);
    if routes_changed {
        lock(&host.routes).map = output.routes.clone();
    }
    if device_changed {
        engine.set_device(output.device.as_deref());
    }
    if device_changed || routes_changed {
        host.route(engine.status().device.as_ref(), true);
    }
    let levels = levels_of(after);
    if before.map(levels_of) != Some(levels) {
        engine.set_levels(levels);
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
}

/// Starts the engine, its events going to the window, and applies the saved settings.
pub fn start(app: &AppHandle, settings: Settings) {
    let events = app.clone();
    let engine = Engine::start(move |event| {
        let host = events.try_state::<AudioHost>();
        if let Some(host) = &host {
            host.on_event(&event);
        }
        let _ = match &event {
            EngineEvent::Transport(state) => {
                events.emit("transport://state", transport_payload(state))
            }
            EngineEvent::Status(status) => {
                let payload = match &host {
                    Some(host) => host.with_shell(status),
                    None => status_payload(status),
                };
                events.emit("engine://status", payload)
            }
        };
    });
    let host = AudioHost::new(Arc::new(engine), Awake::system());
    let emitter = app.clone();
    host.on_status_change(Box::new(move |payload| {
        let _ = emitter.emit("engine://status", payload);
    }));
    let told = app.clone();
    let heard = app.clone();
    host.osc_in().connect(
        Box::new(move |command| {
            let _ = heard.emit("osc://command", command);
        }),
        Box::new(move || {
            if let Some(host) = told.try_state::<AudioHost>() {
                let _ = told.emit("engine://status", host.status());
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
    with_engine(&host, |engine| engine.midi_ports()).unwrap_or_default()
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
pub fn transport_load(host: State<'_, AudioHost>, seq: u64, track: Option<EngineTrack>) {
    with_engine(&host, |engine| engine.load(seq, track.and_then(track_spec)));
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
    use serde_json::json;
    use settings::ChannelSource as Route;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        status: Mutex<Option<EngineStatus>>,
        routings: Mutex<Vec<Vec<cuebo_engine::ChannelSource>>>,
        artnet: Mutex<Vec<ArtnetConfig>>,
        nexts: Mutex<Vec<(Option<TrackSpec>, EndAction)>>,
        osc: Mutex<Vec<(bool, bool, Vec<OscDestination>)>>,
        osc_events: Mutex<Vec<(String, Vec<OscEvent>)>>,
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
            Vec::new()
        }
        fn status(&self) -> EngineStatus {
            lock(&self.status).clone().unwrap_or(EngineStatus {
                device: None,
                problem: None,
                mtc: OutputState::Off,
                artnet: OutputState::Off,
                virtual_midi: true,
                timecode_in: None,
                osc: Vec::new(),
            })
        }
        fn set_device(&self, _: Option<&str>) {
            self.call("set_device");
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
        fn load(&self, _: u64, _: Option<TrackSpec>) {}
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
        };
        assert_eq!(
            serde_json::to_value(transport_payload(&state)).unwrap(),
            json!({"seq": 3, "status": "playing", "trackId": "t1", "positionSamples": 4800, "sampleRate": 48000})
        );
    }

    #[test]
    fn status_event_has_the_contract_shape() {
        let status = EngineStatus {
            device: None,
            problem: Some(Problem::NoDevice),
            mtc: OutputState::Off,
            artnet: OutputState::Failed("no route".into()),
            virtual_midi: true,
            timecode_in: None,
            osc: Vec::new(),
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
        let open = EngineStatus {
            device: Some(OpenDevice {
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
                mtc: OutputState::Off,
                artnet: OutputState::Off,
                virtual_midi: false,
                timecode_in: None,
                osc: Vec::new(),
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
        assert_eq!(code(Problem::Media("bad".into())), ("media", "bad".into()));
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

    fn device(name: &str, channels: u16) -> OpenDevice {
        OpenDevice {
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
            routing_for(&routes, &device("Desk", 4)),
            [Engine::Mono, Engine::Mute, Engine::Ltc]
        );
        assert_eq!(
            routing_for(&routes, &device("Speakers", 4)),
            cuebo_engine::default_routing(4)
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
                "set_mtc",
                "set_routing"
            ]
        );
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
}
