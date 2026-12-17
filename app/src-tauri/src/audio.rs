//! The playback engine seen from the window: commands, events, and the settings it follows.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, OnceLock, PoisonError, RwLock};

use cuebo_engine::chase::{ChaseConfig, ChaseState, InputProblem, TimecodeSample, TimecodeSource};
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChaseMode, ChaseSetup, DeviceInfo, Driver, EndAction, Engine,
    EngineEvent, EngineStatus, InProblem, InterfaceInfo, Levels, MtcConfig, OpenDevice,
    OutputState, Problem, Status, TimecodeInStatus, TrackSpec, TransportState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use timecode::{FrameRate, Timecode};

use crate::awake::Awake;
use crate::settings::{self, ArtnetMode, InMode, InSource, Settings, TimecodeIn};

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
    fn set_timecode_in(&self, setup: Option<ChaseSetup>);
    fn set_chase(&self, config: ChaseConfig, mode: ChaseMode);
    fn close_timecode_in(&self);
    fn stop_chasing(&self);
    fn set_tracks(&self, tracks: Vec<TrackSpec>);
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
    fn set_tracks(&self, tracks: Vec<TrackSpec>) {
        Engine::set_tracks(self, tracks);
    }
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
    pub timecode_in: TimecodeInPayload,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimecodeInPayload {
    pub state: &'static str,
    pub rate: Option<&'static str>,
    pub timecode: Option<String>,
    pub problem: Option<&'static str>,
    pub other_track_id: Option<String>,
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
        driver: match state.driver {
            Driver::App => "app",
            Driver::Chase => "chase",
        },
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
        timecode_in: timecode_in_payload(status.timecode_in.as_ref()),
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
            open_input: Box::new(open_input),
        }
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
    })
}

/// Everything at start (`before` is `None`), then only what differs.
pub fn apply(host: &AudioHost, before: Option<&Settings>, after: &Settings) {
    let Some(engine) = host.engine() else {
        return;
    };
    let output = &after.audio_output;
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
pub fn midi_input_ports() -> Vec<String> {
    cuebo_engine::mtc_input_ports()
}

#[tauri::command]
pub fn engine_stop_chasing(host: State<'_, AudioHost>) {
    with_engine(&host, |engine| engine.stop_chasing());
}

pub fn set_tracks(host: &AudioHost, tracks: Vec<EngineTrack>) {
    let specs = tracks.into_iter().filter_map(track_spec).collect();
    with_engine(host, |engine| engine.set_tracks(specs));
}

/// The show's tracks, so the engine can name the one timecode coming in belongs to.
#[tauri::command]
pub fn engine_set_tracks(host: State<'_, AudioHost>, tracks: Vec<EngineTrack>) {
    set_tracks(&host, tracks);
}

#[tauri::command]
pub fn network_interfaces() -> Vec<NetworkInterfacePayload> {
    cuebo_engine::interfaces()
        .into_iter()
        .map(interface_payload)
        .collect()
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
    use serde_json::{json, Value};
    use settings::ChannelSource as Route;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        status: Mutex<Option<EngineStatus>>,
        routings: Mutex<Vec<Vec<cuebo_engine::ChannelSource>>>,
        artnet: Mutex<Vec<ArtnetConfig>>,
        nexts: Mutex<Vec<(Option<TrackSpec>, EndAction)>>,
        inputs: Mutex<Inputs>,
        /// The open source, kept as the engine keeps it.
        held: Mutex<Option<Box<dyn TimecodeSource>>>,
        chases: Mutex<Vec<(ChaseConfig, ChaseMode)>>,
        tracks: Mutex<Vec<Vec<TrackSpec>>>,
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
            json!({"seq": 3, "status": "playing", "trackId": "t1", "positionSamples": 4800, "sampleRate": 48000, "driver": "app"})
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
        };
        serde_json::to_value(timecode_in_payload(Some(&status))).unwrap()
    }

    #[test]
    fn the_timecode_in_status_has_the_contract_shape() {
        assert_eq!(
            serde_json::to_value(timecode_in_payload(None)).unwrap(),
            json!({"state": "off", "rate": null, "timecode": null, "problem": null, "otherTrackId": null})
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
            json!({"state": "locked", "rate": "25", "timecode": "01:00:00:03", "problem": null, "otherTrackId": null})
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
            json!({"state": "freewheel", "rate": "29.97", "timecode": "01:00:00;05", "problem": "otherTrack", "otherTrackId": "t2"})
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
            mtc: OutputState::Off,
            artnet: OutputState::Failed("no route".into()),
            virtual_midi: true,
            timecode_in: None,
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
                "set_routing",
                "set_timecode_in"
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
