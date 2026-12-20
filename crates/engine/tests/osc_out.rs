//! OSC of the cues on the silent clock: each cue once, when it is heard.

use std::any::Any;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, DeviceInfo, EndAction, Engine, Loader, Media, MediaError,
    MediaInfo, MidiSink, MtcConfig, OpenDevice, OscDestination, OscEvent, OscOutState, OscSink,
    PacketSink, Problem, Status, TrackSpec,
};
use timecode::FrameRate;

const SR: u32 = 48_000;
const WAIT: Duration = Duration::from_secs(5);

type Sent = Arc<Mutex<Vec<(Stamp, u8, Vec<u8>)>>>;

/// When a send went out, and how long its thread had waited to run by then.
#[derive(Clone, Copy)]
struct Stamp {
    at: Instant,
    waited: Option<Duration>,
}

/// Time this thread was ready but not running, which the scheduler alone decides; Linux alone
/// reports it.
fn waited_to_run() -> Option<Duration> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    let nanos = stat.split_whitespace().nth(1)?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

struct Recorder {
    sent: Sent,
    /// Destinations whose sends fail.
    broken: Vec<u8>,
}

impl OscSink for Recorder {
    fn send(&mut self, dest: u8, packet: &[u8]) -> Result<(), String> {
        if self.broken.contains(&dest) {
            return Err("unreachable".into());
        }
        self.sent
            .lock()
            .unwrap()
            .push((stamp(), dest, packet.to_vec()));
        Ok(())
    }
}

fn stamp() -> Stamp {
    Stamp {
        at: Instant::now(),
        waited: waited_to_run(),
    }
}

fn silence() -> Loader {
    Arc::new(|path: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let seconds = if path.ends_with("short.wav") {
            0.3
        } else {
            30.0
        };
        let len = (seconds * f64::from(rate)) as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: SR,
            channels: 2,
            frames: (seconds * f64::from(SR)) as u64,
        };
        Ok::<_, MediaError>((media, info))
    })
}

fn track(id: &str, file: &str, seconds: f64) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(file.into()),
        sample_rate: SR,
        frames: (seconds * f64::from(SR)) as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F30,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn destination(offset_ms: i32) -> OscDestination {
    OscDestination {
        target: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 53_000),
        interface: None,
        offset_ms,
    }
}

fn at(seconds: f64) -> i64 {
    (seconds * f64::from(SR)).round() as i64
}

fn cue(seconds: f64, dest: u8, mark: u8) -> OscEvent {
    OscEvent {
        sample: at(seconds),
        dest,
        bytes: vec![mark],
    }
}

struct Show {
    engine: Engine,
    sent: Sent,
    seq: u64,
    probe: Probe,
}

/// How much this machine oversleeps 1 ms while a test runs: one that stalls threads cannot show
/// the sender's own timing.
struct Probe {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<Duration>>,
    worst: Duration,
}

fn overslept_1_ms() -> Duration {
    let asked = Instant::now();
    spin_sleep::sleep(Duration::from_millis(1));
    asked.elapsed().saturating_sub(Duration::from_millis(1))
}

impl Probe {
    fn start() -> Probe {
        let running = Arc::new(AtomicBool::new(true));
        let flag = running.clone();
        let thread = std::thread::spawn(move || {
            let mut worst = Duration::ZERO;
            while flag.load(Ordering::Relaxed) {
                worst = worst.max(overslept_1_ms());
            }
            worst
        });
        Probe {
            running,
            thread: Some(thread),
            worst: Duration::ZERO,
        }
    }

    fn worst(&mut self) -> Duration {
        self.running.store(false, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            self.worst = thread.join().unwrap();
        }
        self.worst
    }
}

impl Show {
    fn new(offsets: &[i32], broken: Vec<u8>, muted: bool) -> Show {
        Show::on(
            Engine::start_with(silence(), |_| {}),
            offsets,
            broken,
            muted,
        )
    }

    fn on(engine: Engine, offsets: &[i32], broken: Vec<u8>, muted: bool) -> Show {
        let sent: Sent = Arc::default();
        let recorder = Recorder {
            sent: sent.clone(),
            broken,
        };
        let destinations = offsets.iter().copied().map(destination).collect();
        engine.set_osc_with(true, muted, destinations, Box::new(recorder));
        Show {
            engine,
            sent,
            seq: 0,
            probe: Probe::start(),
        }
    }

    /// Two sends `ms` apart within 2 ms, and within what the sender waited to run where the
    /// system reports it: each send late by its wait since the send before it.
    fn apart(&mut self, later: u8, earlier: u8, ms: f64) -> Timing {
        let worst = self.probe.worst();
        if worst > Duration::from_millis(1) {
            return Timing::Unseen(format!("this machine overslept 1 ms by {worst:?}"));
        }
        let (late, early) = (self.when(later), self.when(earlier));
        let apart = late.at.duration_since(early.at).as_secs_f64() * 1e3;
        let since = |stamp: Stamp, before: Option<Stamp>| match (stamp.waited, before) {
            (
                Some(waited),
                Some(Stamp {
                    waited: Some(before),
                    ..
                }),
            ) => waited.saturating_sub(before).as_secs_f64() * 1e3,
            _ => 0.0,
        };
        let (over, under) = (since(late, Some(early)), since(early, self.before(earlier)));
        if apart > ms + 2.0 + over || apart < ms - 2.0 - under {
            return Timing::Off(format!(
                "{apart:.3} ms apart, not {ms} (waits {over:.3} and {under:.3} ms)"
            ));
        }
        Timing::Held
    }

    /// OSC to a new sink, as a change of destinations does.
    fn send_to(&mut self, enabled: bool) -> Sent {
        let sent: Sent = Arc::default();
        let recorder = Recorder {
            sent: sent.clone(),
            broken: vec![],
        };
        let destinations = vec![destination(0)];
        self.engine
            .set_osc_with(enabled, false, destinations, Box::new(recorder));
        self.sent = sent.clone();
        sent
    }

    fn load(&mut self, events: Vec<OscEvent>) {
        self.engine.set_osc_events("a", events);
        self.seq += 1;
        self.engine.load(self.seq, Some(track("a", "a.wav", 30.0)));
        self.wait(|state| state.track_id.as_deref() == Some("a"));
    }

    fn play(&mut self) {
        self.seq += 1;
        self.engine.play(self.seq);
        self.wait(|state| state.status == Status::Playing);
    }

    fn pause(&mut self) {
        self.seq += 1;
        self.engine.pause(self.seq);
        self.wait(|state| state.status == Status::Paused);
    }

    fn seek(&mut self, seconds: f64) {
        self.seek_to(at(seconds));
    }

    fn seek_to(&mut self, position: i64) {
        self.seq += 1;
        let seq = self.seq;
        self.engine.seek(seq, position);
        self.wait(|state| state.seq >= seq);
    }

    fn wait(&self, done: impl Fn(&cuebo_engine::TransportState) -> bool) {
        let until = Instant::now() + WAIT;
        while !done(&self.engine.state()) {
            assert!(Instant::now() < until, "{:?}", self.engine.state());
            sleep(Duration::from_millis(2));
        }
    }

    fn played_past(&self, seconds: f64) {
        self.wait(|state| state.position_samples > at(seconds));
    }

    fn wait_sent(&self, count: usize) {
        let until = Instant::now() + WAIT;
        while self.sent.lock().unwrap().len() < count {
            assert!(Instant::now() < until, "{:?}", self.marks());
            sleep(Duration::from_millis(1));
        }
    }

    fn marks(&self) -> Vec<u8> {
        let sent = self.sent.lock().unwrap();
        sent.iter().map(|(_, _, bytes)| bytes[0]).collect()
    }

    fn before(&self, mark: u8) -> Option<Stamp> {
        let sent = self.sent.lock().unwrap();
        let index = sent.iter().position(|(_, _, bytes)| bytes[0] == mark)?;
        index.checked_sub(1).map(|before| sent[before].0)
    }

    fn when(&self, mark: u8) -> Stamp {
        let sent = self.sent.lock().unwrap();
        sent.iter()
            .find(|(_, _, bytes)| bytes[0] == mark)
            .map(|(stamp, _, _)| *stamp)
            .unwrap()
    }
}

enum Timing {
    Held,
    Off(String),
    /// The machine stalled threads, so the sender's own timing does not show.
    Unseen(String),
}

/// Runs a show up to three times until its sends keep time. Where the system does not report
/// what the sender waited to run, a stall of the sender alone still does not come back three
/// runs in a row, while a fault in the timing does.
fn timed(run: impl Fn() -> Vec<Timing>) {
    let mut off = Vec::new();
    for _ in 0..3 {
        let mut held = true;
        for timing in run() {
            match timing {
                Timing::Held => {}
                Timing::Off(why) => {
                    held = false;
                    off.push(why);
                }
                Timing::Unseen(why) => {
                    held = false;
                    eprintln!("timing not checked: {why}");
                }
            }
        }
        if held {
            return;
        }
    }
    assert!(off.is_empty(), "{off:?}");
}

#[test]
fn each_cue_goes_out_once_when_it_is_heard() {
    timed(|| {
        let mut show = Show::new(&[0], vec![], false);
        show.load(vec![cue(0.2, 0, 1), cue(0.7, 0, 2)]);
        show.play();
        show.wait_sent(2);
        show.played_past(0.9);
        assert_eq!(show.marks(), [1, 2]);
        let status = show.engine.status().osc;
        assert_eq!(status.len(), 1);
        assert_eq!(status[0].state, OscOutState::Sending);
        assert_eq!((status[0].sent, status[0].missed), (2, 0));
        vec![show.apart(2, 1, 500.0)]
    });
}

#[test]
fn a_seek_past_a_cue_does_not_send_it() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.3, 0, 1), cue(0.8, 0, 2)]);
    show.seek(0.5);
    show.play();
    show.wait_sent(1);
    show.played_past(1.0);
    assert_eq!(show.marks(), [2]);
}

#[test]
fn a_seek_back_sends_the_cues_again() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.2, 0, 1)]);
    show.play();
    show.played_past(0.8);
    show.seek(0.0);
    show.wait_sent(2);
    assert_eq!(show.marks(), [1, 1]);
}

#[test]
fn a_short_seek_back_sends_nothing_again() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.3, 0, 1), cue(0.9, 0, 2)]);
    show.play();
    show.played_past(0.45);
    show.seek(0.15);
    show.wait_sent(2);
    assert_eq!(show.marks(), [1, 2]);
}

#[test]
fn pausing_and_playing_on_does_not_send_again() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.3, 0, 1), cue(0.9, 0, 2)]);
    show.play();
    show.wait_sent(1);
    show.pause();
    // Back onto the cue itself: it was heard before the pause.
    show.seek(0.3);
    show.play();
    show.wait_sent(2);
    assert_eq!(show.marks(), [1, 2]);
}

#[test]
fn a_cue_where_it_paused_goes_out_once_it_plays() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.5, 0, 1)]);
    show.seek(0.5);
    show.play();
    show.wait_sent(1);
    show.played_past(0.7);
    assert_eq!(show.marks(), [1]);
}

#[test]
fn a_seek_to_where_it_plays_sends_nothing_again() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.2, 0, 1), cue(0.9, 0, 2)]);
    show.play();
    show.wait_sent(1);
    let here = show.engine.state().position_samples;
    show.seek_to(here);
    show.wait_sent(2);
    assert_eq!(show.marks(), [1, 2]);
}

#[test]
fn cues_at_one_sample_go_out_in_their_order() {
    let mut show = Show::new(&[0, 0, 0], vec![], false);
    show.load(vec![
        cue(0.2, 2, 1),
        cue(0.2, 0, 2),
        cue(0.2, 1, 3),
        cue(0.2, 0, 4),
    ]);
    show.play();
    show.wait_sent(4);
    assert_eq!(show.marks(), [1, 2, 3, 4]);
    let dests: Vec<u8> = show.sent.lock().unwrap().iter().map(|s| s.1).collect();
    assert_eq!(dests, [2, 0, 1, 0]);
}

#[test]
fn offsets_move_each_destination() {
    timed(|| {
        let mut show = Show::new(&[-100, 0, 150], vec![], false);
        show.load(vec![cue(0.4, 0, 1), cue(0.4, 1, 2), cue(0.4, 2, 3)]);
        show.play();
        show.wait_sent(3);
        assert_eq!(show.marks(), [1, 2, 3]);
        vec![show.apart(2, 1, 100.0), show.apart(3, 2, 150.0)]
    });
}

#[test]
fn the_next_track_sends_from_its_first_sample() {
    timed(|| next_track_from_its_first_sample(Show::new(&[0], vec![], false)));
}

/// A with its cue, then B, on a device that renders the switch to B some 340 ms before it is
/// heard: before A's cue at 0.1 s.
fn far_ahead_into_b(sending: impl FnOnce(&Engine)) -> Show {
    let mut show = Show::on(on_big_buffers(8_192, 8_192), &[0], vec![], false);
    sending(&show.engine);
    show.engine.set_osc_events("a", vec![cue(0.1, 0, 1)]);
    show.engine
        .set_osc_events("b", vec![cue(0.0, 0, 2), cue(0.2, 0, 3)]);
    show.seq += 1;
    show.engine
        .load(show.seq, Some(track("a", "short.wav", 0.3)));
    show.engine
        .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
    show.wait(|state| state.track_id.as_deref() == Some("a"));
    show.play();
    show.wait(|state| state.track_id.as_deref() == Some("b") && state.position_samples > at(0.25));
    show
}

#[test]
fn a_cue_before_the_switch_goes_out_on_a_device_that_renders_far_ahead() {
    let show = far_ahead_into_b(|_| {});
    show.wait_sent(3);
    assert_eq!(show.marks(), [1, 2, 3]);
}

#[test]
fn artnet_sends_all_of_a_before_the_switch_on_a_device_that_renders_far_ahead() {
    let frames: Frames = Arc::default();
    let sink = Box::new(ArtnetRecorder(frames.clone()));
    far_ahead_into_b(|engine| {
        engine.set_artnet_with(
            ArtnetConfig {
                enabled: true,
                interface: None,
                target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
                offset_frames: 0,
            },
            sink,
        )
    });
    // The first is A's frame sent while it stands.
    let sent = frames.lock().unwrap()[1..].to_vec();
    assert_no_gap(sent.iter().map(|(at, _)| *at), Duration::from_millis(100));
    let mut frames: Vec<u8> = sent.iter().map(|(_, tc)| tc[0]).collect();
    frames.dedup();
    // A is 9 frames at 30 fps. Past them the switch to B is timed by the anchor after it (#64).
    let b = frames
        .iter()
        .skip(1)
        .position(|&frame| frame == 0)
        .map(|b| b + 1);
    let a = b.map_or(&frames[..], |b| &frames[..b]);
    assert!(a.starts_with(&[0, 1, 2, 3, 4, 5, 6, 7, 8]), "{frames:?}");
}

type Stamps = Arc<Mutex<Vec<Instant>>>;

struct MtcRecorder(Stamps);

impl MidiSink for MtcRecorder {
    fn send(&mut self, _: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().push(Instant::now());
        Ok(())
    }
}

#[test]
fn mtc_runs_on_through_the_end_of_a_on_a_device_that_renders_far_ahead() {
    let stamps: Stamps = Arc::default();
    let sink = Box::new(MtcRecorder(stamps.clone()));
    far_ahead_into_b(|engine| {
        engine.set_mtc_with(
            MtcConfig {
                enabled: true,
                port: None,
                offset_frames: 0,
            },
            sink,
        )
    });
    // The first is A's full frame, sent while it stands. Quarter frames go out every 8 ms.
    let stamps = stamps.lock().unwrap()[1..].to_vec();
    assert_no_gap(stamps.into_iter(), Duration::from_millis(100));
}

/// Over the 400 ms from the first of `stamps`: through A's end and into B.
fn assert_no_gap(stamps: impl Iterator<Item = Instant>, most: Duration) {
    let stamps: Vec<_> = stamps.collect();
    let first = *stamps.first().expect("nothing sent");
    let until = first + Duration::from_millis(400);
    assert!(
        stamps.last().is_some_and(|last| *last >= until),
        "nothing sent into B"
    );
    let gap = stamps
        .windows(2)
        .filter(|pair| pair[0] < until)
        .map(|pair| pair[1] - pair[0])
        .max()
        .unwrap_or_default();
    assert!(gap < most, "nothing sent for {gap:?}");
}

#[test]
fn a_new_load_before_the_switch_is_heard_drops_the_rest_of_a() {
    let mut show = Show::on(on_big_buffers(8_192, 8_192), &[0], vec![], false);
    show.engine
        .set_osc_events("a", vec![cue(0.15, 0, 5), cue(0.27, 0, 1)]);
    show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
    show.engine.set_osc_events("c", vec![cue(0.0, 0, 4)]);
    show.seq += 1;
    show.engine
        .load(show.seq, Some(track("a", "short.wav", 0.3)));
    show.engine
        .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
    show.wait(|state| state.track_id.as_deref() == Some("a"));
    show.play();
    // Rendered at least 170 ms ahead, the switch to B is fed once 0.15 s of A is heard.
    show.wait_sent(1);
    show.seq += 1;
    show.engine.load(show.seq, Some(track("c", "b.wav", 30.0)));
    show.wait(|state| state.track_id.as_deref() == Some("c"));
    show.play();
    show.wait_sent(2);
    sleep(Duration::from_millis(500));
    assert_eq!(show.marks(), [5, 4]);
}

fn on_big_buffers(frames: usize, ahead: u64) -> Engine {
    let engine = Engine::start_with_devices(
        silence(),
        Arc::new(BigBuffers(frames, ahead)),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("big"));
    engine
}

type Frames = Arc<Mutex<Vec<(Instant, [u8; 4])>>>;

struct ArtnetRecorder(Frames);

impl PacketSink for ArtnetRecorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        let timecode = [packet[14], packet[15], packet[16], packet[17]];
        self.0.lock().unwrap().push((Instant::now(), timecode));
        Ok(())
    }
}

fn next_track_from_its_first_sample(mut show: Show) -> Vec<Timing> {
    show.engine.set_osc_events("a", vec![cue(0.1, 0, 1)]);
    show.engine
        .set_osc_events("b", vec![cue(0.0, 0, 2), cue(0.2, 0, 3)]);
    show.seq += 1;
    show.engine
        .load(show.seq, Some(track("a", "short.wav", 0.3)));
    show.engine
        .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
    show.wait(|state| state.track_id.as_deref() == Some("a"));
    show.play();
    show.wait_sent(3);
    assert_eq!(show.marks(), [1, 2, 3]);
    // A ends at 0.3 s and B starts there.
    vec![show.apart(2, 1, 200.0), show.apart(3, 2, 200.0)]
}

#[test]
fn muted_sends_nothing_and_unmuting_sends_nothing_missed() {
    let mut show = Show::new(&[0], vec![], true);
    show.load(vec![cue(0.2, 0, 1), cue(0.8, 0, 2)]);
    show.play();
    show.played_past(0.4);
    assert!(show.marks().is_empty());
    show.engine.set_osc(true, false, vec![destination(0)]);
    show.wait_sent(1);
    show.played_past(1.0);
    assert_eq!(show.marks(), [2]);
}

#[test]
fn a_failing_destination_counts_its_misses_and_stops_nothing() {
    let mut show = Show::new(&[0, 0], vec![0], false);
    show.load(vec![
        cue(0.1, 0, 1),
        cue(0.2, 1, 2),
        cue(0.3, 0, 3),
        cue(0.4, 0, 4),
        cue(0.5, 1, 5),
    ]);
    show.play();
    show.wait_sent(2);
    show.played_past(0.6);
    assert_eq!(show.marks(), [2, 5]);
    let until = Instant::now() + WAIT;
    loop {
        let status = show.engine.status().osc;
        let counts: Vec<(u64, u64)> = status.iter().map(|s| (s.sent, s.missed)).collect();
        if counts == [(0, 3), (2, 0)] {
            break;
        }
        assert!(Instant::now() < until, "{counts:?}");
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn editing_the_cues_while_playing_sends_each_once() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.2, 0, 1), cue(0.9, 0, 2)]);
    show.play();
    show.wait_sent(1);
    show.engine
        .set_osc_events("a", vec![cue(0.2, 0, 1), cue(0.6, 0, 3), cue(0.9, 0, 2)]);
    show.wait_sent(3);
    show.played_past(1.1);
    assert_eq!(show.marks(), [1, 3, 2]);
}

#[test]
fn off_sends_nothing() {
    let engine = Engine::start_with(silence(), |_| {});
    let sent: Sent = Arc::default();
    let recorder = Recorder {
        sent: sent.clone(),
        broken: vec![],
    };
    engine.set_osc_with(false, false, vec![destination(0)], Box::new(recorder));
    engine.set_osc_events("a", vec![cue(0.1, 0, 1)]);
    engine.load(1, Some(track("a", "a.wav", 30.0)));
    engine.play(2);
    sleep(Duration::from_millis(400));
    assert!(sent.lock().unwrap().is_empty());
    let status = engine.status().osc;
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].state, OscOutState::Off);
}

#[test]
fn turning_osc_on_while_playing_sends_nothing_from_before() {
    let mut show = Show::new(&[0], vec![], false);
    show.send_to(false);
    let cues = (1..=6)
        .map(|k| cue(0.2 * f64::from(k), 0, k as u8))
        .collect();
    show.load(cues);
    show.play();
    show.played_past(0.9);
    show.send_to(true);
    show.wait_sent(2);
    show.played_past(1.3);
    // 1.0 s may or may not have been heard yet when it turned on.
    let marks = show.marks();
    assert!(marks == [5, 6] || marks == [6], "{marks:?}");
}

#[test]
fn a_new_address_while_playing_sends_nothing_again() {
    let mut show = Show::new(&[0], vec![], false);
    let cues = (1..=6)
        .map(|k| cue(0.2 * f64::from(k), 0, k as u8))
        .collect();
    show.load(cues);
    show.play();
    show.wait_sent(4);
    let before = show.marks();
    let after = show.send_to(true);
    show.played_past(1.3);
    let after: Vec<u8> = after.lock().unwrap().iter().map(|(_, _, b)| b[0]).collect();
    let mut all = before.clone();
    all.extend(&after);
    // Each cue once, over both destinations together.
    assert_eq!(all, [1, 2, 3, 4, 5, 6], "{before:?} then {after:?}");
}

const BUFFER: usize = 8_192;

/// Renders buffers of `.0` frames once their first sample is due less `.1` frames, so with no
/// lead the anchor heard is up to a buffer behind the playhead.
struct BigBuffers(usize, u64);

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

impl Devices for BigBuffers {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: None,
            name: "big".into(),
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
        let (buffer, ahead) = (self.0, self.1);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; buffer * 2];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(SR) / 1_000_000_000;
                while clock <= due + ahead {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(SR);
                    renderer.render(&mut out, at);
                    beat.callback();
                    clock += buffer as u64;
                }
                sleep(Duration::from_millis(2));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: "big".into(),
                channels: 2,
                sample_rate: SR,
            },
            health,
            stream: Box::new(Rendering {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        })
    }
}

#[test]
fn a_new_address_sends_nothing_heard_since_the_anchor_in_effect() {
    let engine = on_big_buffers(BUFFER, 0);
    let before: Sent = Arc::default();
    let recorder = Recorder {
        sent: before.clone(),
        broken: vec![],
    };
    engine.set_osc_with(true, false, vec![destination(0)], Box::new(recorder));
    // 50 ms into the third buffer, well before the fourth.
    let third = 2 * BUFFER as i64;
    let mark = |k: i64, mark: u8| OscEvent {
        sample: k,
        dest: 0,
        bytes: vec![mark],
    };
    let cues = vec![
        mark(third + at(0.05), 1),
        mark(4 * BUFFER as i64 + at(0.05), 2),
    ];
    engine.set_osc_events("a", cues);
    engine.load(1, Some(track("a", "a.wav", 30.0)));
    engine.play(2);
    let until = Instant::now() + WAIT;
    while before.lock().unwrap().is_empty() {
        assert!(Instant::now() < until, "the first cue never went out");
        sleep(Duration::from_millis(1));
    }
    let after: Sent = Arc::default();
    let recorder = Recorder {
        sent: after.clone(),
        broken: vec![],
    };
    engine.set_osc_with(true, false, vec![destination(0)], Box::new(recorder));
    let until = Instant::now() + WAIT;
    while engine.state().position_samples < 5 * BUFFER as i64 {
        assert!(Instant::now() < until, "{:?}", engine.state());
        sleep(Duration::from_millis(2));
    }
    let marks = |sent: &Sent| -> Vec<u8> { sent.lock().unwrap().iter().map(|s| s.2[0]).collect() };
    assert_eq!((marks(&before), marks(&after)), (vec![1], vec![2]));
}

fn status_sent(engine: &Engine) -> Vec<(u64, u64)> {
    let status = engine.status().osc;
    status.iter().map(|out| (out.sent, out.missed)).collect()
}

fn wait_counted(engine: &Engine, counted: &[(u64, u64)]) {
    let until = Instant::now() + WAIT;
    while status_sent(engine) != counted {
        assert!(Instant::now() < until, "{:?}", status_sent(engine));
        sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_state_goes_at_once_to_every_destination_and_is_counted() {
    let show = Show::new(&[0, 0, 0], vec![1], false);
    show.engine.set_osc_state(Some(vec![7]));
    show.wait_sent(2);
    wait_counted(&show.engine, &[(1, 0), (0, 1), (1, 0)]);
    let sent = show.sent.lock().unwrap().clone();
    let to: Vec<(u8, u8)> = sent
        .iter()
        .map(|(_, dest, bytes)| (*dest, bytes[0]))
        .collect();
    assert_eq!(to, [(0, 7), (2, 7)]);
}

#[test]
fn muted_holds_the_state_and_unmuting_sends_it_once() {
    let show = Show::new(&[0], vec![], true);
    show.engine.set_osc_state(Some(vec![7]));
    show.engine.set_osc_state(Some(vec![8]));
    sleep(Duration::from_millis(100));
    assert!(show.marks().is_empty());
    // The same place without a sink keeps the recorder: only the mute changes.
    show.engine.set_osc(true, false, vec![destination(0)]);
    show.wait_sent(1);
    show.engine.set_osc(true, false, vec![destination(0)]);
    sleep(Duration::from_millis(100));
    assert_eq!(show.marks(), [8]);
}

#[test]
fn new_destinations_get_the_last_state_and_none_stops_it() {
    let mut show = Show::new(&[0], vec![], false);
    show.engine.set_osc_state(Some(vec![7]));
    show.wait_sent(1);
    let again = show.send_to(true);
    show.wait_sent(1);
    assert_eq!(again.lock().unwrap()[0].2, [7]);
    show.engine.set_osc_state(None);
    let after = show.send_to(true);
    sleep(Duration::from_millis(100));
    assert!(after.lock().unwrap().is_empty());
}

#[test]
fn off_sends_no_state() {
    let mut show = Show::new(&[0], vec![], false);
    let off = show.send_to(false);
    show.engine.set_osc_state(Some(vec![7]));
    sleep(Duration::from_millis(100));
    assert!(off.lock().unwrap().is_empty());
    let on = show.send_to(true);
    show.wait_sent(1);
    assert_eq!(on.lock().unwrap()[0].2, [7]);
}

#[test]
fn unmuting_onto_new_destinations_sends_the_state_once() {
    let mut show = Show::new(&[0], vec![], true);
    show.engine.set_osc_state(Some(vec![7]));
    let again = show.send_to(true);
    show.wait_sent(1);
    sleep(Duration::from_millis(100));
    assert_eq!(again.lock().unwrap().len(), 1);
}
