//! The handle the app holds. Commands go through a control thread to the audio side in order;
//! music is decoded on threads of its own; what the transport does comes back as events.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use timecode::ltc::dbfs_to_amplitude;
use timecode::FrameRate;

use crate::core::{Command, Core, LoadedTrack, Snapshot, Status};
use crate::media::{load_media, Media, MediaError, MediaInfo};
use crate::route::{ChannelSource, MAX_CHANNELS};
use crate::silent::{Silent, SILENT_CHANNELS, SILENT_RATE};
use crate::timemap::{Anchor, SeqCell, Smoother, TimeMap};
use crate::units::{to_engine, to_track};

/// A track as the app describes it; positions in samples of the track's own rate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackSpec {
    pub id: String,
    pub media: Option<PathBuf>,
    pub sample_rate: u32,
    pub frames: u64,
    pub pre_roll_samples: u64,
    pub rate: FrameRate,
    pub offset_frames: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportState {
    pub seq: u64,
    pub status: Status,
    pub track_id: Option<String>,
    /// While playing, the sample being heard; otherwise where the transport stands.
    pub position_samples: i64,
    pub sample_rate: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    pub volume_db: f32,
    pub ltc_level_db: f32,
    pub ltc_muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub channels: u16,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDevice {
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NoDevice,
    DeviceOpen(String),
    DeviceLost(String),
    Media(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputState {
    Off,
    Running,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineStatus {
    /// None: the silent clock.
    pub device: Option<OpenDevice>,
    pub problem: Option<Problem>,
    pub mtc: OutputState,
    pub artnet: OutputState,
    pub virtual_midi: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineEvent {
    Transport(TransportState),
    Status(EngineStatus),
}

/// Decodes a file for the engine's rate; the flag asks it to give up.
pub type Loader =
    Arc<dyn Fn(&Path, u32, &AtomicBool) -> Result<(Media, MediaInfo), MediaError> + Send + Sync>;

/// Below this the music is off.
const SILENT_DB: f32 = -60.0;
const CONTROL_TICK: Duration = Duration::from_millis(10);
const PLAYING_REPORT: Duration = Duration::from_millis(50);
const COMMAND_QUEUE: usize = 1024;
/// Tracks the audio side may hand back at once; loads beyond it wait on the control thread.
const RETURN_QUEUE: usize = 64;

/// What the audio side publishes after every render, read without locks.
pub(crate) struct Shared {
    pub(crate) map: TimeMap,
    snapshot: SeqCell<5>,
}

/// The transport as the audio side left it, with how many loads it has applied.
#[derive(Clone, Copy)]
struct Applied {
    snapshot: Snapshot,
    loads: u64,
}

impl Shared {
    fn new() -> Shared {
        Shared {
            map: TimeMap::default(),
            snapshot: SeqCell::new([0; 5]),
        }
    }

    fn publish(&self, snapshot: Snapshot, loads: u64) {
        let status = match snapshot.status {
            Status::Stopped => 0,
            Status::Playing => 1,
            Status::Paused => 2,
        };
        self.snapshot.write([
            snapshot.seq,
            status,
            snapshot.position as u64,
            snapshot.generation,
            loads,
        ]);
    }

    fn read(&self) -> Applied {
        let [seq, status, position, generation, loads] = self.snapshot.read();
        let status = match status {
            1 => Status::Playing,
            2 => Status::Paused,
            _ => Status::Stopped,
        };
        Applied {
            snapshot: Snapshot {
                seq,
                status,
                position: position as i64,
                generation,
            },
            loads,
        }
    }
}

/// The audio side, run by the device callback or the silent clock.
pub(crate) struct Renderer {
    core: Core,
    commands: HeapCons<Command>,
    returns: HeapProd<Arc<LoadedTrack>>,
    /// Every state a command or the end leads to, so none is missed between two reports.
    changes: HeapProd<Applied>,
    shared: Arc<Shared>,
    loads: u64,
}

impl Renderer {
    /// `heard_at`: when the first frame of `out` reaches the listener, in nanoseconds from the
    /// engine's epoch.
    pub(crate) fn render(&mut self, out: &mut [f32], heard_at: u64) {
        while let Some(command) = self.commands.try_pop() {
            if matches!(command, Command::Load { .. }) {
                self.loads += 1;
            }
            let transport = !matches!(command, Command::Routing(_) | Command::Gains { .. });
            if let Some(old) = self.core.apply(command) {
                // Room is kept for every track sent, so the track is never freed here.
                let _ = self.returns.try_push(old);
            }
            if transport {
                self.record();
            }
        }
        let before = self.core.snapshot();
        self.shared.map.publish(Anchor {
            position: before.position,
            at_nanos: heard_at,
            playing: before.status == Status::Playing,
            generation: before.generation,
        });
        self.core.render(out);
        let after = self.core.snapshot();
        if after.status != before.status {
            self.record();
        }
        self.shared.publish(after, self.loads);
    }

    fn record(&mut self) {
        let applied = Applied {
            snapshot: self.core.snapshot(),
            loads: self.loads,
        };
        // When full the control thread is far behind and reports the latest state instead.
        let _ = self.changes.try_push(applied);
    }
}

enum Message {
    Load(u64, Option<TrackSpec>),
    Play(u64),
    Pause(u64),
    Seek(u64, i64),
    ReturnToStart(u64, bool),
    Routing([ChannelSource; MAX_CHANNELS]),
    Levels(Levels),
    Loaded {
        id: u64,
        result: Result<(Media, MediaInfo), MediaError>,
    },
    Shutdown,
}

struct Public {
    state: Mutex<TransportState>,
    status: Mutex<EngineStatus>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Engine {
    messages: Sender<Message>,
    public: Arc<Public>,
    control: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts on the silent clock.
    pub fn start(events: impl Fn(EngineEvent) + Send + 'static) -> Engine {
        Engine::start_with(Arc::new(load_media), events)
    }

    pub fn start_with(loader: Loader, events: impl Fn(EngineEvent) + Send + 'static) -> Engine {
        let (messages, inbox) = mpsc::channel();
        let status = EngineStatus {
            device: None,
            problem: None,
            mtc: OutputState::Off,
            artnet: OutputState::Off,
            virtual_midi: false,
        };
        let public = Arc::new(Public {
            state: Mutex::new(TransportState {
                seq: 0,
                status: Status::Stopped,
                track_id: None,
                position_samples: 0,
                sample_rate: SILENT_RATE,
            }),
            status: Mutex::new(status.clone()),
        });
        let mut control = Control::new(
            loader,
            Box::new(events),
            messages.clone(),
            inbox,
            public.clone(),
            status,
        );
        let control = thread::Builder::new()
            .name("cuebo-control".into())
            .spawn(move || control.run())
            .ok();
        Engine {
            messages,
            public,
            control,
        }
    }

    fn send(&self, message: Message) {
        // Fails only once the control thread is gone, when there is nothing left to tell.
        let _ = self.messages.send(message);
    }

    pub fn load(&self, seq: u64, track: Option<TrackSpec>) {
        self.send(Message::Load(seq, track));
    }

    pub fn play(&self, seq: u64) {
        self.send(Message::Play(seq));
    }

    pub fn pause(&self, seq: u64) {
        self.send(Message::Pause(seq));
    }

    pub fn seek(&self, seq: u64, position_samples: i64) {
        self.send(Message::Seek(seq, position_samples));
    }

    pub fn set_return_to_start(&self, seq: u64, enabled: bool) {
        self.send(Message::ReturnToStart(seq, enabled));
    }

    /// Missing channels are muted, channels past the last one the engine drives are dropped.
    pub fn set_routing(&self, map: &[ChannelSource]) {
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        for (slot, &route) in routes.iter_mut().zip(map) {
            *slot = route;
        }
        self.send(Message::Routing(routes));
    }

    pub fn set_levels(&self, levels: Levels) {
        self.send(Message::Levels(levels));
    }

    pub fn state(&self) -> TransportState {
        lock(&self.public.state).clone()
    }

    pub fn status(&self) -> EngineStatus {
        lock(&self.public.status).clone()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Message::Shutdown);
        if let Some(control) = self.control.take() {
            let _ = control.join();
        }
    }
}

fn gains(levels: Levels) -> (f32, f32) {
    let music = if levels.volume_db > SILENT_DB {
        10f32.powf(levels.volume_db.min(0.0) / 20.0)
    } else {
        0.0
    };
    let ltc = if levels.ltc_muted || !levels.ltc_level_db.is_finite() {
        0.0
    } else {
        dbfs_to_amplitude(levels.ltc_level_db.min(0.0))
    };
    (music, ltc)
}

/// What the control thread needs to report positions of a track the audio side holds.
struct View {
    id: String,
    rate: u32,
    /// Engine and track samples of the ends, kept as pairs so they come back exact.
    pre_roll: (i64, i64),
    frames: (i64, i64),
}

struct Loading {
    id: u64,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
}

struct Cached {
    path: PathBuf,
    engine_rate: u32,
    file_rate: u32,
    media: Arc<Media>,
}

struct Control {
    loader: Loader,
    events: Box<dyn Fn(EngineEvent) + Send>,
    messages: Sender<Message>,
    inbox: Receiver<Message>,
    public: Arc<Public>,
    epoch: Instant,
    shared: Arc<Shared>,
    commands: HeapProd<Command>,
    returns: HeapCons<Arc<LoadedTrack>>,
    changes: HeapCons<Applied>,
    backlog: VecDeque<Command>,
    /// Tracks sent that the audio side may still hand back.
    outstanding: usize,
    silent: Option<Silent>,
    engine_rate: u32,
    smoother: Smoother,
    generation_start: i64,
    /// Seq of the last transport command sent to the audio side.
    sent_seq: u64,
    spec: Option<TrackSpec>,
    view: Option<Arc<View>>,
    /// The view of every load sent, by its number, until the audio side has applied it.
    views: VecDeque<(u64, Option<Arc<View>>)>,
    loads_sent: u64,
    /// The last seek of the current track, as (load number, engine, track) samples.
    seek: Option<(u64, i64, i64)>,
    loading: Option<Loading>,
    load_ids: u64,
    waiting_play: Option<u64>,
    cache: Option<Cached>,
    status: EngineStatus,
    /// Starts as the state the engine starts in, which is no change to report.
    reported: Option<TransportState>,
    reported_at: Instant,
    floor: (u64, i64),
}

impl Control {
    fn new(
        loader: Loader,
        events: Box<dyn Fn(EngineEvent) + Send>,
        messages: Sender<Message>,
        inbox: Receiver<Message>,
        public: Arc<Public>,
        status: EngineStatus,
    ) -> Control {
        let epoch = Instant::now();
        let reported = Some(lock(&public.state).clone());
        let shared = Arc::new(Shared::new());
        let (commands, audio_commands) = HeapRb::<Command>::new(COMMAND_QUEUE).split();
        let (audio_returns, returns) = HeapRb::<Arc<LoadedTrack>>::new(RETURN_QUEUE).split();
        let (audio_changes, changes) = HeapRb::<Applied>::new(COMMAND_QUEUE).split();
        let renderer = Renderer {
            core: Core::new(SILENT_RATE, SILENT_CHANNELS),
            commands: audio_commands,
            returns: audio_returns,
            changes: audio_changes,
            shared: shared.clone(),
            loads: 0,
        };
        Control {
            loader,
            events,
            messages,
            inbox,
            epoch,
            silent: Silent::start(renderer, epoch).ok(),
            shared,
            commands,
            returns,
            changes,
            backlog: VecDeque::new(),
            outstanding: 0,
            engine_rate: SILENT_RATE,
            smoother: Smoother::new(SILENT_RATE),
            generation_start: 0,
            sent_seq: 0,
            spec: None,
            view: None,
            views: VecDeque::new(),
            loads_sent: 0,
            seek: None,
            loading: None,
            load_ids: 0,
            waiting_play: None,
            cache: None,
            reported,
            public,
            status,
            reported_at: epoch,
            floor: (u64::MAX, 0),
        }
    }

    fn run(&mut self) {
        let mut next_tick = Instant::now();
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(wait) {
                Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next_tick {
                self.tick();
                next_tick = Instant::now() + CONTROL_TICK;
            }
        }
        self.shut_down();
    }

    fn shut_down(&mut self) {
        if let Some(loading) = self.loading.take() {
            loading.cancel.store(true, Ordering::Relaxed);
        }
        self.backlog.clear();
        self.send(Command::Halt);
        if let Some(silent) = self.silent.take() {
            drop(silent.stop());
        }
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Load(seq, spec) => self.load(seq, spec),
            Message::Play(seq) => {
                if self.loading.is_some() {
                    self.waiting_play = Some(seq);
                } else {
                    self.sent_seq = seq;
                    self.send(Command::Play { seq });
                }
            }
            Message::Pause(seq) => {
                self.waiting_play = None;
                self.sent_seq = seq;
                self.send(Command::Pause { seq });
            }
            Message::Seek(seq, position) => {
                self.sent_seq = seq;
                let position = match &self.view {
                    Some(view) => {
                        let engine = to_engine(position, view.rate, self.engine_rate);
                        self.seek = Some((self.loads_sent, engine, position));
                        engine
                    }
                    None => position,
                };
                self.send(Command::Seek { seq, position });
            }
            Message::ReturnToStart(seq, enabled) => {
                self.sent_seq = seq;
                self.send(Command::ReturnToStart { seq, enabled });
            }
            Message::Routing(routes) => self.send(Command::Routing(routes)),
            Message::Levels(levels) => {
                let (music, ltc) = gains(levels);
                self.send(Command::Gains { music, ltc });
            }
            Message::Loaded { id, result } => self.loaded(id, result),
            Message::Shutdown => {}
        }
    }

    fn load(&mut self, seq: u64, spec: Option<TrackSpec>) {
        self.sent_seq = seq;
        self.waiting_play = None;
        if matches!(self.status.problem, Some(Problem::Media(_))) {
            self.set_problem(None);
        }
        let Some(mut spec) = spec else {
            self.cancel_loading();
            self.spec = None;
            self.view = None;
            self.send_load(None, None);
            return;
        };
        if spec.sample_rate == 0 {
            self.set_problem(Some(Problem::Media("the track has no sample rate".into())));
            spec.sample_rate = self.engine_rate;
            spec.media = None;
        }
        let engine = |samples: u64| to_engine(samples as i64, spec.sample_rate, self.engine_rate);
        let view = Arc::new(View {
            id: spec.id.clone(),
            rate: spec.sample_rate,
            pre_roll: (
                -engine(spec.pre_roll_samples),
                -(spec.pre_roll_samples as i64),
            ),
            frames: (engine(spec.frames), spec.frames as i64),
        });
        let mut media = None;
        match spec.media.clone() {
            None => self.cancel_loading(),
            Some(path) => match self
                .cache
                .as_ref()
                .filter(|cached| cached.path == path && cached.engine_rate == self.engine_rate)
                .map(|cached| (cached.file_rate, cached.media.clone()))
            {
                Some((file_rate, cached)) => {
                    self.cancel_loading();
                    if file_rate == spec.sample_rate {
                        media = Some(cached);
                    } else {
                        self.set_problem(Some(rate_problem(file_rate, spec.sample_rate)));
                    }
                }
                None => {
                    let same = self
                        .loading
                        .as_ref()
                        .is_some_and(|loading| loading.path == path);
                    if !same {
                        self.cancel_loading();
                        // Two tracks of music held while a third decodes is too much memory.
                        self.cache = None;
                        self.start_loading(path);
                    }
                }
            },
        }
        self.spec = Some(spec);
        self.view = Some(view.clone());
        self.seek = None;
        self.send_load(Some(view), media);
    }

    fn send_load(&mut self, view: Option<Arc<View>>, media: Option<Arc<Media>>) {
        let track = match (&self.spec, &view) {
            (Some(spec), Some(view)) => Some(Arc::new(LoadedTrack {
                id: spec.id.clone(),
                media,
                frames: view.frames.0,
                pre_roll: -view.pre_roll.0,
                rate: spec.rate,
                offset_frames: spec.offset_frames,
            })),
            _ => None,
        };
        self.loads_sent += 1;
        self.views.push_back((self.loads_sent, view));
        let seq = self.sent_seq;
        self.send(Command::Load { seq, track });
    }

    fn cancel_loading(&mut self) {
        if let Some(loading) = self.loading.take() {
            loading.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn start_loading(&mut self, path: PathBuf) {
        self.load_ids += 1;
        let id = self.load_ids;
        let cancel = Arc::new(AtomicBool::new(false));
        let (loader, messages, rate) =
            (self.loader.clone(), self.messages.clone(), self.engine_rate);
        let (file, flag) = (path.clone(), cancel.clone());
        let started = thread::Builder::new()
            .name("cuebo-load".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| loader(&file, rate, &flag)))
                    .unwrap_or_else(|_| Err(MediaError::Decode("the decoder failed".into())));
                let _ = messages.send(Message::Loaded { id, result });
            });
        match started {
            Ok(_) => self.loading = Some(Loading { id, path, cancel }),
            Err(error) => self.set_problem(Some(Problem::Media(error.to_string()))),
        }
    }

    fn loaded(&mut self, id: u64, result: Result<(Media, MediaInfo), MediaError>) {
        let current = self
            .loading
            .as_ref()
            .is_some_and(|loading| loading.id == id);
        if !current {
            return;
        }
        let Some(loading) = self.loading.take() else {
            return;
        };
        let waiting = self.waiting_play.take();
        let (media, info) = match result {
            Ok(loaded) => loaded,
            Err(MediaError::Cancelled) => return,
            Err(error) => {
                self.set_problem(Some(Problem::Media(error.to_string())));
                return;
            }
        };
        let media = Arc::new(media);
        self.cache = Some(Cached {
            path: loading.path,
            engine_rate: self.engine_rate,
            file_rate: info.sample_rate,
            media: media.clone(),
        });
        let Some(spec_rate) = self.spec.as_ref().map(|spec| spec.sample_rate) else {
            return;
        };
        if info.sample_rate != spec_rate {
            self.set_problem(Some(rate_problem(info.sample_rate, spec_rate)));
            return;
        }
        let last_seek = self.seek;
        self.send_load(self.view.clone(), Some(media));
        if let Some((_, engine, track)) = last_seek {
            self.seek = Some((self.loads_sent, engine, track));
            let seq = self.sent_seq;
            self.send(Command::Seek {
                seq,
                position: engine,
            });
        }
        if let Some(seq) = waiting {
            self.sent_seq = self.sent_seq.max(seq);
            let seq = self.sent_seq;
            self.send(Command::Play { seq });
        }
    }

    fn set_problem(&mut self, problem: Option<Problem>) {
        if self.status.problem == problem {
            return;
        }
        self.status.problem = problem;
        *lock(&self.public.status) = self.status.clone();
        (self.events)(EngineEvent::Status(self.status.clone()));
    }

    fn send(&mut self, command: Command) {
        self.backlog.push_back(command);
        self.flush();
    }

    fn flush(&mut self) {
        while let Some(command) = self.backlog.pop_front() {
            let carries_track = matches!(command, Command::Load { track: Some(_), .. });
            if carries_track && self.outstanding >= RETURN_QUEUE {
                self.backlog.push_front(command);
                return;
            }
            match self.commands.try_push(command) {
                Ok(()) => self.outstanding += usize::from(carries_track),
                Err(command) => {
                    self.backlog.push_front(command);
                    return;
                }
            }
        }
    }

    fn tick(&mut self) {
        while let Some(old) = self.returns.try_pop() {
            self.outstanding -= 1;
            drop(old);
        }
        self.flush();
        while let Some(change) = self.changes.try_pop() {
            let view = self.view_of(change.loads);
            let state = self.state(view.as_deref(), change, change.snapshot.position);
            self.report(state, false);
        }
        let applied = self.shared.read();
        let anchor = self.shared.map.read();
        let restarted = self.smoother.generation() != Some(anchor.generation);
        self.smoother.update(anchor);
        if restarted {
            self.generation_start = anchor.position;
        }
        let view = self.view_of(applied.loads);
        let snapshot = applied.snapshot;
        let mut position = snapshot.position;
        if snapshot.status == Status::Playing
            && self.smoother.generation() == Some(snapshot.generation)
        {
            let now = self.epoch.elapsed().as_nanos() as u64;
            let heard = self.smoother.position_at(now);
            position = heard.clamp(self.generation_start.min(position), position);
            if self.floor.0 == snapshot.generation {
                position = position.max(self.floor.1);
            }
            self.floor = (snapshot.generation, position);
        }
        let state = self.state(view.as_deref(), applied, position);
        self.report(state.clone(), true);
        *lock(&self.public.state) = state;
    }

    /// The view of the track the audio side has after `loads` loads.
    fn view_of(&mut self, loads: u64) -> Option<Arc<View>> {
        while self.views.len() > 1 && self.views[0].0 < loads {
            self.views.pop_front();
        }
        self.views
            .front()
            .filter(|(number, _)| *number == loads)
            .and_then(|(_, view)| view.clone())
    }

    fn state(&self, view: Option<&View>, applied: Applied, position: i64) -> TransportState {
        TransportState {
            seq: applied.snapshot.seq,
            status: applied.snapshot.status,
            track_id: view.map(|view| view.id.clone()),
            position_samples: self.to_track(view, applied.loads, position),
            sample_rate: view.map_or(self.engine_rate, |view| view.rate),
        }
    }

    /// Sends `state` if it differs from the last one sent, or, when `periodic`, if it is time.
    fn report(&mut self, state: TransportState, periodic: bool) {
        let changed = self.reported.as_ref().is_none_or(|last| {
            last.seq != state.seq || last.status != state.status || last.track_id != state.track_id
        });
        let due = periodic
            && state.status == Status::Playing
            && self.reported_at.elapsed() >= PLAYING_REPORT;
        if changed || due {
            self.reported = Some(state.clone());
            self.reported_at = Instant::now();
            (self.events)(EngineEvent::Transport(state));
        }
    }

    fn to_track(&self, view: Option<&View>, loads: u64, position: i64) -> i64 {
        let Some(view) = view else {
            return position;
        };
        if position == view.pre_roll.0 {
            return view.pre_roll.1;
        }
        if position == view.frames.0 {
            return view.frames.1;
        }
        if let Some((number, engine, track)) = self.seek {
            if number <= loads && engine == position {
                return track;
            }
        }
        to_track(position, view.rate, self.engine_rate)
    }
}

fn rate_problem(file_rate: u32, track_rate: u32) -> Problem {
    Problem::Media(format!(
        "the file is {file_rate} Hz but the track says {track_rate} Hz"
    ))
}
