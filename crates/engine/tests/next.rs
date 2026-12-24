//! The next track: decoded ahead, switched to at the end, told to the app and to the outputs.
//! The engine runs on its silent clock with real threads, so every wait is for an outcome.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, DeviceInfo, EndAction, Engine, EngineEvent, Loader, Media,
    MediaError, MediaInfo, MidiSink, MtcConfig, OpenDevice, PacketSink, Problem, Resume, Status,
    TrackSpec, TransportState,
};
use timecode::{FrameRate, Timecode};

const SR: u32 = 48_000;
const WAIT: Duration = Duration::from_secs(5);

type Events = Arc<Mutex<Vec<TransportState>>>;

/// Music made up on demand; a held file waits until the test lets it go.
#[derive(Default)]
struct Files {
    calls: Mutex<Vec<(String, Instant)>>,
    decoded: Mutex<Vec<String>>,
    cancelled: Mutex<Vec<String>>,
    held: Mutex<HashSet<String>>,
    broken: Mutex<HashSet<String>>,
    seconds: Mutex<HashMap<String, f64>>,
    loud: Mutex<HashSet<String>>,
}

impl Files {
    fn calls_for(&self, name: &str) -> Vec<Instant> {
        let calls = self.calls.lock().unwrap();
        calls
            .iter()
            .filter(|(file, _)| file == name)
            .map(|(_, at)| *at)
            .collect()
    }

    fn hold(&self, name: &str) {
        self.held.lock().unwrap().insert(name.into());
    }

    fn release(&self, name: &str) {
        self.held.lock().unwrap().remove(name);
    }
}

fn loader(files: &Arc<Files>) -> Loader {
    let files = files.clone();
    Arc::new(
        move |path: &Path, _: &[u16], rate: u32, cancel: &AtomicBool| {
            let name = path.to_string_lossy().into_owned();
            files
                .calls
                .lock()
                .unwrap()
                .push((name.clone(), Instant::now()));
            while files.held.lock().unwrap().contains(&name) && !cancel.load(Ordering::SeqCst) {
                sleep(Duration::from_millis(1));
            }
            if cancel.load(Ordering::SeqCst) {
                files.cancelled.lock().unwrap().push(name);
                return Err(MediaError::Cancelled);
            }
            if files.broken.lock().unwrap().contains(&name) {
                return Err(MediaError::Decode("broken".into()));
            }
            let seconds = files
                .seconds
                .lock()
                .unwrap()
                .get(&name)
                .copied()
                .unwrap_or(1.0);
            let len = (seconds * f64::from(rate)) as usize;
            let level = if files.loud.lock().unwrap().contains(&name) {
                0.5
            } else {
                0.0
            };
            let media = Media {
                sample_rate: rate,
                left: vec![level; len].into_boxed_slice(),
                right: vec![level; len].into_boxed_slice(),
            };
            let info = MediaInfo {
                sample_rate: SR,
                channels: 2,
                frames: (seconds * f64::from(SR)) as u64,
            };
            files.decoded.lock().unwrap().push(name);
            Ok((media, info))
        },
    )
}

fn offset(tc: &str) -> u64 {
    let rate = FrameRate::F30;
    Timecode::parse(tc, rate)
        .unwrap()
        .to_frame_number(rate)
        .unwrap()
}

fn track(files: &Files, id: &str, seconds: f64, pre_roll: f64, at: &str) -> TrackSpec {
    let file = format!("{id}.wav");
    files.seconds.lock().unwrap().insert(file.clone(), seconds);
    TrackSpec {
        id: id.into(),
        media: Some(file.into()),
        sample_rate: SR,
        frames: (seconds * f64::from(SR)) as u64,
        pre_roll_samples: (pre_roll * f64::from(SR)) as u64,
        rate: FrameRate::F30,
        offset_frames: offset(at),
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn start(files: &Arc<Files>) -> (Engine, Events) {
    start_on(files, None)
}

/// On the silent clock, or on `device` once it is opened.
fn start_on(files: &Arc<Files>, device: Option<Arc<Gated>>) -> (Engine, Events) {
    let events: Events = Arc::default();
    let sink = events.clone();
    let record = move |event| {
        if let EngineEvent::Transport(state) = event {
            sink.lock().unwrap().push(state);
        }
    };
    let Some(device) = device else {
        return (Engine::start_with(loader(files), record), events);
    };
    let devices: Arc<dyn Devices> = device;
    let engine = Engine::start_with_devices(
        loader(files),
        devices,
        StreamConfig::in_memory_only(),
        record,
    );
    engine.set_device(Some("gated"));
    assert!(engine.status().device.is_some(), "{:?}", engine.status());
    (engine, events)
}

const BLOCK: usize = 480;

/// A device at the test's own rate that stops asking for audio after the first block with
/// sound in it, until the test lets it go on.
struct Gated(Arc<Gate>);

struct Gate {
    pause_at: AtomicU64,
    paused: AtomicBool,
}

impl Gated {
    fn pausing_on_sound() -> Arc<Self> {
        Arc::new(Gated(Arc::new(Gate {
            pause_at: AtomicU64::new(u64::MAX - 1),
            paused: AtomicBool::new(false),
        })))
    }

    fn wait_paused(&self) {
        assert!(wait_until(|| self.0.paused.load(Ordering::SeqCst)));
    }

    fn release(&self) {
        self.0.pause_at.store(u64::MAX, Ordering::SeqCst);
    }
}

impl Gate {
    fn armed(&self) -> bool {
        self.pause_at.load(Ordering::SeqCst) == u64::MAX - 1
    }
}

struct Rendering {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Rendering {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Devices for Gated {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: None,
            name: "gated".into(),
            channels: 2,
            is_default: true,
        }]
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(SR, 2);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let shared = self.0.clone();
        let thread = std::thread::spawn(move || {
            let mut began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; BLOCK * 2];
            while !stopping.load(Ordering::SeqCst) {
                if clock >= shared.pause_at.load(Ordering::SeqCst) {
                    let held = Instant::now();
                    shared.paused.store(true, Ordering::SeqCst);
                    while clock >= shared.pause_at.load(Ordering::SeqCst)
                        && !stopping.load(Ordering::SeqCst)
                    {
                        // Still alive while held, so the engine does not give the device up.
                        beat.callback();
                        sleep(Duration::from_millis(1));
                    }
                    shared.paused.store(false, Ordering::SeqCst);
                    began += held.elapsed();
                    continue;
                }
                let due = began.elapsed().as_nanos() as u64 * u64::from(SR) / 1_000_000_000;
                while clock + BLOCK as u64 <= due && clock < shared.pause_at.load(Ordering::SeqCst)
                {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(SR);
                    renderer.render(&mut out, at);
                    beat.callback();
                    clock += BLOCK as u64;
                    if shared.armed() && out.iter().any(|sample| sample.abs() > 0.1) {
                        shared.pause_at.store(clock, Ordering::SeqCst);
                    }
                }
                sleep(Duration::from_millis(2));
            }
        });
        let running: Box<dyn Any> = Box::new(Rendering {
            stop,
            thread: Some(thread),
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: "gated".into(),
                channels: 2,
                sample_rate: SR,
            },
            health,
            stream: running,
        })
    }
}

fn wait_for(engine: &Engine, done: impl Fn(&TransportState) -> bool) -> TransportState {
    let until = Instant::now() + WAIT;
    loop {
        let state = engine.state();
        if done(&state) || Instant::now() > until {
            return state;
        }
        sleep(Duration::from_millis(2));
    }
}

fn wait_until(done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + WAIT;
    while !done() {
        if Instant::now() > until {
            return false;
        }
        sleep(Duration::from_millis(2));
    }
    true
}

/// Waits until the decode of `name` has reached the control thread.
fn decoded(files: &Files, name: &str) {
    assert!(wait_until(|| files
        .decoded
        .lock()
        .unwrap()
        .contains(&name.to_string())));
    // Its result is sent to the control thread just after the loader returns.
    sleep(Duration::from_millis(50));
}

/// Plays A into B and checks that B was decoded once and played from its first event.
fn plays_into_b_decoded_once(engine: &Engine, events: &Events, files: &Files, seq: u64) {
    engine.play(seq);
    let state = wait_for(engine, |state| on(state, "b", Status::Playing));
    assert!(on(&state, "b", Status::Playing), "{state:?}");
    let first_b = events
        .lock()
        .unwrap()
        .iter()
        .find(|state| state.track_id.as_deref() == Some("b"))
        .cloned()
        .unwrap();
    assert_eq!(first_b.status, Status::Playing, "{first_b:?}");
    assert_eq!(files.calls_for("b.wav").len(), 1);
}

fn on(state: &TransportState, id: &str, status: Status) -> bool {
    state.track_id.as_deref() == Some(id) && state.status == status
}

#[test]
fn play_next_reports_the_next_track_playing() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    let a = track(&files, "a", 0.3, 0.0, "01:00:00:00");
    let a_frames = a.frames as i64;
    engine.load(1, Some(a));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    engine.play(2);
    let state = wait_for(&engine, |state| {
        on(state, "b", Status::Playing) && state.position_samples > 4_800
    });
    assert!(on(&state, "b", Status::Playing), "{state:?}");
    let events = events.lock().unwrap();
    let b: Vec<&TransportState> = events
        .iter()
        .filter(|state| state.track_id.as_deref() == Some("b"))
        .collect();
    assert!(b.iter().all(|state| state.seq == 2), "{b:?}");
    assert_eq!(b[0].status, Status::Playing, "{b:?}");
    for pair in b.windows(2) {
        assert!(
            pair[1].position_samples >= pair[0].position_samples,
            "{b:?}"
        );
    }
    assert!(events
        .iter()
        .filter(|state| state.track_id.as_deref() == Some("a"))
        .all(|state| state.position_samples <= a_frames));
}

#[test]
fn advance_reports_the_next_track_stopped() {
    let files = Arc::new(Files::default());
    let (engine, _) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.1, "02:00:00:00")),
        EndAction::Advance,
    );
    engine.play(2);
    let state = wait_for(&engine, |state| on(state, "b", Status::Stopped));
    assert!(on(&state, "b", Status::Stopped), "{state:?}");
    assert_eq!((state.position_samples, state.seq), (-4_800, 2));
}

#[test]
fn the_next_track_is_decoded_before_the_end() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    assert!(wait_until(|| !files.calls_for("b.wav").is_empty()));
    let decoded = Instant::now();
    engine.play(2);
    let switched = wait_for(&engine, |state| on(state, "b", Status::Playing));
    assert!(on(&switched, "b", Status::Playing), "{switched:?}");
    // Ready in time, B plays from its first event on: no stop at its start.
    let first_b = events
        .lock()
        .unwrap()
        .iter()
        .find(|state| state.track_id.as_deref() == Some("b"))
        .cloned()
        .unwrap();
    assert_eq!(first_b.status, Status::Playing, "{first_b:?}");
    sleep(Duration::from_millis(100));
    let b = files.calls_for("b.wav");
    assert_eq!(b.len(), 1);
    assert!(b[0] <= decoded);
    assert_eq!(files.calls_for("a.wav").len(), 1);
}

#[test]
fn a_late_decode_still_moves_on_and_then_plays() {
    let files = Arc::new(Files::default());
    files.hold("b.wav");
    let (engine, events) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.1, "02:00:00:00")),
        EndAction::PlayNext,
    );
    engine.play(2);
    let stopped = wait_for(&engine, |state| on(state, "b", Status::Stopped));
    assert!(on(&stopped, "b", Status::Stopped), "{stopped:?}");
    assert_eq!(stopped.position_samples, -4_800);
    files.release("b.wav");
    let playing = wait_for(&engine, |state| on(state, "b", Status::Playing));
    assert!(on(&playing, "b", Status::Playing), "{playing:?}");
    assert_eq!(playing.seq, 2);
    let events = events.lock().unwrap();
    let first_stopped = events.iter().position(|s| on(s, "b", Status::Stopped));
    let first_playing = events.iter().position(|s| on(s, "b", Status::Playing));
    assert!(
        first_stopped.unwrap() < first_playing.unwrap(),
        "{events:?}"
    );
}

#[test]
fn a_broken_next_track_stops_at_its_start_and_says_why() {
    let files = Arc::new(Files::default());
    files.broken.lock().unwrap().insert("b.wav".into());
    let (engine, _) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.1, "02:00:00:00")),
        EndAction::PlayNext,
    );
    engine.play(2);
    let state = wait_for(&engine, |state| on(state, "b", Status::Stopped));
    assert!(on(&state, "b", Status::Stopped), "{state:?}");
    assert_eq!(state.position_samples, -4_800);
    assert!(wait_until(|| matches!(
        engine.status().problem,
        Some(Problem::Media(_))
    )));
}

#[test]
fn changing_the_next_track_cancels_its_decode() {
    let files = Arc::new(Files::default());
    files.hold("b.wav");
    let (engine, _) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    assert!(wait_until(|| !files.calls_for("b.wav").is_empty()));
    engine.set_next(
        Some(track(&files, "c", 1.0, 0.0, "03:00:00:00")),
        EndAction::PlayNext,
    );
    assert!(wait_until(|| files
        .cancelled
        .lock()
        .unwrap()
        .contains(&"b.wav".to_string())));
    assert!(wait_until(|| !files.calls_for("c.wav").is_empty()));
    engine.play(2);
    let state = wait_for(&engine, |state| on(state, "c", Status::Playing));
    assert!(on(&state, "c", Status::Playing), "{state:?}");
}

#[test]
fn a_load_clears_the_next_track() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    let c = track(&files, "c", 0.3, 0.0, "03:00:00:00");
    let c_frames = c.frames as i64;
    engine.load(3, Some(c));
    engine.play(4);
    wait_for(&engine, |state| on(state, "c", Status::Playing));
    let state = wait_for(&engine, |state| on(state, "c", Status::Stopped));
    assert!(on(&state, "c", Status::Stopped), "{state:?}");
    assert_eq!(state.position_samples, c_frames);
    sleep(Duration::from_millis(100));
    let events = events.lock().unwrap();
    assert!(
        events.iter().all(|s| s.track_id.as_deref() != Some("b")),
        "{events:?}"
    );
}

#[test]
fn a_load_with_its_next_track_plays_on_into_it() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.load_with_next(
        1,
        Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")),
        Some((
            track(&files, "b", 1.0, 0.0, "02:00:00:00"),
            EndAction::PlayNext,
        )),
    );
    plays_into_b_decoded_once(&engine, &events, &files, 2);
}

#[test]
fn a_load_with_a_stop_has_no_next_track() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.set_next(
        Some(track(&files, "c", 1.0, 0.0, "03:00:00:00")),
        EndAction::PlayNext,
    );
    let a = track(&files, "a", 0.3, 0.0, "01:00:00:00");
    let a_frames = a.frames as i64;
    engine.load_with_next(
        1,
        Some(a),
        Some((track(&files, "b", 1.0, 0.0, "02:00:00:00"), EndAction::Stop)),
    );
    engine.play(2);
    wait_for(&engine, |state| on(state, "a", Status::Playing));
    let state = wait_for(&engine, |state| on(state, "a", Status::Stopped));
    assert!(on(&state, "a", Status::Stopped), "{state:?}");
    assert_eq!(state.position_samples, a_frames);
    sleep(Duration::from_millis(100));
    let events = events.lock().unwrap();
    // A play waiting on the decode may be told before the audio side applies the load.
    let shown = events
        .iter()
        .skip_while(|s| s.track_id.is_none() && s.status == Status::Stopped);
    assert!(
        shown.clone().all(|s| s.track_id.as_deref() == Some("a")),
        "{events:?}"
    );
    assert!(shown.count() > 0, "{events:?}");
    assert!(files.calls_for("b.wav").is_empty());
}

#[test]
fn a_load_with_a_stop_cancels_the_decode_of_the_track_that_was_next() {
    let files = Arc::new(Files::default());
    files.hold("b.wav");
    let (engine, _) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    assert!(wait_until(|| !files.calls_for("b.wav").is_empty()));
    // With Stop there is no next track: nothing will play the music b was decoding.
    engine.load_with_next(
        2,
        Some(track(&files, "a", 0.3, 0.0, "01:00:10:00")),
        Some((track(&files, "b", 1.0, 0.0, "02:00:00:00"), EndAction::Stop)),
    );
    assert!(wait_until(|| files
        .cancelled
        .lock()
        .unwrap()
        .contains(&"b.wav".to_string())));
}

#[test]
fn the_current_track_decodes_before_the_next_one_its_load_carries() {
    let files = Arc::new(Files::default());
    files.hold("a.wav");
    let (engine, _) = start(&files);
    engine.load_with_next(
        1,
        Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")),
        Some((
            track(&files, "b", 1.0, 0.0, "02:00:00:00"),
            EndAction::PlayNext,
        )),
    );
    assert!(wait_until(|| !files.calls_for("a.wav").is_empty()));
    sleep(Duration::from_millis(100));
    assert!(files.calls_for("b.wav").is_empty());
    files.release("a.wav");
    assert!(wait_until(|| !files.calls_for("b.wav").is_empty()));
}

#[test]
fn reloading_the_current_track_with_its_next_keeps_the_next_tracks_music() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    let b = track(&files, "b", 1.0, 0.0, "02:00:00:00");
    engine.load_with_next(
        1,
        Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")),
        Some((b.clone(), EndAction::PlayNext)),
    );
    decoded(&files, "b.wav");
    files.hold("b.wav");
    // A new offset for A: the app loads it again with the same next track.
    engine.load_with_next(
        2,
        Some(track(&files, "a", 0.3, 0.0, "01:00:10:00")),
        Some((b, EndAction::PlayNext)),
    );
    plays_into_b_decoded_once(&engine, &events, &files, 3);
    assert_eq!(files.calls_for("a.wav").len(), 1);
}

#[test]
fn stop_does_not_decode_the_next_track() {
    let files = Arc::new(Files::default());
    let (engine, _) = start(&files);
    let a = track(&files, "a", 0.3, 0.0, "01:00:00:00");
    let a_frames = a.frames as i64;
    engine.load(1, Some(a));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::Stop,
    );
    engine.play(2);
    wait_for(&engine, |state| on(state, "a", Status::Playing));
    let state = wait_for(&engine, |state| on(state, "a", Status::Stopped));
    assert_eq!(state.position_samples, a_frames);
    assert!(files.calls_for("b.wav").is_empty());
}

#[test]
fn changing_the_next_tracks_offset_keeps_its_music() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    decoded(&files, "b.wav");
    // A later decode would hold B back: the switch would then stop at its start.
    files.hold("b.wav");
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.5, "02:00:30:00")),
        EndAction::PlayNext,
    );
    plays_into_b_decoded_once(&engine, &events, &files, 2);
}

#[test]
fn reloading_the_current_track_keeps_the_next_tracks_music() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    let b = track(&files, "b", 1.0, 0.0, "02:00:00:00");
    engine.set_next(Some(b.clone()), EndAction::PlayNext);
    decoded(&files, "b.wav");
    files.hold("b.wav");
    // A new offset for A: the app loads it again, then sets the next track again.
    engine.load(2, Some(track(&files, "a", 0.3, 0.0, "01:00:10:00")));
    engine.set_next(Some(b), EndAction::PlayNext);
    plays_into_b_decoded_once(&engine, &events, &files, 3);
    assert_eq!(files.calls_for("a.wav").len(), 1);
}

#[test]
fn turning_the_end_action_off_and_on_keeps_the_next_tracks_music() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    let b = track(&files, "b", 1.0, 0.0, "02:00:00:00");
    engine.set_next(Some(b.clone()), EndAction::PlayNext);
    decoded(&files, "b.wav");
    files.hold("b.wav");
    engine.set_next(Some(b.clone()), EndAction::Stop);
    engine.set_next(Some(b), EndAction::PlayNext);
    plays_into_b_decoded_once(&engine, &events, &files, 2);
}

#[test]
fn the_kept_music_goes_when_another_file_is_next() {
    let files = Arc::new(Files::default());
    let (engine, _) = start(&files);
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    let b = track(&files, "b", 1.0, 0.0, "02:00:00:00");
    engine.set_next(Some(b.clone()), EndAction::PlayNext);
    decoded(&files, "b.wav");
    engine.set_next(
        Some(track(&files, "c", 1.0, 0.0, "03:00:00:00")),
        EndAction::PlayNext,
    );
    decoded(&files, "c.wav");
    // B's music was let go for C's, so B is decoded again.
    engine.set_next(Some(b), EndAction::PlayNext);
    assert!(wait_until(|| files.calls_for("b.wav").len() == 2));
}

type Sent = Arc<Mutex<Vec<Vec<u8>>>>;

struct Recorder(Sent);

impl MidiSink for Recorder {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().push(bytes.to_vec());
        Ok(())
    }
}

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.0.lock().unwrap().push(packet.to_vec());
        Ok(())
    }
}

/// Plays A into B and gives what the output sent by then.
fn play_into_b(set_output: impl FnOnce(&Engine, Sent)) -> Vec<Vec<u8>> {
    let files = Arc::new(Files::default());
    let (engine, _) = start(&files);
    let sent: Sent = Arc::default();
    set_output(&engine, sent.clone());
    // A sender held back for all of A sends nothing of it: 0.3 s was short enough for that.
    engine.load(1, Some(track(&files, "a", 1.0, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 1.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    engine.play(2);
    wait_for(&engine, |state| {
        on(state, "b", Status::Playing) && state.position_samples > 9_600
    });
    drop(engine);
    let sent = sent.lock().unwrap().clone();
    sent
}

#[test]
fn mtc_sends_a_full_frame_at_the_switch() {
    let sent = play_into_b(|engine, sent| {
        engine.set_mtc_with(
            MtcConfig {
                enabled: true,
                port: None,
                offset_frames: 0,
            },
            Box::new(Recorder(sent)),
        );
    });
    // F0 7F 7F 01 01 hh mm ss ff F7, the rate in the top bits of hh.
    let full = |message: &Vec<u8>| message.len() == 10 && message[0] == 0xF0;
    let b = sent
        .iter()
        .position(|message| full(message) && message[5] & 0x1F == 2)
        .expect("a full frame of B");
    assert_eq!(&sent[b][6..9], &[0, 0, 0], "{:?}", sent[b]);
    let running = sent
        .iter()
        .position(|message| message[0] == 0xF1)
        .expect("quarter frames of A");
    // Once A runs, only its quarter frames until B's full frame; then nothing of A.
    assert!(running < b);
    assert!(sent[running..b].iter().all(|message| message[0] == 0xF1));
    assert!(sent[b..]
        .iter()
        .all(|message| !full(message) || message[5] & 0x1F == 2));
}

#[test]
fn artnet_follows_the_switch() {
    let sent = play_into_b(|engine, sent| {
        engine.set_artnet_with(
            ArtnetConfig {
                enabled: true,
                interface: None,
                target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
                offset_frames: 0,
            },
            Box::new(Recorder(sent)),
        );
    });
    let frames: Vec<u32> = sent
        .iter()
        .map(|packet| {
            let [f, sec, min, h] = [packet[14], packet[15], packet[16], packet[17]].map(u32::from);
            ((h * 60 + min) * 60 + sec) * 30 + f
        })
        .collect();
    let b = sent
        .iter()
        .position(|packet| packet[17] == 2)
        .expect("a packet of B");
    assert_eq!(&sent[b][14..18], &[0, 0, 0, 2]);
    assert!(sent[..b].iter().any(|packet| packet[17] == 1));
    // Never back: A counts up to its end, then B from its start.
    for pair in frames.windows(2) {
        assert!(pair[1] >= pair[0], "{frames:?}");
    }
}

fn artnet_timecodes(sent: &Sent) -> Vec<(u32, u32, u32, u32)> {
    sent.lock()
        .unwrap()
        .iter()
        .map(|packet| {
            let [f, s, m, h] = [packet[14], packet[15], packet[16], packet[17]].map(u32::from);
            (h, m, s, f)
        })
        .collect()
}

/// B's new offset is 02:00:30:00, its old one 02:00:00:00, and B is four seconds long.
fn of_new_offset(&(h, m, s, _): &(u32, u32, u32, u32)) -> bool {
    (h, m) == (2, 0) && s >= 30
}

/// A into B with Art-Net recorded; `edit` runs while A plays, gives B new timing and says when.
/// Gives how many frames past B's new offset the first timecode with it is.
fn late_edit_of_b(
    device: Option<Arc<Gated>>,
    edit: impl FnOnce(&Engine, TrackSpec) -> Instant,
) -> u32 {
    let files = Arc::new(Files::default());
    files.loud.lock().unwrap().insert("b.wav".into());
    let (engine, events) = start_on(&files, device);
    let sent: Sent = Arc::default();
    engine.set_artnet_with(
        ArtnetConfig {
            enabled: true,
            interface: None,
            target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
            offset_frames: 0,
        },
        Box::new(Recorder(sent.clone())),
    );
    engine.load(1, Some(track(&files, "a", 0.3, 0.0, "01:00:00:00")));
    engine.set_next(
        Some(track(&files, "b", 4.0, 0.0, "02:00:00:00")),
        EndAction::PlayNext,
    );
    decoded(&files, "b.wav");
    engine.play(2);
    let edited = edit(&engine, track(&files, "b", 4.0, 0.0, "02:00:30:00"));

    assert!(
        wait_until(|| artnet_timecodes(&sent).iter().any(of_new_offset)),
        "B's new offset never reached Art-Net: {:?}",
        artnet_timecodes(&sent)
    );
    // Well before B ends, so not by going on from B to itself.
    assert!(
        edited.elapsed() < Duration::from_secs(1),
        "{:?}",
        edited.elapsed()
    );
    let state = engine.state();
    assert!(on(&state, "b", Status::Playing), "{state:?}");
    let timecodes = artnet_timecodes(&sent);
    let first_new = timecodes.iter().position(of_new_offset).unwrap();
    assert!(
        timecodes[first_new..].iter().all(of_new_offset),
        "{timecodes:?}"
    );
    // The music went on: B was neither decoded again nor started over.
    assert_eq!(files.calls_for("b.wav").len(), 1);
    let b: Vec<i64> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|state| state.track_id.as_deref() == Some("b"))
        .map(|state| state.position_samples)
        .collect();
    assert!(b.windows(2).all(|pair| pair[1] >= pair[0]), "{b:?}");
    assert!(b.iter().all(|&position| position >= 0), "{b:?}");
    let stops = events
        .lock()
        .unwrap()
        .iter()
        .filter(|state| state.track_id.as_deref() == Some("b") && state.status != Status::Playing)
        .count();
    assert_eq!(stops, 0);
    let (_, _, s, f) = timecodes[first_new];
    (s - 30) * 30 + f
}

#[test]
fn a_timing_edit_after_the_switch_reaches_the_playing_track() {
    let first = late_edit_of_b(None, |engine, b| {
        let second = i64::from(SR);
        let state = wait_for(engine, |state| {
            on(state, "b", Status::Playing) && state.position_samples >= second
        });
        assert!(on(&state, "b", Status::Playing), "{state:?}");
        engine.set_next(Some(b), EndAction::PlayNext);
        Instant::now()
    });
    // From where B was, a second in, not from its start. The outputs locate from the last
    // rendered block, which may trail the reported position by a frame or so.
    assert!(first >= 20, "{first}");
}

#[test]
fn a_late_timing_edit_reaches_the_track_after_the_switch() {
    // Held after the first block of B, so the audio side is on B with its old timing before the
    // new one can reach it.
    let gate = Gated::pausing_on_sound();
    let held = gate.clone();
    late_edit_of_b(Some(gate), move |engine, b| {
        held.wait_paused();
        engine.set_next(Some(b), EndAction::PlayNext);
        let edited = Instant::now();
        held.release();
        edited
    });
}

/// The app edits A before it hears that the engine is on B already: B plays on.
fn edit_of_a_once_on_b(change: fn(&mut TrackSpec), hold_b: bool) {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    let mut a = track(&files, "a", 0.3, 0.0, "01:00:00:00");
    let b = track(&files, "b", 4.0, 0.0, "02:00:00:00");
    if hold_b {
        files.hold("b.wav");
    }
    engine.load(1, Some(a.clone()));
    engine.set_next(Some(b.clone()), EndAction::PlayNext);
    engine.play(2);
    let state = wait_for(&engine, |state| state.track_id.as_deref() == Some("b"));
    assert_eq!(state.track_id.as_deref(), Some("b"), "{state:?}");
    change(&mut a);
    let resume = Resume {
        position_samples: 14_000,
        play: true,
    };
    engine.edit(4, a, Some((b, EndAction::PlayNext)), Some(resume));
    let state = wait_for(&engine, |state| state.seq == 4);
    assert_eq!(state.track_id.as_deref(), Some("b"), "{state:?}");
    files.release("b.wav");
    let state = wait_for(&engine, |state| {
        on(state, "b", Status::Playing) && state.position_samples > 4_800
    });
    assert!(on(&state, "b", Status::Playing), "{state:?}");
    assert_eq!(state.seq, 4, "{state:?}");
    let events = events.lock().unwrap();
    let from_b: Vec<_> = events
        .iter()
        .skip_while(|state| state.track_id.as_deref() != Some("b"))
        .collect();
    let stays = |state: &&TransportState| state.track_id.as_deref() == Some("b");
    assert!(from_b.iter().all(stays), "{from_b:?}");
    let steps = from_b.windows(2);
    assert!(
        { steps }.all(|pair| pair[1].position_samples >= pair[0].position_samples),
        "{from_b:?}"
    );
    assert_eq!(files.calls_for("b.wav").len(), 1);
}

#[test]
fn an_edit_of_the_track_before_leaves_the_next_track_playing() {
    let changes: [fn(&mut TrackSpec); 4] = [
        |a| a.offset_frames += 900,
        |a| a.ltc_channels = vec![1],
        |a| a.media = Some("other.wav".into()),
        |a| {
            a.offset_frames += 900;
            a.pre_roll_samples = 4_800;
        },
    ];
    for change in changes {
        edit_of_a_once_on_b(change, false);
    }
}

#[test]
fn an_edit_of_the_track_before_keeps_the_play_that_waits_for_the_next_music() {
    edit_of_a_once_on_b(|a| a.offset_frames += 900, true);
    edit_of_a_once_on_b(|a| a.ltc_channels = vec![1], true);
}

/// Its answer is the last step's: the app never takes the stop of the load for it.
#[test]
fn an_edit_with_new_music_plays_on_where_it_was() {
    let files = Arc::new(Files::default());
    let (engine, events) = start(&files);
    let mut a = track(&files, "a", 4.0, 0.0, "01:00:00:00");
    engine.load(1, Some(a.clone()));
    engine.play(2);
    wait_for(&engine, |state| state.position_samples > 4_800);
    a.ltc_channels = vec![1];
    let resume = |play| {
        Some(Resume {
            position_samples: 48_000,
            play,
        })
    };
    engine.edit(4, a.clone(), None, resume(true));
    let state = wait_for(&engine, |state| {
        state.seq == 4 && state.position_samples > 52_800
    });
    assert!(on(&state, "a", Status::Playing), "{state:?}");
    let told = events.lock().unwrap().clone();
    let answers: Vec<_> = told.iter().filter(|state| state.seq == 4).collect();
    assert!(
        answers.iter().all(|state| state.position_samples >= 48_000
            && (state.status == Status::Playing || state.play_pending)),
        "{answers:?}"
    );
    a.ltc_channels = vec![2];
    engine.edit(6, a, None, resume(false));
    let state = wait_for(&engine, |state| state.seq == 6);
    assert_eq!(state.position_samples, 48_000, "{state:?}");
    assert_ne!(state.status, Status::Playing, "{state:?}");
}
