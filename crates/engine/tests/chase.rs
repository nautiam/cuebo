//! Following timecode coming in, on the silent clock: real threads, real time, a fake sender.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cuebo_engine::chase::TimecodeSource;
use cuebo_engine::chase::{ChaseConfig, ChaseState, InputProblem, SampleKind, TimecodeSample};
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChaseMode, Driver, EndAction, Engine, EngineEvent, InProblem,
    Loader, LoopRange, Media, MediaError, MediaInfo, PacketSink, Problem, Status, TrackSpec,
    TransportState,
};
use timecode::FrameRate;

const SR: u32 = 48_000;
const SECONDS: u64 = 60;
/// 01:00:00:00 at 25 fps.
const START: u64 = 90_000;
const FPS: f64 = 25.0;

struct Script {
    origin: Instant,
    from: u64,
    rate: FrameRate,
    speed: f64,
    emitted: u64,
    quiet: bool,
    problem: Option<InputProblem>,
}

/// A sender whose frames come as real time passes, at `speed` times its rate.
#[derive(Clone)]
struct Sender(Arc<Mutex<Script>>);

impl Sender {
    fn new(from: u64, rate: FrameRate, speed: f64) -> Sender {
        Sender(Arc::new(Mutex::new(Script {
            origin: Instant::now(),
            from,
            rate,
            speed,
            emitted: 0,
            quiet: false,
            problem: None,
        })))
    }

    fn fps(script: &Script) -> f64 {
        let (num, den) = script.rate.exact();
        num as f64 / den as f64 * script.speed
    }

    fn frame_at(&self, at: Instant) -> f64 {
        let s = self.0.lock().unwrap();
        s.from as f64 + at.saturating_duration_since(s.origin).as_secs_f64() * Sender::fps(&s)
    }

    fn jump(&self, to: u64) {
        let mut s = self.0.lock().unwrap();
        s.origin = Instant::now();
        s.from = to;
        s.emitted = 0;
    }

    fn go_quiet(&self, problem: Option<InputProblem>) {
        let mut s = self.0.lock().unwrap();
        s.quiet = true;
        s.problem = problem;
    }

    fn source(&self) -> Box<dyn TimecodeSource> {
        Box::new(Source(self.clone()))
    }
}

struct Source(Sender);

impl TimecodeSource for Source {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        let mut s = self.0 .0.lock().unwrap();
        if s.quiet {
            return;
        }
        let fps = Sender::fps(&s);
        let due = (s.origin.elapsed().as_secs_f64() * fps) as u64;
        while s.emitted <= due {
            out.push(TimecodeSample {
                at: s.origin + Duration::from_secs_f64(s.emitted as f64 / fps),
                frame: (s.from + s.emitted) % s.rate.frames_per_day(),
                rate: s.rate,
                kind: SampleKind::Running,
            });
            s.emitted += 1;
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        self.0 .0.lock().unwrap().problem
    }
}

type Events = Arc<Mutex<Vec<(Instant, EngineEvent)>>>;

fn silence() -> Loader {
    gated(Arc::new(AtomicBool::new(true)))
}

/// Silence that decodes only once `open` is set.
fn gated(open: Arc<AtomicBool>) -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, cancel: &AtomicBool| {
        while !open.load(Ordering::SeqCst) {
            if cancel.load(Ordering::SeqCst) {
                return Err(MediaError::Cancelled);
            }
            sleep(Duration::from_millis(2));
        }
        let len = SECONDS as usize * rate as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: SR,
            channels: 2,
            frames: SECONDS * u64::from(SR),
        };
        Ok::<_, MediaError>((media, info))
    })
}

fn track(id: &str, offset_frames: u64) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: SR,
        frames: SECONDS * u64::from(SR),
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn start() -> (Engine, Events) {
    start_loading(silence())
}

fn start_loading(loader: Loader) -> (Engine, Events) {
    let events: Events = Arc::default();
    let sink = events.clone();
    let engine = Engine::start_with(loader, move |event| {
        sink.lock().unwrap().push((Instant::now(), event))
    });
    engine.load(1, Some(track("a", START)));
    (engine, events)
}

fn chase(engine: &Engine, sender: &Sender, mode: ChaseMode) {
    engine.set_timecode_in(Some((sender.source(), ChaseConfig::default(), mode)));
}

/// The frame of the track's timecode the transport stands at.
fn engine_frame(state: &TransportState) -> f64 {
    START as f64 + state.position_samples as f64 / f64::from(SR) * FPS
}

fn wait_until(what: &str, seconds: f64, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    while !done() {
        assert!(Instant::now() < until, "never {what}");
        sleep(Duration::from_millis(2));
    }
}

fn wait_status(engine: &Engine, status: Status) {
    wait_until(&format!("{status:?}"), 3.0, || {
        engine.state().status == status
    });
}

/// How far the transport is from the sender, in frames, read together.
fn lag(engine: &Engine, sender: &Sender) -> f64 {
    let state = engine.state();
    engine_frame(&state) - sender.frame_at(Instant::now())
}

/// Seeks the engine made while playing: steps in position that time does not explain.
fn seeks(events: &Events, after: Instant) -> usize {
    let playing: Vec<(Instant, i64)> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(at, event)| match event {
            EngineEvent::Transport(state) if *at > after && state.status == Status::Playing => {
                Some((*at, state.position_samples))
            }
            _ => None,
        })
        .collect();
    playing
        .windows(2)
        .filter(|pair| {
            let elapsed = (pair[1].0 - pair[0].0).as_secs_f64() * f64::from(SR);
            (pair[1].1 - pair[0].1) as f64 - elapsed > f64::from(SR) * 0.05
        })
        .count()
}

#[test]
fn chase_plays_soon_after_lock_and_keeps_within_a_frame() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    let asked = Instant::now();
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    // Four frames to lock, then under 200 ms to play.
    assert!(
        asked.elapsed() < Duration::from_millis(160 + 200),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(engine.state().driver, Driver::Chase);

    sleep(Duration::from_secs(2));
    let lag = lag(&engine, &sender);
    assert!(lag.abs() < 1.0, "{lag} frames off");
    let status = engine.status().timecode_in.expect("timecode in");
    assert_eq!(
        status.state,
        ChaseState::Locked {
            rate: FrameRate::F25
        }
    );
    assert_eq!(status.problem, None);
}

#[test]
fn a_jump_is_followed_at_once() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    sleep(Duration::from_millis(500));

    sender.jump(START + 25 * 30);
    wait_until("at the new place", 0.5, || {
        lag(&engine, &sender).abs() < 1.0
    });
    sleep(Duration::from_millis(500));
    let lag = lag(&engine, &sender);
    assert!(lag.abs() < 1.0, "{lag} frames off");
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn drift_is_resynced_only_past_two_frames() {
    // 4 % fast: a frame more every second, so past two frames for half a second about every
    // 2.5 s.
    let (engine, events) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.04);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    let from = Instant::now();
    sleep(Duration::from_millis(6_250));
    assert_eq!(seeks(&events, from), 2);
    assert!(lag(&engine, &sender).abs() < 3.0);

    let (engine, events) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0001);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    let from = Instant::now();
    sleep(Duration::from_secs(4));
    assert_eq!(seeks(&events, from), 0);
}

#[test]
fn follow_leaves_the_transport_alone() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Follow);
    wait_until("locked", 2.0, || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| matches!(status.state, ChaseState::Locked { .. }))
    });
    sleep(Duration::from_millis(500));
    let state = engine.state();
    assert_eq!(state.status, Status::Stopped);
    assert_eq!(state.position_samples, 0);
    assert_eq!(state.driver, Driver::App);
    let timecode = engine.status().timecode_in.unwrap().timecode.unwrap() as f64;
    let truth = sender.frame_at(Instant::now());
    assert!((timecode - truth).abs() <= 2.0, "{timecode} for {truth}");
}

type Sent = Arc<Mutex<Vec<(Instant, [u8; 19])>>>;

struct Recorder(Sent);

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.0.lock().unwrap().push((Instant::now(), *packet));
        Ok(())
    }
}

#[test]
fn artnet_out_follows_the_input() {
    let (engine, _) = start();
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
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    sleep(Duration::from_millis(500));
    let from = Instant::now();
    sleep(Duration::from_millis(1_500));
    drop(engine);

    let sent = sent.lock().unwrap();
    let late: Vec<_> = sent.iter().filter(|(at, _)| *at > from).collect();
    assert!(late.len() > 25, "{} packets", late.len());
    for (at, packet) in late {
        let [f, s, m, h] = [packet[14], packet[15], packet[16], packet[17]].map(u64::from);
        let frame = (((h * 60 + m) * 60 + s) * 25 + f) as f64;
        let truth = sender.frame_at(*at);
        // A packet names the frame that has just begun.
        assert!((frame - truth).abs() <= 1.0, "sent {frame} at {truth}");
    }
}

#[test]
fn a_lost_input_freewheels_then_pauses() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    sleep(Duration::from_millis(500));

    sender.go_quiet(Some(InputProblem::InputDevice));
    wait_until("the problem", 0.5, || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| status.problem == Some(InProblem::InputDevice))
    });
    // Ten frames of freewheel are 400 ms.
    sleep(Duration::from_millis(200));
    assert_eq!(
        engine.state().status,
        Status::Playing,
        "freewheel keeps playing"
    );
    wait_status(&engine, Status::Paused);
    let status = engine.status().timecode_in.unwrap();
    assert_eq!(status.state, ChaseState::NoSignal);
    assert_eq!(status.problem, Some(InProblem::InputDevice));
}

#[test]
fn timecode_outside_the_track_waits_paused_at_an_end() {
    let (engine, _) = start();
    // Track "b" runs from 00:58:00:00 for a minute.
    engine.set_tracks(vec![track("a", START), track("b", START - 25 * 120)]);
    let sender = Sender::new(START - 25 * 90, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("told it is track b", 2.0, || {
        engine.status().timecode_in.is_some_and(|status| {
            status.problem
                == Some(InProblem::OtherTrack {
                    track_id: "b".into(),
                })
        })
    });
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_ne!(state.status, Status::Playing);
    assert_eq!(state.position_samples, 0);

    sender.jump(START + 25 * (SECONDS + 30));
    wait_until("at the end", 2.0, || {
        engine.state().position_samples == (SECONDS * u64::from(SR)) as i64
    });
    sleep(Duration::from_millis(300));
    assert_ne!(engine.state().status, Status::Playing);
}

#[test]
fn transport_commands_while_chasing_stop_it_and_are_answered() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    engine.play(2);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("seq 2 answered", 2.0, || engine.state().seq >= 2);
    wait_status(&engine, Status::Playing);
    assert_eq!(engine.state().driver, Driver::Chase);

    engine.pause(3);
    wait_until("seq 3 answered", 1.0, || engine.state().seq == 3);
    let state = engine.state();
    assert_eq!(state.driver, Driver::App);
    // Stopping chasing leaves the transport where it was; the next press works as usual.
    assert_eq!(state.status, Status::Playing);
    engine.pause(4);
    wait_status(&engine, Status::Paused);
    sleep(Duration::from_millis(500));
    assert_eq!(engine.state().status, Status::Paused, "no longer chasing");
    assert!(engine.status().timecode_in.is_some(), "still followed");
}

#[test]
fn a_play_waiting_for_its_track_is_answered_when_a_chase_takes_over() {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, _) = start_loading(gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    engine.play(2);
    chase(&engine, &sender, ChaseMode::Chase);
    // The chase locks while the track still loads.
    sleep(Duration::from_millis(500));
    open.store(true, Ordering::SeqCst);
    wait_until("seq 2 answered", 3.0, || engine.state().seq >= 2);
    wait_status(&engine, Status::Playing);
    assert_eq!(engine.state().driver, Driver::Chase);
}

fn broken_on(name: &'static str) -> Loader {
    let silent = silence();
    Arc::new(
        move |path: &Path, channels: &[u16], rate, cancel: &AtomicBool| {
            if path.ends_with(name) {
                return Err(MediaError::Decode("broken".into()));
            }
            silent(path, channels, rate, cancel)
        },
    )
}

fn locked(engine: &Engine) -> bool {
    engine
        .status()
        .timecode_in
        .is_some_and(|status| matches!(status.state, ChaseState::Locked { .. }))
}

/// Placed where the timecode is at each seek, and moving on with it.
fn follows_without_playing(engine: &Engine, sender: &Sender, starts_at: u64) {
    wait_until("locked", 3.0, || locked(engine));
    sleep(Duration::from_millis(500));
    let frame_of = |samples: i64| starts_at as f64 + samples as f64 / f64::from(SR) * FPS;
    // A seek lands between the read that missed it and the read that saw it: a stalled runner
    // only widens that window.
    let mut missed_at = Instant::now();
    let mut last = engine.state().position_samples;
    let mut placed = Vec::new();
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(1_500) {
        let before = Instant::now();
        let position = engine.state().position_samples;
        if position != last {
            let frame = frame_of(position);
            let (low, high) = (sender.frame_at(missed_at), sender.frame_at(Instant::now()));
            assert!(
                frame > low - 3.0 && frame < high + 4.0,
                "placed at {frame} while the timecode went from {low} to {high}"
            );
            placed.push(frame);
            last = position;
        }
        missed_at = before;
        sleep(Duration::from_millis(20));
    }
    assert!(
        placed.len() >= 3 && placed.last() > placed.first(),
        "placed at {placed:?}"
    );
}

#[test]
fn a_chase_on_a_track_whose_music_failed_follows_without_playing() {
    let (engine, _) = start_loading(broken_on("a.wav"));
    wait_until("the media problem", 2.0, || {
        matches!(engine.status().problem, Some(Problem::Media(_)))
    });
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    follows_without_playing(&engine, &sender, START);
}

#[test]
fn a_chase_on_a_next_track_whose_music_failed_follows_without_playing() {
    let (engine, _) = start_loading(broken_on("b.wav"));
    let b_at = START + SECONDS * 25;
    engine.set_next(Some(track("b", b_at)), EndAction::Advance);
    engine.seek(2, (SECONDS * u64::from(SR)) as i64 - i64::from(SR) / 2);
    engine.play(3);
    wait_until("on b", 5.0, || {
        engine.state().track_id.as_deref() == Some("b")
    });
    let sender = Sender::new(b_at + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    follows_without_playing(&engine, &sender, b_at);
}

#[test]
fn artnet_out_follows_the_input_on_a_track_whose_music_failed() {
    let (engine, _) = start_loading(broken_on("a.wav"));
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
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("locked", 3.0, || locked(&engine));
    sleep(Duration::from_millis(500));
    let from = Instant::now();
    sleep(Duration::from_millis(1_500));
    drop(engine);

    let sent = sent.lock().unwrap();
    let late: Vec<_> = sent.iter().filter(|(at, _)| *at > from).collect();
    assert!(late.len() > 5, "{} packets", late.len());
    let frames: Vec<f64> = late
        .iter()
        .map(|(at, packet)| {
            let [f, s, m, h] = [packet[14], packet[15], packet[16], packet[17]].map(u64::from);
            let frame = (((h * 60 + m) * 60 + s) * 25 + f) as f64;
            let truth = sender.frame_at(*at);
            assert!((frame - truth).abs() < 6.0, "sent {frame} at {truth}");
            frame
        })
        .collect();
    assert!(frames.last() > frames.first(), "stood at {frames:?}");
}

#[test]
fn a_chase_held_on_a_broken_track_plays_once_a_good_one_loads() {
    let (engine, _) = start_loading(broken_on("a.wav"));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("locked", 3.0, || locked(&engine));
    sleep(Duration::from_millis(500));
    engine.load(2, Some(track("c", START)));
    wait_until("playing", 1.5, || engine.state().status == Status::Playing);
    wait_until("at the timecode", 1.0, || lag(&engine, &sender).abs() < 1.0);
}

#[test]
fn a_play_waiting_for_music_that_fails_is_answered_while_the_chase_has_no_signal() {
    let open = Arc::new(AtomicBool::new(false));
    let gate = open.clone();
    let broken: Loader = Arc::new(move |_: &Path, _: &[u16], _, _: &AtomicBool| {
        while !gate.load(Ordering::SeqCst) {
            sleep(Duration::from_millis(2));
        }
        Err(MediaError::Decode("broken".into()))
    });
    let (engine, _) = start_loading(broken);
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    sender.go_quiet(None);
    engine.play(2);
    wait_until("the play waiting", 2.0, || engine.state().play_pending);
    chase(&engine, &sender, ChaseMode::Chase);
    // With no signal the chase takes the waiting play over, still unanswered.
    wait_until("the play taken over", 2.0, || !engine.state().play_pending);
    assert!(engine.state().seq < 2);
    open.store(true, Ordering::SeqCst);
    wait_until("seq 2 answered", 2.0, || engine.state().seq >= 2);
    assert_ne!(engine.state().status, Status::Playing);
}

#[test]
fn no_loop_while_chasing() {
    let (engine, _) = start();
    let range = || {
        Some(LoopRange {
            track_id: "a".into(),
            // The sender starts 5 s into the track.
            start_sample: u64::from(SR) * 11 / 2,
            end_sample: u64::from(SR) * 6,
        })
    };
    engine.set_loop(range());
    wait_until("the loop", 1.0, || engine.state().loop_range.is_some());
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("no loop", 1.0, || engine.state().loop_range.is_none());
    wait_status(&engine, Status::Playing);
    engine.set_loop(range());
    // The chase plays on past B.
    wait_until("past B", 3.0, || {
        engine.state().position_samples > i64::from(SR) * 13 / 2
    });
    assert_eq!(engine.state().loop_range, None);
    // After the chase the loop stays off.
    engine.stop_chasing();
    wait_until("the app driving", 1.0, || {
        engine.state().driver == Driver::App
    });
    sleep(Duration::from_millis(100));
    assert_eq!(engine.state().loop_range, None);
}

#[test]
fn a_rate_other_than_the_tracks_is_followed_and_reported() {
    let (engine, _) = start();
    // 01:00:05:00 at 30 fps.
    let sender = Sender::new(108_150, FrameRate::F30, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    let status = engine.status().timecode_in.unwrap();
    assert_eq!(status.problem, Some(InProblem::RateMismatch));
    let seconds = engine.state().position_samples as f64 / f64::from(SR);
    assert!((seconds - 5.2).abs() < 0.3, "{seconds} s into the track");
}

fn played_after(events: &Events, after: Instant) -> bool {
    events.lock().unwrap().iter().any(|(at, event)| {
        matches!(event, EngineEvent::Transport(state)
            if *at > after && state.status == Status::Playing)
    })
}

/// Chase locks while the music still decodes, so its play waits for the music.
fn locked_while_loading() -> (Engine, Events, Sender, Arc<AtomicBool>) {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, events) = start_loading(gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("locked", 2.0, || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| matches!(status.state, ChaseState::Locked { .. }))
    });
    sleep(Duration::from_millis(300));
    (engine, events, sender, open)
}

#[test]
fn a_play_waiting_for_the_music_is_dropped_when_chasing_stops() {
    let (engine, events, _sender, open) = locked_while_loading();
    engine.stop_chasing();
    sleep(Duration::from_millis(50));
    let stopped = Instant::now();
    open.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    assert!(
        !played_after(&events, stopped),
        "the chase's play came late"
    );
    assert_ne!(engine.state().status, Status::Playing);
}

#[test]
fn a_play_waiting_when_chasing_stops_before_it_drives_is_answered() {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, _) = start_loading(gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    engine.play(2);
    wait_until("the play waiting", 2.0, || engine.state().play_pending);
    // Stopped before a tick of the chase could take the play over.
    chase(&engine, &sender, ChaseMode::Chase);
    engine.stop_chasing();
    open.store(true, Ordering::SeqCst);
    wait_until("seq 2 answered", 2.0, || engine.state().seq >= 2);
    let state = engine.state();
    assert!(!state.play_pending);
    assert_ne!(state.status, Status::Playing, "the chase's play came late");
}

#[test]
fn a_play_the_chase_took_over_before_it_stops_is_answered_by_the_track() {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, _) = start_loading(gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    sender.go_quiet(None);
    engine.play(2);
    wait_until("the play waiting", 2.0, || engine.state().play_pending);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("the chase took the play over", 2.0, || {
        !engine.state().play_pending
    });
    engine.stop_chasing();
    open.store(true, Ordering::SeqCst);
    wait_until("seq 2 answered", 2.0, || engine.state().seq >= 2);
    assert_ne!(engine.state().status, Status::Playing);
}

#[test]
fn a_play_waiting_for_the_music_is_dropped_when_the_signal_goes() {
    let (engine, events, sender, open) = locked_while_loading();
    sender.go_quiet(None);
    wait_until("no signal", 2.0, || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| status.state == ChaseState::NoSignal)
    });
    let lost = Instant::now();
    open.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    assert!(!played_after(&events, lost), "the chase's play came late");
}

/// A source that says when it is dropped, as a socket frees its port.
struct Bound(Source, Arc<AtomicBool>);

impl TimecodeSource for Bound {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        self.0.poll(out);
    }

    fn problem(&self) -> Option<InputProblem> {
        self.0.problem()
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        self.1.store(false, Ordering::SeqCst);
    }
}

fn bound(engine: &Engine, sender: &Sender, mode: ChaseMode) -> Arc<AtomicBool> {
    let open = Arc::new(AtomicBool::new(true));
    let source = Box::new(Bound(Source(sender.clone()), open.clone()));
    engine.set_timecode_in(Some((source, ChaseConfig::default(), mode)));
    open
}

#[test]
fn closing_timecode_in_frees_the_source_before_it_returns() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    let open = bound(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    engine.close_timecode_in();
    assert!(!open.load(Ordering::SeqCst), "the source is still open");
    assert!(engine.status().timecode_in.is_none());
    wait_until("following", 1.0, || engine.state().driver == Driver::App);
}

#[test]
fn a_new_mode_or_config_keeps_the_source() {
    let (engine, _) = start();
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    let open = bound(&engine, &sender, ChaseMode::Follow);
    let offset = ChaseConfig {
        offset_frames: 25,
        ..ChaseConfig::default()
    };
    engine.set_chase(offset, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    assert_eq!(engine.state().driver, Driver::Chase);
    sleep(Duration::from_millis(500));
    // The offset puts the track a second ahead of the sender.
    let lag = lag(&engine, &sender);
    assert!((lag - 25.0).abs() < 1.0, "{lag} frames off");

    engine.set_chase(offset, ChaseMode::Follow);
    wait_until("following", 1.0, || engine.state().driver == Driver::App);
    assert!(open.load(Ordering::SeqCst), "the source was reopened");
}
