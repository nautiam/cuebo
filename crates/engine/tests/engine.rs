//! The engine on its silent clock: real threads, real time, wide margins.

use std::io::Write;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::chase::{ChaseConfig, InputProblem, TimecodeSample, TimecodeSource};
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChaseMode, EndAction, Engine, EngineEvent, EngineStatus, Loader,
    Media, MediaError, MediaInfo, MidiSink, MtcConfig, OutputState, PacketSink, Problem, Status,
    StreamConfig, TrackSpec, TransportState,
};
use timecode::FrameRate;

type Events = Arc<Mutex<Vec<(Instant, EngineEvent)>>>;

fn start(loader: Option<Loader>) -> (Engine, Events) {
    let events: Events = Arc::default();
    let sink = events.clone();
    let push = move |event| sink.lock().unwrap().push((Instant::now(), event));
    let engine = match loader {
        Some(loader) => Engine::start_with(loader, push),
        None => Engine::start(push),
    };
    (engine, events)
}

fn transports(events: &Events) -> Vec<(Instant, TransportState)> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(at, event)| match event {
            EngineEvent::Transport(state) => Some((*at, state.clone())),
            EngineEvent::Status(_) => None,
        })
        .collect()
}

/// Waits up to two seconds for `done`.
fn wait_for(engine: &Engine, done: impl Fn(&TransportState) -> bool) -> TransportState {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let state = engine.state();
        if done(&state) || Instant::now() > until {
            return state;
        }
        sleep(Duration::from_millis(2));
    }
}

fn wav(name: &str, rate: u32, seconds: f64) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cuebo-engine-run-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for _ in 0..(seconds * f64::from(rate)) as usize * 2 {
        writer.write_sample(0i16).unwrap();
    }
    writer.finalize().unwrap();
    path
}

fn spec(id: &str, media: Option<PathBuf>, rate: u32, seconds: f64) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media,
        sample_rate: rate,
        frames: (seconds * f64::from(rate)) as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F30,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

/// Music made up without a file: `seconds` of silence at the engine's rate.
fn fake(engine_rate: u32, file_rate: u32, seconds: f64) -> (Media, MediaInfo) {
    let len = (seconds * f64::from(engine_rate)) as usize;
    let media = Media {
        sample_rate: engine_rate,
        left: vec![0.0; len].into_boxed_slice(),
        right: vec![0.0; len].into_boxed_slice(),
    };
    let info = MediaInfo {
        sample_rate: file_rate,
        channels: 2,
        frames: (seconds * f64::from(file_rate)) as u64,
    };
    (media, info)
}

fn slow_loader(delay: Duration) -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        sleep(delay);
        Ok(fake(rate, 48_000, 1.0))
    })
}

#[test]
fn plays_in_silence_without_a_device() {
    let (engine, _) = start(None);
    engine.load(
        1,
        Some(spec("a", Some(wav("two.wav", 48_000, 2.0)), 48_000, 2.0)),
    );
    let asked = unix_ms();
    engine.play(2);
    let playing = wait_for(&engine, |state| state.status == Status::Playing);
    let confirmed = unix_ms();
    assert_eq!((playing.status, playing.seq), (Status::Playing, 2));
    let state = wait_for(&engine, |state| state.position_samples >= 43_200);
    assert_eq!(state.status, Status::Playing);
    assert!(state.position_samples >= 43_200, "{state:?}");
    // 0.9 s of it, however late it is told.
    assert!(unix_ms() - asked < 1_300.0, "slow: {state:?}");
    // By its own stamp: told by a thread that wakes late, it is old when it is read.
    let heard = state.heard_at_unix_ms.expect("playing");
    let started = heard - state.position_samples as f64 / 48.0;
    assert!(
        (asked - 10.0..=confirmed + 100.0).contains(&started),
        "started at {started}, asked at {asked}, seen at {confirmed}: {state:?}"
    );
    assert!(engine.status().device.is_none());
}

#[test]
fn events_report_every_transport_change() {
    let (engine, events) = start(Some(slow_loader(Duration::ZERO)));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    // A Play before the Load is applied is told pending at seq 0, with no track yet.
    wait_for(&engine, |state| state.seq == 1);
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    engine.pause(3);
    wait_for(&engine, |state| state.status == Status::Paused);
    let mut seen: Vec<(Status, u64)> = Vec::new();
    for (_, state) in transports(&events) {
        if seen.last() != Some(&(state.status, state.seq)) {
            seen.push((state.status, state.seq));
        }
    }
    assert_eq!(
        seen,
        [
            (Status::Stopped, 1),
            (Status::Playing, 2),
            (Status::Paused, 3)
        ]
    );
    assert!(transports(&events)
        .iter()
        .all(|(_, state)| state.track_id.as_deref() == Some("a")));
}

#[test]
fn playing_reports_position_about_every_50_ms() {
    for run in 1..=3 {
        match reports_run() {
            Ok(()) => return,
            Err(why) => eprintln!("run {run}: {why}"),
        }
    }
    // Past libtest's capture, which shows only what failing tests print.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test} not checked: the threads were held in every run"
    );
}

/// A thread held this long missed a tick of its own: the machine, not the engine.
const HELD: Duration = Duration::from_millis(20);

/// Sleeps as the control thread does, at its priority, and keeps the worst wake-up.
struct SleepProbe {
    stop: Arc<AtomicBool>,
    worst_ns: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl SleepProbe {
    fn start() -> SleepProbe {
        let stop = Arc::new(AtomicBool::new(false));
        let worst_ns = Arc::new(AtomicU64::new(0));
        let (stopping, worst) = (stop.clone(), worst_ns.clone());
        let thread = std::thread::spawn(move || {
            let wait = Duration::from_millis(5);
            while !stopping.load(Ordering::SeqCst) {
                let at = Instant::now();
                sleep(wait);
                let late = at.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst.fetch_max(late, Ordering::SeqCst);
            }
        });
        SleepProbe {
            stop,
            worst_ns,
            thread: Some(thread),
        }
    }

    fn worst(mut self) -> Duration {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
        Duration::from_nanos(self.worst_ns.load(Ordering::SeqCst))
    }
}

fn reports_run() -> Result<(), String> {
    let (engine, events) = start(Some(Arc::new(
        |_: &Path, _: &[u16], rate, _: &AtomicBool| Ok(fake(rate, 48_000, 5.0)),
    )));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 5.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    let probe = SleepProbe::start();
    let from = Instant::now();
    sleep(Duration::from_millis(600));
    let to = Instant::now();
    let held = probe.worst();
    let playing: Vec<_> = transports(&events)
        .into_iter()
        .filter(|(at, state)| (from..to).contains(at) && state.status == Status::Playing)
        .collect();
    // The exact 50 ms grid is pinned by a unit test on made-up time. Here, on real threads,
    // a CI machine may run the control tick late, so only never faster and not stuck slow.
    let expected = (to - from).as_secs_f64() / 0.05;
    let count = playing.len() as f64;
    assert!(
        count <= expected + 2.0,
        "{} events in {:?}, expected about {expected:.1}",
        playing.len(),
        to - from
    );
    for pair in playing.windows(2) {
        assert!(pair[1].1.position_samples >= pair[0].1.position_samples);
    }
    let mut gaps: Vec<Duration> = playing
        .windows(2)
        .map(|pair| pair[1].0 - pair[0].0)
        .collect();
    gaps.sort();
    let median = gaps.get(gaps.len() / 2).copied().unwrap_or(Duration::MAX);
    if count >= expected / 2.0 && median <= Duration::from_millis(110) {
        return Ok(());
    }
    let why = format!(
        "{} events in {:?}, median gap {median:?}",
        playing.len(),
        to - from
    );
    assert!(held >= HELD, "{why}");
    Err(format!("{why} (a thread was held {held:?})"))
}

#[test]
fn positions_are_in_track_samples() {
    let (engine, _) = start(None);
    engine.load(
        1,
        Some(spec("a", Some(wav("cd.wav", 44_100, 1.0)), 44_100, 1.0)),
    );
    engine.seek(2, 22_050);
    let state = wait_for(&engine, |state| state.seq == 2);
    assert_eq!(
        (state.position_samples, state.sample_rate),
        (22_050, 44_100)
    );
    engine.seek(3, 44_100);
    assert_eq!(
        wait_for(&engine, |state| state.seq == 3).position_samples,
        44_100
    );
}

#[test]
fn play_waits_for_the_music() {
    let (engine, events) = start(Some(slow_loader(Duration::from_millis(200))));
    let asked = Instant::now();
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    let state = wait_for(&engine, |state| state.status == Status::Playing);
    assert_eq!((state.status, state.seq), (Status::Playing, 2));
    let first = transports(&events)
        .into_iter()
        .find(|(_, state)| state.status == Status::Playing)
        .unwrap();
    assert!(first.0 - asked >= Duration::from_millis(190));
}

#[test]
fn pause_cancels_a_waiting_play() {
    let (engine, _) = start(Some(slow_loader(Duration::from_millis(150))));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    engine.pause(3);
    sleep(Duration::from_millis(400));
    let state = engine.state();
    assert_eq!((state.status, state.seq), (Status::Stopped, 3));
}

#[test]
fn a_new_load_cancels_the_old_one() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cancelled = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let (counted, seen, done) = (calls.clone(), cancelled.clone(), finished.clone());
    // The first load ignores its cancel flag for a long while: the second must not wait for it.
    let loader: Loader = Arc::new(move |path: &Path, _: &[u16], rate, cancel: &AtomicBool| {
        counted.fetch_add(1, Ordering::SeqCst);
        if path == Path::new("slow.wav") {
            sleep(Duration::from_millis(1500));
            seen.store(cancel.load(Ordering::SeqCst), Ordering::SeqCst);
            done.store(true, Ordering::SeqCst);
            return Err(MediaError::Cancelled);
        }
        Ok(fake(rate, 48_000, 1.0))
    });
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("old", Some("slow.wav".into()), 48_000, 1.0)));
    sleep(Duration::from_millis(20));
    engine.load(2, Some(spec("new", Some("fast.wav".into()), 48_000, 1.0)));
    engine.play(3);
    let state = wait_for(&engine, |state| state.status == Status::Playing);
    assert_eq!(
        (state.status, state.track_id.as_deref()),
        (Status::Playing, Some("new"))
    );
    let until = Instant::now() + Duration::from_secs(5);
    while !finished.load(Ordering::SeqCst) && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    sleep(Duration::from_millis(50));
    assert!(
        finished.load(Ordering::SeqCst),
        "the old load never returned"
    );
    assert_eq!(engine.state().track_id.as_deref(), Some("new"));
    assert!(engine.status().problem.is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(
        cancelled.load(Ordering::SeqCst),
        "the old load was not cancelled"
    );
}

#[test]
fn the_same_file_is_decoded_once() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let loader: Loader = Arc::new(move |_: &Path, _: &[u16], rate, _: &AtomicBool| {
        counted.fetch_add(1, Ordering::SeqCst);
        Ok(fake(rate, 48_000, 1.0))
    });
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("a", Some("same.wav".into()), 48_000, 1.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    engine.load(3, Some(spec("b", Some("same.wav".into()), 48_000, 1.0)));
    engine.play(4);
    let state = wait_for(&engine, |state| {
        state.seq == 4 && state.status == Status::Playing
    });
    assert_eq!(
        (state.status, state.track_id.as_deref()),
        (Status::Playing, Some("b"))
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn other_ltc_channels_of_the_same_file_are_other_music() {
    let calls: Arc<Mutex<Vec<Vec<u16>>>> = Arc::default();
    let seen = calls.clone();
    let loader: Loader = Arc::new(move |_: &Path, ltc: &[u16], rate, _: &AtomicBool| {
        seen.lock().unwrap().push(ltc.to_vec());
        Ok(fake(rate, 48_000, 1.0))
    });
    let (engine, _) = start(Some(loader));
    let with = |id: &str, ltc: Vec<u16>| TrackSpec {
        ltc_channels: ltc,
        ..spec(id, Some("same.wav".into()), 48_000, 1.0)
    };
    let mut seq = 0;
    let mut play = |spec: TrackSpec| {
        seq += 2;
        engine.load(seq - 1, Some(spec));
        engine.play(seq);
        let state = wait_for(&engine, |state| {
            state.seq == seq && state.status == Status::Playing
        });
        assert_eq!(state.status, Status::Playing);
    };
    play(with("a", vec![]));
    play(with("a", vec![1]));
    play(with("b", vec![1, 1]));
    assert_eq!(*calls.lock().unwrap(), [vec![], vec![1]]);
}

#[test]
fn a_broken_file_is_reported_and_cannot_play() {
    let loader: Loader =
        Arc::new(|_: &Path, _: &[u16], _, _: &AtomicBool| Err(MediaError::Decode("broken".into())));
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("a", Some("broken.wav".into()), 48_000, 1.0)));
    let until = Instant::now() + Duration::from_secs(2);
    while engine.status().problem.is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(matches!(engine.status().problem, Some(Problem::Media(_))));
    engine.play(2);
    let state = wait_for(&engine, |state| state.seq == 2);
    assert_eq!((state.status, state.seq), (Status::Stopped, 2));

    // A file whose rate is not what the project says is refused the same way.
    let loader: Loader =
        Arc::new(|_: &Path, _: &[u16], rate, _: &AtomicBool| Ok(fake(rate, 44_100, 1.0)));
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    let until = Instant::now() + Duration::from_secs(2);
    while engine.status().problem.is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(matches!(engine.status().problem, Some(Problem::Media(_))));
    assert_eq!(engine.state().status, Status::Stopped);
}

#[test]
fn new_timing_for_a_file_of_another_rate_still_does_not_play() {
    let loader: Loader =
        Arc::new(|_: &Path, _: &[u16], rate, _: &AtomicBool| Ok(fake(rate, 44_100, 1.0)));
    let (engine, _) = start(Some(loader));
    let track = spec("a", Some("a.wav".into()), 48_000, 1.0);
    engine.load(1, Some(track.clone()));
    let until = Instant::now() + Duration::from_secs(2);
    while engine.status().problem.is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(matches!(engine.status().problem, Some(Problem::Media(_))));
    // The app sends the track again with a new start time.
    let retimed = TrackSpec {
        offset_frames: 30,
        ..track
    };
    engine.set_next(Some(retimed), EndAction::Stop);
    engine.play(2);
    let state = wait_for(&engine, |state| state.seq == 2);
    sleep(Duration::from_millis(200));
    assert_eq!((state.seq, engine.state().status), (2, Status::Stopped));
}

#[test]
fn a_next_track_of_another_rate_is_told_once_it_is_reached() {
    let loader: Loader = Arc::new(|path: &Path, _: &[u16], rate, _: &AtomicBool| {
        let file_rate = if path == Path::new("b.wav") {
            44_100
        } else {
            48_000
        };
        Ok(fake(rate, file_rate, 1.0))
    });
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 0.3)));
    engine.set_next(
        Some(spec("b", Some("b.wav".into()), 48_000, 1.0)),
        EndAction::PlayNext,
    );
    engine.play(2);
    let state = wait_for(&engine, |state| state.track_id.as_deref() == Some("b"));
    assert_eq!(state.track_id.as_deref(), Some("b"));
    let until = Instant::now() + Duration::from_secs(2);
    while engine.status().problem.is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(matches!(engine.status().problem, Some(Problem::Media(_))));
}

#[test]
fn a_play_waiting_for_music_that_fails_is_answered_stopped() {
    let broken = |_: u32| Err(MediaError::Decode("broken".into()));
    let other_rate = |rate: u32| Ok(fake(rate, 44_100, 1.0));
    type Outcome = fn(u32) -> Result<(Media, MediaInfo), MediaError>;
    let outcomes: [(&str, Outcome); 2] = [("broken", broken), ("another rate", other_rate)];
    for (what, outcome) in outcomes {
        let open = Arc::new(AtomicBool::new(false));
        let gate = open.clone();
        let loader: Loader = Arc::new(move |_: &Path, _: &[u16], rate, _: &AtomicBool| {
            while !gate.load(Ordering::SeqCst) {
                sleep(Duration::from_millis(2));
            }
            outcome(rate)
        });
        let (engine, _) = start(Some(loader));
        engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
        engine.play(2);
        wait_for(&engine, |state| state.play_pending);
        open.store(true, Ordering::SeqCst);
        let state = wait_for(&engine, |state| state.seq == 2);
        assert_eq!(
            (state.status, state.seq, state.play_pending),
            (Status::Stopped, 2, false),
            "{what}"
        );
        assert!(
            matches!(engine.status().problem, Some(Problem::Media(_))),
            "{what}"
        );
    }
}

#[test]
fn the_end_stops_and_reports_it() {
    let (engine, _) = start(None);
    engine.load(
        1,
        Some(spec("a", Some(wav("short.wav", 44_100, 0.2)), 44_100, 0.2)),
    );
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    let state = wait_for(&engine, |state| state.status == Status::Stopped);
    assert_eq!(
        (state.status, state.position_samples),
        (Status::Stopped, 8_820)
    );
}

#[test]
fn dropping_the_engine_stops_its_threads() {
    let (engine, events) = start(Some(slow_loader(Duration::ZERO)));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    let asked = Instant::now();
    drop(engine);
    assert!(asked.elapsed() < Duration::from_secs(1));
    let count = events.lock().unwrap().len();
    sleep(Duration::from_millis(150));
    assert_eq!(events.lock().unwrap().len(), count);
}

#[test]
fn starting_another_decode_lets_the_old_music_go() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let loader: Loader = Arc::new(move |path: &Path, _: &[u16], rate, _: &AtomicBool| {
        counted.fetch_add(1, Ordering::SeqCst);
        if path == Path::new("b.wav") {
            sleep(Duration::from_millis(300));
        }
        Ok(fake(rate, 48_000, 1.0))
    });
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    engine.load(3, Some(spec("b", Some("b.wav".into()), 48_000, 1.0)));
    sleep(Duration::from_millis(30));
    // The music of "a" was let go when "b" began to decode, so it is decoded again.
    engine.load(4, Some(spec("a2", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(5);
    wait_for(&engine, |state| {
        state.seq == 5 && state.status == Status::Playing
    });
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[test]
fn an_unknown_device_falls_back_to_silence() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    engine.set_device(Some("no such device"));
    let status = engine.status();
    assert!(status.device.is_none());
    assert!(
        matches!(
            status.problem,
            Some(Problem::DeviceOpen(_) | Problem::NoDevice)
        ),
        "{:?}",
        status.problem
    );
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    assert_eq!(
        wait_for(&engine, |state| state.status == Status::Playing).status,
        Status::Playing
    );
}

#[cfg(not(feature = "audio"))]
#[test]
fn without_audio_there_is_no_device() {
    let (engine, _) = start(None);
    assert!(engine.devices().is_empty());
    engine.set_device(None);
    assert_eq!(engine.status().problem, Some(Problem::NoDevice));
}

#[test]
fn a_missing_port_is_reported_not_fatal() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    engine.set_mtc(MtcConfig {
        enabled: true,
        port: Some("no such port".into()),
        offset_frames: 0,
    });
    // The first run on a cold Windows runner can take over 1 s to fail the port.
    let until = Instant::now() + Duration::from_secs(5);
    while !matches!(engine.status().mtc, OutputState::Failed(_)) && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(
        matches!(engine.status().mtc, OutputState::Failed(_)),
        "{:?}",
        engine.status().mtc
    );
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    assert_eq!(
        wait_for(&engine, |state| state.status == Status::Playing).status,
        Status::Playing
    );
    engine.set_mtc(MtcConfig {
        enabled: false,
        port: None,
        offset_frames: 0,
    });
    let until = Instant::now() + Duration::from_secs(1);
    while engine.status().mtc != OutputState::Off && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.status().mtc, OutputState::Off);
}

fn wait_for_artnet(engine: &Engine, done: impl Fn(&OutputState) -> bool) -> OutputState {
    // Longer than a failed output takes to show running.
    let until = Instant::now() + Duration::from_secs(8);
    while !done(&engine.status().artnet) && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    engine.status().artnet
}

#[test]
fn art_net_follows_its_settings_and_reports_a_missing_interface() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    let unicast = ArtnetConfig {
        enabled: true,
        interface: None,
        target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
        offset_frames: 0,
    };
    engine.set_artnet(ArtnetConfig {
        interface: Some("no such interface".into()),
        target: ArtnetTarget::Broadcast,
        ..unicast.clone()
    });
    let failed = wait_for_artnet(&engine, |state| matches!(state, OutputState::Failed(_)));
    assert!(matches!(failed, OutputState::Failed(_)), "{failed:?}");
    engine.set_artnet(unicast.clone());
    let running = wait_for_artnet(&engine, |state| *state == OutputState::Running);
    assert_eq!(running, OutputState::Running);
    engine.set_artnet(ArtnetConfig {
        enabled: false,
        ..unicast
    });
    assert_eq!(
        wait_for_artnet(&engine, |state| *state == OutputState::Off),
        OutputState::Off
    );
}

/// A network that is gone while `down` is set.
struct Network {
    down: Arc<AtomicBool>,
    sent: Arc<AtomicUsize>,
}

impl PacketSink for Network {
    fn send(&mut self, _packet: &[u8; 19]) -> Result<(), String> {
        if self.down.load(Ordering::SeqCst) {
            return Err("network is unreachable".into());
        }
        self.sent.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn art_net_shows_failed_while_its_network_is_gone_and_runs_again_once_it_is_back() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 10.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    let down = Arc::new(AtomicBool::new(true));
    let sent = Arc::new(AtomicUsize::new(0));
    let network = Network {
        down: down.clone(),
        sent: sent.clone(),
    };
    let config = ArtnetConfig {
        enabled: true,
        interface: None,
        target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
        offset_frames: 0,
    };
    engine.set_artnet_with(config, Box::new(network));
    let failed = wait_for_artnet(&engine, |state| matches!(state, OutputState::Failed(_)));
    assert!(matches!(failed, OutputState::Failed(_)), "{failed:?}");
    down.store(false, Ordering::SeqCst);
    let running = wait_for_artnet(&engine, |state| *state == OutputState::Running);
    assert_eq!(running, OutputState::Running);
    let until = Instant::now() + Duration::from_secs(1);
    while sent.load(Ordering::SeqCst) < 5 && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(
        sent.load(Ordering::SeqCst) >= 5,
        "{} sent",
        sent.load(Ordering::SeqCst)
    );
}

/// Down for 200 ms in every 300, by its own clock.
struct Flapping(Instant);

impl Flapping {
    fn send(&self) -> Result<(), String> {
        if self.0.elapsed().as_millis() % 300 < 200 {
            return Err("network is unreachable".into());
        }
        Ok(())
    }
}

impl PacketSink for Flapping {
    fn send(&mut self, _packet: &[u8; 19]) -> Result<(), String> {
        Flapping::send(self)
    }
}

impl MidiSink for Flapping {
    fn send(&mut self, _bytes: &[u8]) -> Result<(), String> {
        Flapping::send(self)
    }
}

/// How many times an output went from not failed to failed, in what was told to the window.
fn times_failed(events: &Events, output: impl Fn(&EngineStatus) -> &OutputState) -> usize {
    let failed: Vec<bool> = (events.lock().unwrap().iter())
        .filter_map(|(_, event)| match event {
            EngineEvent::Status(status) => Some(matches!(output(status), OutputState::Failed(_))),
            EngineEvent::Transport(_) => None,
        })
        .collect();
    failed.windows(2).filter(|pair| !pair[0] && pair[1]).count()
}

#[test]
fn an_output_that_fails_on_and_off_stays_failed() {
    let (engine, events) = playing_five_seconds();
    engine.set_artnet_with(
        ArtnetConfig {
            enabled: true,
            interface: None,
            target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
            offset_frames: 0,
        },
        Box::new(Flapping(Instant::now())),
    );
    engine.set_mtc_with(
        MtcConfig {
            enabled: true,
            port: Some(PORT.into()),
            offset_frames: 0,
        },
        Box::new(Flapping(Instant::now())),
    );
    sleep(Duration::from_secs(3));
    let artnet = times_failed(&events, |status| &status.artnet);
    let mtc = times_failed(&events, |status| &status.mtc);
    assert_eq!(
        (artnet, mtc),
        (1, 1),
        "times Art-Net and MTC went to failed"
    );
}

#[test]
fn saving_the_same_settings_opens_a_failing_art_net_again() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 10.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    let gone = Network {
        down: Arc::new(AtomicBool::new(true)),
        sent: Arc::default(),
    };
    let config = ArtnetConfig {
        enabled: true,
        interface: None,
        target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
        offset_frames: 0,
    };
    engine.set_artnet_with(config.clone(), Box::new(gone));
    let failed = wait_for_artnet(&engine, |state| matches!(state, OutputState::Failed(_)));
    assert!(matches!(failed, OutputState::Failed(_)), "{failed:?}");
    // A socket of its own this time, which sends.
    engine.set_artnet(config);
    let running = wait_for_artnet(&engine, |state| *state == OutputState::Running);
    assert_eq!(running, OutputState::Running);
}

fn unix_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0
}

fn playing_five_seconds() -> (Engine, Events) {
    let (engine, events) = start(Some(Arc::new(
        |_: &Path, _: &[u16], rate, _: &AtomicBool| Ok(fake(rate, 48_000, 5.0)),
    )));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 5.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    (engine, events)
}

#[test]
fn heard_at_moves_with_the_position_while_playing() {
    let (engine, _) = playing_five_seconds();
    sleep(Duration::from_millis(100));
    let first = engine.state();
    let asked = unix_ms();
    sleep(Duration::from_millis(400));
    let second = engine.state();
    let (Some(one), Some(two)) = (first.heard_at_unix_ms, second.heard_at_unix_ms) else {
        panic!("no heard_at while playing: {first:?} {second:?}");
    };
    let moved_ms = (second.position_samples - first.position_samples) as f64 * 1000.0 / 48_000.0;
    assert!(
        ((two - one) - moved_ms).abs() <= 2.0,
        "heard_at moved {} ms, the position {moved_ms} ms",
        two - one
    );
    // The silent clock has no output delay: heard about when it is reported.
    assert!((one - asked).abs() < 200.0, "{one} against {asked}");
}

#[test]
fn heard_at_is_none_when_stopped() {
    let (engine, events) = start(Some(slow_loader(Duration::ZERO)));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    let stopped = wait_for(&engine, |state| state.track_id.is_some());
    assert_eq!(stopped.heard_at_unix_ms, None);
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    engine.pause(3);
    let paused = wait_for(&engine, |state| state.status == Status::Paused);
    assert_eq!(paused.heard_at_unix_ms, None);
    for (_, state) in transports(&events) {
        assert_eq!(
            state.heard_at_unix_ms.is_some(),
            state.status == Status::Playing,
            "{state:?}"
        );
    }
}

/// Holds the control thread once, in the tick after it is armed.
struct Holding(Arc<AtomicBool>);

impl TimecodeSource for Holding {
    fn poll(&mut self, _: &mut Vec<TimecodeSample>) {
        if self.0.swap(false, Ordering::SeqCst) {
            sleep(Duration::from_millis(500));
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

#[test]
fn a_playing_state_reported_late_still_says_when_it_is_heard() {
    let (engine, events) = start(Some(slow_loader(Duration::ZERO)));
    let hold = Arc::new(AtomicBool::new(false));
    let source = Box::new(Holding(hold.clone()));
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Follow)));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 0.2)));
    engine.set_next(
        Some(spec("b", Some("b.wav".into()), 48_000, 0.1)),
        EndAction::PlayNext,
    );
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    // While the control thread is held, a plays into b and b ends: b's start is told late.
    hold.store(true, Ordering::SeqCst);
    wait_for(&engine, |state| {
        state.track_id.as_deref() == Some("b") && state.status == Status::Stopped
    });
    let reported = transports(&events);
    assert!(reported
        .iter()
        .any(|(_, state)| state.status == Status::Playing));
    for (_, state) in reported {
        assert_eq!(
            state.heard_at_unix_ms.is_some(),
            state.status == Status::Playing,
            "{state:?}"
        );
    }
}

#[test]
fn the_heard_at_of_a_seek_is_the_new_anchor() {
    let (engine, events) = playing_five_seconds();
    sleep(Duration::from_millis(200));
    let to = 3 * 48_000;
    let asked = unix_ms();
    engine.seek(3, to);
    let after = wait_for(&engine, |state| {
        state.seq == 3 && state.position_samples > to
    });
    let confirmed = unix_ms();
    let first = transports(&events)
        .into_iter()
        .map(|(_, state)| state)
        .find(|state| state.seq == 3 && state.status == Status::Playing)
        .expect("a report of the seek");
    for state in [first, after] {
        let heard = state.heard_at_unix_ms.expect("playing");
        let started = heard - (state.position_samples - to) as f64 * 1000.0 / 48_000.0;
        assert!(
            (asked - 50.0..=confirmed + 50.0).contains(&started),
            "the seek sounded at {started}, asked at {asked}, seen at {confirmed}: {state:?}"
        );
    }
}

#[test]
fn a_new_engine_counts_no_underruns_and_prepares_nothing() {
    let (engine, _) = start(None);
    let status = engine.status();
    assert_eq!((status.underruns, status.preparing), (0, None));
}

#[test]
fn clear_cache_empties_the_folder_the_engine_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("00000000000000aa.pcm"), [0u8; 700]).unwrap();
    std::fs::write(cache.join("00000000000000bb.pcm"), [0u8; 300]).unwrap();
    let engine = Engine::start_with_devices(
        Arc::new(cuebo_engine::load_media),
        cuebo_engine::system_devices(),
        StreamConfig::new(cache.clone()),
        |_| {},
    );
    assert_eq!(engine.clear_cache().unwrap(), 1000);
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
    assert_eq!(engine.clear_cache().unwrap(), 0);
    std::fs::remove_dir(&cache).unwrap();
    assert_eq!(engine.clear_cache().unwrap(), 0);
}

#[test]
fn an_engine_without_a_cache_folder_clears_nothing() {
    let (engine, _) = start(None);
    assert_eq!(engine.clear_cache().unwrap(), 0);
}

#[test]
fn a_lower_cache_cap_takes_effect_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    for (n, hours) in [(1u8, 3u64), (2, 2), (3, 1)] {
        let path = cache.join(format!("{:016x}.pcm", n));
        std::fs::write(&path, [0u8; 600]).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(hours * 3600))
            .unwrap();
    }
    let engine = Engine::start_with_devices(
        Arc::new(cuebo_engine::load_media),
        cuebo_engine::system_devices(),
        StreamConfig::new(cache.clone()),
        |_| {},
    );
    assert_eq!(engine.set_cache_cap(10_000).unwrap(), 0);
    assert_eq!(engine.set_cache_cap(1000).unwrap(), 1200);
    let left: Vec<_> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from(format!("{:016x}.pcm", 3))]);
    let (memory_only, _) = start(None);
    assert_eq!(memory_only.set_cache_cap(0).unwrap(), 0);
}

/// Field 19 of the thread's stat line is its nice value.
#[cfg(target_os = "linux")]
fn own_nice() -> i32 {
    let stat = std::fs::read_to_string("/proc/thread-self/stat").unwrap();
    let after_name = &stat[stat.rfind(')').unwrap() + 2..];
    after_name.split(' ').nth(16).unwrap().parse().unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn music_is_decoded_on_a_low_priority_thread() {
    let seen = Arc::new(Mutex::new(None));
    let record = seen.clone();
    let loader: Loader = Arc::new(move |_: &Path, _: &[u16], rate, _: &AtomicBool| {
        *record.lock().unwrap() = Some(own_nice());
        Ok(fake(rate, rate, 1.0))
    });
    let (engine, _) = start(Some(loader));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    let until = Instant::now() + Duration::from_secs(2);
    while seen.lock().unwrap().is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    let nice = seen.lock().unwrap().expect("the loader ran");
    assert!(nice > own_nice(), "{nice}");
}

const SEND_FAILED: &str = "sending non-sysex message failed";

/// A MIDI port that is gone while `gone` is set.
struct MidiPort {
    gone: Arc<AtomicBool>,
    sent: Arc<AtomicUsize>,
}

impl MidiSink for MidiPort {
    fn send(&mut self, _bytes: &[u8]) -> Result<(), String> {
        if self.gone.load(Ordering::SeqCst) {
            return Err(SEND_FAILED.into());
        }
        self.sent.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn wait_for_mtc(engine: &Engine, done: impl Fn(&OutputState) -> bool) -> OutputState {
    let until = Instant::now() + Duration::from_secs(2);
    while !done(&engine.status().mtc) && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    engine.status().mtc
}

const PORT: &str = "no such port";

/// MTC on `port`, sent to a sink: opening the port anew fails, as no such port exists.
fn mtc_on(engine: &Engine, port: Option<&str>) -> (Arc<AtomicBool>, Arc<AtomicUsize>) {
    let gone = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(AtomicUsize::new(0));
    let sink = MidiPort {
        gone: gone.clone(),
        sent: sent.clone(),
    };
    let config = MtcConfig {
        enabled: true,
        port: port.map(Into::into),
        offset_frames: 0,
    };
    engine.set_mtc_with(config, Box::new(sink));
    let running = wait_for_mtc(engine, |state| *state == OutputState::Running);
    assert_eq!(running, OutputState::Running);
    (gone, sent)
}

fn send_failed(state: &OutputState) -> bool {
    matches!(state, OutputState::Failed(why) if why == SEND_FAILED)
}

fn open_failed(state: &OutputState) -> bool {
    matches!(state, OutputState::Failed(why) if why != SEND_FAILED)
}

/// Still sending a while after the refresh.
fn assert_untouched(engine: &Engine, sent: &AtomicUsize) {
    sleep(Duration::from_millis(200));
    let before = sent.load(Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(2);
    while sent.load(Ordering::SeqCst) <= before && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(sent.load(Ordering::SeqCst) > before);
    assert_eq!(engine.status().mtc, OutputState::Running);
}

#[test]
fn mtc_whose_port_went_while_stopped_shows_failed_once_played_and_after_the_end() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    let (gone, _) = mtc_on(&engine, Some(PORT));
    gone.store(true, Ordering::SeqCst);
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 1.0)));
    engine.play(2);
    let failed = wait_for_mtc(&engine, send_failed);
    assert!(send_failed(&failed), "{failed:?}");
    wait_for(&engine, |state| state.status != Status::Playing);
    sleep(Duration::from_millis(300));
    let after = engine.status().mtc;
    assert!(send_failed(&after), "{after:?}");
}

#[test]
fn a_refresh_while_stopped_opens_mtc_again_listed_or_not() {
    for ports in [vec![PORT.to_string()], vec![]] {
        let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
        mtc_on(&engine, Some(PORT));
        engine.midi_ports_listed(ports.clone());
        let state = wait_for_mtc(&engine, open_failed);
        assert!(open_failed(&state), "{ports:?}: {state:?}");
    }
}

#[test]
fn a_refresh_after_the_track_ended_opens_mtc_again() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    mtc_on(&engine, Some(PORT));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 0.3)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    wait_for(&engine, |state| state.status != Status::Playing);
    // What was rendered ahead of the end is still sent.
    sleep(Duration::from_millis(200));
    engine.midi_ports_listed(vec![PORT.into()]);
    let state = wait_for_mtc(&engine, open_failed);
    assert!(open_failed(&state), "{state:?}");
}

/// Paused at once, but the output delay still holds half a second of timecode to send.
#[test]
fn a_refresh_after_a_pause_opens_mtc_again_only_once_the_output_delay_is_over() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    engine.set_output_delay(Duration::from_millis(500));
    let (_, sent) = mtc_on(&engine, Some(PORT));
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 5.0)));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    engine.pause(3);
    wait_for(&engine, |state| state.status == Status::Paused);
    let before = sent.load(Ordering::SeqCst);
    engine.midi_ports_listed(vec![PORT.into()]);
    sleep(Duration::from_millis(200));
    assert_eq!(engine.status().mtc, OutputState::Running);
    assert!(sent.load(Ordering::SeqCst) > before, "nothing was due");
    sleep(Duration::from_millis(600));
    engine.midi_ports_listed(vec![PORT.into()]);
    let state = wait_for_mtc(&engine, open_failed);
    assert!(open_failed(&state), "{state:?}");
}

#[test]
fn a_refresh_leaves_mtc_that_sends_while_playing_alone_listed_or_not() {
    let (engine, _events) = playing_five_seconds();
    let (_, sent) = mtc_on(&engine, Some(PORT));
    for ports in [vec![PORT.to_string()], vec![]] {
        engine.midi_ports_listed(ports);
        assert_untouched(&engine, &sent);
    }
}

#[test]
fn a_refresh_opens_mtc_that_fails_while_playing_again_once_its_port_is_listed() {
    let (engine, _events) = playing_five_seconds();
    let (gone, _) = mtc_on(&engine, Some(PORT));
    gone.store(true, Ordering::SeqCst);
    let failed = wait_for_mtc(&engine, send_failed);
    assert!(send_failed(&failed), "{failed:?}");
    engine.midi_ports_listed(vec!["another port".into()]);
    sleep(Duration::from_millis(200));
    let state = engine.status().mtc;
    assert!(send_failed(&state), "{state:?}");
    engine.midi_ports_listed(vec![PORT.into()]);
    let state = wait_for_mtc(&engine, open_failed);
    assert!(open_failed(&state), "{state:?}");
}

#[test]
fn a_refresh_never_opens_the_virtual_mtc_port_again() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    let (_, sent) = mtc_on(&engine, None);
    engine.midi_ports_listed(vec![PORT.into()]);
    engine.load(1, Some(spec("a", Some("a.wav".into()), 48_000, 5.0)));
    engine.play(2);
    assert_untouched(&engine, &sent);
}

#[test]
fn a_refresh_leaves_mtc_that_is_off_off() {
    let (engine, _) = start(Some(slow_loader(Duration::ZERO)));
    engine.set_mtc(MtcConfig {
        enabled: false,
        port: Some(PORT.into()),
        offset_frames: 0,
    });
    engine.midi_ports_listed(vec![PORT.into()]);
    sleep(Duration::from_millis(200));
    assert_eq!(engine.status().mtc, OutputState::Off);
}
