//! The transport states told while the audio side renders: never back to one told before.

use std::any::Any;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::{
    DeviceInfo, Engine, EngineEvent, Loader, Media, MediaInfo, OpenDevice, Problem, Status,
    StreamConfig, TrackSpec, TransportState,
};
use timecode::FrameRate;

const RATE: u32 = 48_000;
const SECONDS: usize = 60;
/// A second a block: each render takes long enough for the control thread to read in it.
const BLOCK: usize = 48_000;

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

/// Renders its blocks one after another, far faster than they are heard.
#[derive(Default)]
struct Racing {
    /// Callbacks stop while set, as a device that hangs.
    stalled: Arc<AtomicBool>,
}

impl Devices for Racing {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: None,
            name: "racing".into(),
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
        let mut renderer = make(RATE, 2);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat, stalled) = (stop.clone(), health.clone(), self.stalled.clone());
        let thread = std::thread::spawn(move || {
            let mut out = vec![0.0; BLOCK * 2];
            while !stopping.load(Ordering::SeqCst) {
                if stalled.load(Ordering::SeqCst) {
                    sleep(Duration::from_millis(2));
                    continue;
                }
                // As cpal's callback does: counted when it starts, before the render.
                beat.callback();
                sleep(Duration::from_millis(1));
                renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
                sleep(Duration::from_millis(2));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: "racing".into(),
                channels: 2,
                sample_rate: RATE,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        })
    }
}

fn loader() -> Loader {
    gated_loader(Arc::default())
}

/// Track "b" is read only once `held` is cleared.
fn gated_loader(held: Arc<AtomicBool>) -> Loader {
    Arc::new(
        move |path: &Path, _: &[u16], rate: u32, cancel: &AtomicBool| {
            while path.ends_with("b.wav")
                && held.load(Ordering::SeqCst)
                && !cancel.load(Ordering::SeqCst)
            {
                sleep(Duration::from_millis(2));
            }
            let len = rate as usize * SECONDS;
            let media = Media {
                sample_rate: rate,
                left: vec![0.0; len].into_boxed_slice(),
                right: vec![0.0; len].into_boxed_slice(),
            };
            let info = MediaInfo {
                sample_rate: RATE,
                channels: 2,
                frames: (RATE as usize * SECONDS) as u64,
            };
            Ok((media, info))
        },
    )
}

fn spec() -> TrackSpec {
    spec_of("a")
}

fn spec_of(id: &str) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: RATE,
        frames: (RATE as usize * SECONDS) as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < until, "waited too long for {what}");
        sleep(Duration::from_millis(2));
    }
}

/// The engine on a racing device, with every transport state it tells.
fn started(racing: Arc<Racing>) -> (Engine, Arc<Mutex<Vec<TransportState>>>) {
    started_with(racing, loader())
}

fn started_with(racing: Arc<Racing>, loader: Loader) -> (Engine, Arc<Mutex<Vec<TransportState>>>) {
    let told: Arc<Mutex<Vec<TransportState>>> = Arc::default();
    let sink = told.clone();
    let engine = Engine::start_with_devices(
        loader,
        racing,
        StreamConfig::in_memory_only(),
        move |event| {
            if let EngineEvent::Transport(state) = event {
                sink.lock().unwrap().push(state);
            }
        },
    );
    engine.set_device(Some("racing"));
    engine.load(1, Some(spec()));
    wait_until("the load", || engine.state().track_id.is_some());
    (engine, told)
}

fn assert_never_back(told: &[TransportState]) {
    let first = told
        .iter()
        .position(|state| state.track_id.is_some())
        .unwrap();
    for (before, state) in told.iter().zip(&told[1..]) {
        assert!(state.seq >= before.seq, "{before:?} then {state:?}");
    }
    assert!(
        told[first..].iter().all(|state| state.track_id.is_some()),
        "{told:?}"
    );
}

#[test]
fn the_states_told_never_go_back() {
    let (engine, told) = started(Arc::default());
    let mut seq = 1;
    for _ in 0..30 {
        seq += 1;
        engine.play(seq);
        sleep(Duration::from_millis(8));
        seq += 1;
        engine.pause(seq);
        sleep(Duration::from_millis(8));
        seq += 1;
        engine.seek(seq, 0);
        sleep(Duration::from_millis(4));
    }
    wait_until("the last seek", || engine.state().seq == seq);
    assert_ne!(engine.state().status, Status::Playing);
    assert_never_back(&told.lock().unwrap());
}

/// Sent while the device hangs, the commands are told on the line at once; when it calls back
/// and applies them, what it applied is older than what was told.
#[test]
fn the_states_told_never_go_back_when_the_device_hangs_and_calls_back() {
    let racing = Arc::new(Racing::default());
    let (engine, told) = started(racing.clone());
    engine.play(2);
    wait_until("the play", || engine.state().status == Status::Playing);
    racing.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(150));
    engine.pause(3);
    sleep(Duration::from_millis(20));
    engine.seek(4, 0);
    sleep(Duration::from_millis(20));
    engine.play(5);
    sleep(Duration::from_millis(20));
    racing.stalled.store(false, Ordering::SeqCst);
    wait_until("the last play", || engine.state().seq == 5);
    sleep(Duration::from_millis(100));
    assert_never_back(&told.lock().unwrap());
}

/// A Pause sent while the device hangs is told on the line it turned, with its own seq: not with
/// the older one of the Pause the core stands on.
#[test]
fn a_pause_while_the_device_hangs_is_told_with_its_own_seq() {
    let racing = Arc::new(Racing::default());
    let (engine, told) = started(racing.clone());
    engine.play(2);
    wait_until("the play", || engine.state().status == Status::Playing);
    engine.pause(3);
    wait_until("the pause", || engine.state().seq == 3);
    racing.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(150));
    engine.play(4);
    sleep(Duration::from_millis(20));
    engine.pause(5);
    // Waited for, not slept: a test thread that wakes late is no reason to fail it.
    let paused = Instant::now();
    while engine.state().seq != 5 && paused.elapsed() < Duration::from_secs(1) {
        sleep(Duration::from_millis(2));
    }
    let state = engine.state();
    let told_by = paused.elapsed();
    assert_eq!(
        state.seq, 5,
        "not told in {told_by:?} while it hangs: {state:?}"
    );
    racing.stalled.store(false, Ordering::SeqCst);
    wait_until("the last pause", || engine.state().seq == 5);
    sleep(Duration::from_millis(100));
    assert_never_back(&told.lock().unwrap());
}

/// A Play that waits for its track's music is sent once the music is read. Sent while the device
/// hangs, past the line a Pause turned, it is not told as that line's, Paused with the Play's seq;
/// nor is the core's state before that Pause told after it.
#[test]
fn a_play_that_waited_for_its_music_while_the_device_hangs_is_told_as_the_core_takes_it() {
    let racing = Arc::new(Racing::default());
    let held = Arc::new(AtomicBool::new(true));
    let (engine, told) = started_with(racing.clone(), gated_loader(held.clone()));
    engine.play(2);
    wait_until("the play", || engine.state().status == Status::Playing);
    engine.load(3, Some(spec_of("b")));
    wait_until("the load", || {
        engine.state().track_id.as_deref() == Some("b")
    });
    racing.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(150));
    engine.pause(4);
    sleep(Duration::from_millis(20));
    engine.play(5);
    sleep(Duration::from_millis(20));
    held.store(false, Ordering::SeqCst);
    sleep(Duration::from_millis(100));
    let early: Vec<TransportState> = told
        .lock()
        .unwrap()
        .iter()
        .filter(|state| state.seq == 5 && state.status != Status::Playing)
        .cloned()
        .collect();
    assert!(early.is_empty(), "{early:?}");
    racing.stalled.store(false, Ordering::SeqCst);
    wait_until("the play", || {
        let state = engine.state();
        state.seq == 5 && state.status == Status::Playing
    });
    assert_never_back(&told.lock().unwrap());
}

/// A device that hangs past the silence that says it is lost is opened again: what was told on
/// the line does not hold the states the new core tells.
#[test]
fn the_line_told_holds_no_state_after_a_device_lost_to_its_silence() {
    let racing = Arc::new(Racing::default());
    let (engine, told) = started(racing.clone());
    engine.play(2);
    wait_until("the play", || engine.state().status == Status::Playing);
    racing.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(150));
    engine.pause(3);
    // Waited for, not slept, and well inside the silence that loses the device.
    let paused = Instant::now();
    while engine.state().seq != 3 && paused.elapsed() < Duration::from_secs(1) {
        sleep(Duration::from_millis(2));
    }
    let state = engine.state();
    let told_by = paused.elapsed();
    assert_eq!(
        state.seq, 3,
        "not told in {told_by:?} while it hangs: {state:?}"
    );
    sleep(Duration::from_millis(2_500));
    racing.stalled.store(false, Ordering::SeqCst);
    engine.seek(4, 48_000);
    wait_until("the seek", || {
        let state = engine.state();
        state.seq == 4 && state.position_samples == 48_000
    });
    assert_never_back(&told.lock().unwrap());
}
