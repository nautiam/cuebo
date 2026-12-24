//! OSC of the cues on the silent clock: each cue once, when it is heard.

use std::any::Any;
use std::cell::Cell;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, DeviceInfo, EndAction, Engine, EngineEvent, Loader, LoopRange,
    Media, MediaError, MediaInfo, MidiSink, MtcConfig, OpenDevice, OscDestination, OscEvent,
    OscOutState, OscSink, PacketSink, Problem, Status, TrackSpec, TransportState,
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

/// Decodes `file` only once `go` is set.
fn holding(file: &'static str, go: Arc<AtomicBool>) -> Loader {
    let decode = silence();
    Arc::new(
        move |path: &Path, ltc: &[u16], rate: u32, cancel: &AtomicBool| {
            while path.ends_with(file)
                && !go.load(Ordering::SeqCst)
                && !cancel.load(Ordering::SeqCst)
            {
                sleep(Duration::from_millis(1));
            }
            decode(path, ltc, rate, cancel)
        },
    )
}

fn silence() -> Loader {
    Arc::new(|path: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let seconds = if path.ends_with("short.wav") {
            0.3
        } else if path.ends_with("tenth.wav") {
            0.1
        } else if path.ends_with("one.wav") {
            1.0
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
    /// The most a sleep of `wait` ran over.
    overslept: Cell<Duration>,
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
            overslept: Cell::default(),
        }
    }

    /// The most this thread, the device's and the engine's were held back, one after the other,
    /// as far as sleeps show.
    fn held(&mut self) -> Duration {
        self.probe.worst() * 2 + self.overslept.get()
    }

    /// Two sends `ms` apart within 2 ms, and within what the sender waited to run where the
    /// system reports it: each send late by its wait since the send before it.
    fn apart(&mut self, later: u8, earlier: u8, ms: f64) -> Timing {
        let worst = self.probe.worst();
        if worst > Duration::from_millis(1) {
            return Timing::Stalled(format!("this machine overslept 1 ms by {worst:?}"));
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
            let (asked, step) = (Instant::now(), Duration::from_millis(2));
            sleep(step);
            let over = asked.elapsed().saturating_sub(step);
            self.overslept.set(self.overslept.get().max(over));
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

    /// False when they are not sent `within`, rather than failing.
    fn reached_sent(&self, count: usize, within: Duration) -> bool {
        let until = Instant::now() + within;
        while self.sent.lock().unwrap().len() < count {
            if Instant::now() >= until {
                return false;
            }
            sleep(Duration::from_millis(1));
        }
        true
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

    /// False when `done` is not reached `within`, rather than failing.
    fn reached(
        &self,
        within: Duration,
        done: impl Fn(&cuebo_engine::TransportState) -> bool,
    ) -> bool {
        let until = Instant::now() + within;
        while !done(&self.engine.state()) {
            if Instant::now() >= until {
                return false;
            }
            sleep(Duration::from_millis(1));
        }
        true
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
    /// What the show needed to check its timing did not happen.
    Unseen(String),
    /// The machine stalled threads, so the sender's own timing does not show.
    Stalled(String),
}

/// Runs a show up to three times until its sends keep time. Where the system does not report
/// what the sender waited to run, a stall of the sender alone still does not come back three
/// runs in a row, while a fault in the timing does.
fn timed(run: impl Fn() -> Vec<Timing>) {
    const RUNS: usize = 3;
    let (mut off, mut unseen, mut stalled) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..RUNS {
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
                    unseen.push(why);
                }
                Timing::Stalled(why) => {
                    held = false;
                    stalled.push(why);
                }
            }
        }
        if held {
            return;
        }
    }
    assert!(off.is_empty(), "{off:?}");
    // A run that missed what it needed checked nothing. When the other runs stalled, the
    // machine was loaded, which is no fault of the sender.
    assert!(
        unseen.is_empty() || !stalled.is_empty(),
        "timing not checked in {RUNS} runs: {unseen:?} {stalled:?}"
    );
    eprintln!("timing not checked in {RUNS} runs: {unseen:?} {stalled:?}");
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

/// Rounds of an A–B loop `ms` long, with a cue at A, in the middle, just before B, at B and past
/// it: the first three once a round, in order, and no round without them.
fn each_round_sends_its_cues(ms: u64, offset_ms: i32) {
    rounds_send_their_cues(ms, offset_ms, || {
        let engine = Engine::start_with(silence(), |_| {});
        (engine, Starts::default(), Starts::default())
    });
}

/// `engine`: also when each buffer is heard and when it was rendered, on a device that tells.
fn rounds_send_their_cues(ms: u64, offset_ms: i32, engine: impl Fn() -> (Engine, Starts, Starts)) {
    const A: f64 = 1.0;
    let length = ms as f64 / 1e3;
    let rounds = (1_500 / ms).max(4) as usize;
    timed(|| {
        let (engine, starts, rendered) = engine();
        let mut show = Show::on(engine, &[offset_ms], vec![], false);
        show.load(vec![
            cue(A, 0, 1),
            cue(A + length / 2.0, 0, 2),
            cue(A + length - 0.005, 0, 3),
            cue(A + length, 0, 8),
            cue(A + length + 0.01, 0, 9),
        ]);
        show.engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            sample_rate: SR,
            start_sample: at(A) as u64,
            end_sample: at(A + length) as u64,
        }));
        show.wait(|state| state.loop_range.is_some());
        show.seek(A);
        show.play();
        let all = show.reached_sent(
            3 * rounds,
            Duration::from_millis(ms * rounds as u64 + 1_000),
        );
        let marks = show.marks();
        // A sender held up for long rounds behind sends the round it is in, not those it missed.
        let worst = show.probe.worst();
        if worst > Duration::from_millis(10) {
            return vec![Timing::Stalled(format!("overslept 1 ms by {worst:?}"))];
        }
        // The device's own thread can oversleep while the probe's does not.
        let late = rendered_late(&starts, &rendered);
        if late > Duration::from_millis(10) {
            return vec![Timing::Stalled(format!("rendered a buffer {late:?} late"))];
        }
        let expected: Vec<u8> = [1, 2, 3].into_iter().cycle().take(marks.len()).collect();
        if !all || marks != expected {
            return vec![Timing::Off(format!(
                "{ms} ms, offset {offset_ms}: {marks:?}"
            ))];
        }
        let sent = show.sent.lock().unwrap();
        let took = sent[3 * (rounds - 1)].0.at.duration_since(sent[0].0.at);
        let played = took.as_secs_f64() / length;
        // The first round of an early destination goes out as it plays, at A.
        if (played - (rounds - 1) as f64).abs() > 0.5 {
            return vec![Timing::Off(format!("{ms} ms: {rounds} rounds in {took:?}"))];
        }
        vec![Timing::Held]
    });
}

#[test]
fn a_loop_shorter_than_half_a_second_sends_its_cues_each_round() {
    for ms in [40, 300, 450, 490] {
        each_round_sends_its_cues(ms, 0);
    }
}

/// Each buffer has two or more of its jumps.
#[test]
fn a_loop_shorter_than_a_buffer_sends_its_cues_each_round() {
    for ahead in [1, 3] {
        rounds_send_their_cues(40, 0, || {
            let (engine, starts, rendered, _) = on_big_buffers_with(4_096, ahead, |_| {});
            (engine, starts, rendered)
        });
    }
}

#[test]
fn a_loop_longer_than_half_a_second_sends_its_cues_each_round() {
    for ms in [510, 600] {
        each_round_sends_its_cues(ms, 0);
    }
}

#[test]
fn a_short_loop_sends_its_cues_each_round_to_a_late_or_an_early_destination() {
    for ms in [40, 300] {
        for offset_ms in [100, -100] {
            each_round_sends_its_cues(ms, offset_ms);
        }
    }
}

#[test]
fn a_cue_added_in_a_short_loop_goes_out_once_a_round_from_then_on() {
    timed(|| {
        let mut show = Show::new(&[0], vec![], false);
        let first = vec![cue(1.05, 0, 1), cue(1.2, 0, 3)];
        show.load(first.clone());
        show.engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            sample_rate: SR,
            start_sample: at(1.0) as u64,
            end_sample: at(1.3) as u64,
        }));
        show.wait(|state| state.loop_range.is_some());
        show.seek(1.0);
        show.play();
        // Just after the first cue of the third round.
        let before = show.reached_sent(5, WAIT);
        let edited = [first, vec![cue(1.02, 0, 4), cue(1.12, 0, 2)]].concat();
        show.engine.set_osc_events("a", edited);
        let all = before && show.reached_sent(15, WAIT);
        let marks = show.marks();
        let worst = show.probe.worst();
        if worst > Duration::from_millis(10) {
            return vec![Timing::Stalled(format!("overslept 1 ms by {worst:?}"))];
        }
        let expected = [1, 3, 1, 3, 1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3];
        if !all || marks[..15] != expected {
            return vec![Timing::Off(format!("{marks:?}"))];
        }
        vec![Timing::Held]
    });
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
fn a_cue_heard_before_a_pause_goes_out_late_and_once() {
    let mut show = Show::new(&[250], vec![], false);
    show.load(vec![cue(0.2, 0, 1), cue(0.8, 0, 2)]);
    show.play();
    show.played_past(0.2);
    show.pause();
    show.wait_sent(1);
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
    timed(|| next_track_from_its_first_sample(&mut Show::new(&[0], vec![], false)));
}

#[test]
fn the_next_track_sends_from_its_first_sample_inside_a_buffer() {
    // Timed by the anchor of the buffer after, mark 2 would go out as late as A ends short of it.
    timed(|| next_track_on_big_buffers(BUFFER, 1_024));
}

#[test]
fn the_next_track_sends_from_its_first_sample_inside_a_4096_sample_buffer() {
    timed(|| next_track_on_big_buffers(4_096, 1_024));
}

#[test]
fn a_cue_before_the_switch_goes_out_on_a_device_that_renders_far_ahead() {
    // The switch to B is rendered some 340 ms before it is heard: before A's cue at 0.1 s (#69).
    timed(|| next_track_on_big_buffers(BUFFER, 8_192));
}

fn next_track_on_big_buffers(frames: usize, ahead: u64) -> Vec<Timing> {
    let (engine, starts) = on_big_buffers(frames, ahead);
    let mut show = Show::on(engine, &[0], vec![], false);
    let timing = next_track_from_its_first_sample(&mut show);
    // Near a buffer's end only the timing goes unchecked, never which marks went out.
    if show.marks() != [1, 2, 3] {
        return timing;
    }
    let switch = show.when(1).at + Duration::from_millis(200);
    near_a_buffer_end(&starts, frames, switch).map_or(timing, |unseen| vec![unseen])
}

type Starts = Arc<Mutex<Vec<Instant>>>;

/// When each buffer's first sample is heard.
fn on_big_buffers(frames: usize, ahead: u64) -> (Engine, Starts) {
    let (engine, starts, _, _) = on_big_buffers_with(frames, ahead, |_| {});
    (engine, starts)
}

/// Also when each buffer was rendered, in the order of the starts.
fn on_big_buffers_with(
    frames: usize,
    ahead: u64,
    events: impl Fn(EngineEvent) + Send + 'static,
) -> (Engine, Starts, Starts, Arc<Plug>) {
    on_big_buffers_loading(silence(), frames, ahead, events)
}

fn on_big_buffers_loading(
    loader: Loader,
    frames: usize,
    ahead: u64,
    events: impl Fn(EngineEvent) + Send + 'static,
) -> (Engine, Starts, Starts, Arc<Plug>) {
    let (starts, rendered) = (Starts::default(), Starts::default());
    let plug = Arc::<Plug>::default();
    let devices = BigBuffers {
        frames,
        ahead,
        starts: starts.clone(),
        rendered: rendered.clone(),
        plug: Arc::clone(&plug),
    };
    let engine =
        Engine::start_with_devices(loader, Arc::new(devices), StreamConfig::in_memory_only(), {
            let plug = plug.clone();
            move |event| {
                plug.hold(&event);
                events(event)
            }
        });
    engine.set_device(Some("big"));
    // Played before it opens, the track would move onto it mid-way: a clock change of its own.
    let until = Instant::now() + WAIT;
    while engine.status().device.is_none() {
        assert!(Instant::now() < until, "big never opened");
        sleep(Duration::from_millis(1));
    }
    (engine, starts, rendered, plug)
}

/// The most a buffer was rendered past the time its first sample is heard.
fn rendered_late(starts: &Starts, rendered: &Starts) -> Duration {
    let (starts, rendered) = (starts.lock().unwrap(), rendered.lock().unwrap());
    let late = starts.iter().zip(rendered.iter());
    late.map(|(start, rendered)| rendered.saturating_duration_since(*start))
        .max()
        .unwrap_or_default()
}

/// A switch this near a buffer's end is anchored about as soon by the buffer after: such a run
/// shows nothing of the switch's own anchor.
fn near_a_buffer_end(starts: &Starts, frames: usize, switch: Instant) -> Option<Timing> {
    let starts = starts.lock().unwrap();
    let start = starts.iter().rev().find(|start| **start <= switch)?;
    let buffer = Duration::from_nanos(frames as u64 * 1_000_000_000 / u64::from(SR));
    let left = buffer.saturating_sub(switch.duration_since(*start));
    (left < Duration::from_millis(4))
        .then(|| Timing::Unseen(format!("A ended {left:?} before a buffer's end")))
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

#[test]
fn artnet_sends_the_next_track_from_its_first_sample_inside_a_buffer() {
    timed(|| artnet_into_b(4_096, 1_024));
}

#[test]
fn artnet_sends_the_next_track_from_its_first_sample_inside_a_1024_sample_buffer() {
    timed(|| artnet_into_b(1_024, 1_024));
}

#[test]
fn artnet_sends_all_of_a_before_the_switch_on_a_device_that_renders_far_ahead() {
    timed(|| artnet_into_b(BUFFER, 8_192));
}

/// Art-Net and MTC run on the sender OSC does: however far ahead the switch is rendered, B's first
/// frame comes a frame after A's last (#69).
fn artnet_into_b(buffer: usize, ahead: u64) -> Vec<Timing> {
    let (engine, starts) = on_big_buffers(buffer, ahead);
    let mut show = Show::on(engine, &[0], vec![], false);
    let frames: Frames = Arc::default();
    show.engine.set_artnet_with(
        ArtnetConfig {
            enabled: true,
            interface: None,
            target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
            offset_frames: 0,
        },
        Box::new(ArtnetRecorder(frames.clone())),
    );
    show.seq += 1;
    show.engine
        .load(show.seq, Some(track("a", "short.wav", 0.3)));
    show.engine
        .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
    show.wait(|state| state.track_id.as_deref() == Some("a"));
    show.play();
    show.wait(|state| state.track_id.as_deref() == Some("b") && state.position_samples > at(0.1));
    // A's last frame is due 33.3 ms before the switch.
    if let Some(unseen) = overslept(&mut show, Duration::from_millis(30)) {
        return vec![unseen];
    }
    let frames = frames.lock().unwrap().clone();
    // A is 9 frames at 30 fps: 00:00:00:08 is its last, then B's 00:00:00:00.
    let last = frames
        .iter()
        .position(|(_, timecode)| *timecode == [8, 0, 0, 0]);
    let Some(last) = last else {
        return vec![Timing::Off(format!("no last frame of A: {frames:?}"))];
    };
    let mut a: Vec<u8> = frames[..=last]
        .iter()
        .map(|(_, timecode)| timecode[0])
        .collect();
    a.dedup();
    if a != [0, 1, 2, 3, 4, 5, 6, 7, 8] {
        return vec![Timing::Off(format!("not all of A: {a:?}"))];
    }
    if let Some(unseen) = overslept(&mut show, Duration::from_millis(1)) {
        return vec![unseen];
    }
    let switch = frames[last].0 + Duration::from_secs_f64(1.0 / 30.0);
    if let Some(unseen) = near_a_buffer_end(&starts, buffer, switch) {
        return vec![unseen];
    }
    if frames.get(last + 1).is_none_or(|frame| frame.1 != [0; 4]) {
        return vec![Timing::Off(format!(
            "no switch from A's last frame: {frames:?}"
        ))];
    }
    let apart = frames[last + 1]
        .0
        .duration_since(frames[last].0)
        .as_secs_f64()
        * 1e3;
    if (apart - 1e3 / 30.0).abs() > 2.0 {
        return vec![Timing::Off(format!(
            "{apart:.3} ms from A's last frame to B's first"
        ))];
    }
    vec![Timing::Held]
}

#[test]
fn two_switches_rendered_before_the_first_is_heard_keep_the_rest_of_a() {
    // B is shorter than the 340 ms rendered ahead: C is fed before A's cue at 0.25 s is heard.
    timed(|| {
        let mut show = Show::on(on_big_buffers(BUFFER, 8_192).0, &[0], vec![], false);
        show.engine.set_osc_events("a", vec![cue(0.25, 0, 1)]);
        show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
        show.engine.set_osc_events("c", vec![cue(0.0, 0, 3)]);
        show.seq += 1;
        show.engine
            .load(show.seq, Some(track("a", "short.wav", 0.3)));
        show.engine
            .set_next(Some(track("b", "tenth.wav", 0.1)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        show.play();
        show.wait(|state| state.track_id.as_deref() == Some("b"));
        let fed = next_after(&show, "c", "short.wav", 0.3);
        rest_of_a_before(&mut show, fed, 0.05, &[1, 2, 3])
    });
}

#[test]
fn three_switches_rendered_before_the_first_is_heard_keep_the_rest_of_a() {
    // Small buffers rendered far ahead: B and C end before A's cue at 0.28 s is heard, and D is
    // fed by then.
    timed(|| {
        let mut show = Show::on(on_big_buffers(2_048, 16_384).0, &[0], vec![], false);
        show.engine.set_osc_events("a", vec![cue(0.28, 0, 1)]);
        show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
        show.engine.set_osc_events("c", vec![cue(0.0, 0, 3)]);
        show.engine.set_osc_events("d", vec![cue(0.0, 0, 4)]);
        show.seq += 1;
        show.engine
            .load(show.seq, Some(track("a", "short.wav", 0.3)));
        show.engine
            .set_next(Some(track("b", "tenth.wav", 0.1)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        show.play();
        show.wait(|state| state.track_id.as_deref() == Some("b"));
        if next_after(&show, "c", "tenth.wav", 0.1).is_none() {
            return set_too_late(&mut show, "C was set after B's end was rendered");
        }
        let fed = next_after(&show, "d", "short.wav", 0.3);
        rest_of_a_before(&mut show, fed, 0.02, &[1, 2, 3, 4])
    });
}

/// Sets the next track and waits for the switch to it to be followed, if the render that ends
/// the track before took it: when it was followed.
fn next_after(show: &Show, id: &str, file: &str, seconds: f64) -> Option<Instant> {
    show.engine
        .set_next(Some(track(id, file, seconds)), EndAction::PlayNext);
    show.reached(Duration::from_secs(1), |state| {
        state.track_id.as_deref() == Some(id)
    })
    .then(Instant::now)
}

/// By the machine if it held the threads back: the render that ends the track before is some
/// 50 ms off, and three threads wake one after the other to set the next.
fn set_too_late(show: &mut Show, why: &str) -> Vec<Timing> {
    let stalled = overslept(show, Duration::from_millis(15));
    vec![stalled.unwrap_or_else(|| Timing::Unseen(why.to_string()))]
}

/// `marks` sent, the last track fed `before` s before A's end, when B's first cue goes out: so
/// before A's last cue is heard.
fn rest_of_a_before(
    show: &mut Show,
    fed: Option<Instant>,
    before: f64,
    marks: &[u8],
) -> Vec<Timing> {
    let Some(fed) = fed else {
        return set_too_late(show, "set after the end before it was rendered");
    };
    let until = Instant::now() + Duration::from_secs(2);
    while show.marks().len() < marks.len() && Instant::now() < until {
        sleep(Duration::from_millis(1));
    }
    // By then a mark too many would show.
    sleep(Duration::from_millis(300));
    if let Some(unseen) = overslept(show, STALL) {
        return vec![unseen];
    }
    let sent = show.marks();
    if sent.contains(&2) && fed + Duration::from_secs_f64(before) > show.when(2).at {
        return vec![Timing::Unseen(format!(
            "fed {:?} before B",
            show.when(2).at - fed
        ))];
    }
    if sent != marks {
        return vec![Timing::Off(format!("sent {sent:?}"))];
    }
    vec![Timing::Held]
}

/// B shorter than what is left of the buffer it starts in stops inside that buffer: no frame of
/// it goes out past its end (#68).
#[test]
fn artnet_sends_nothing_past_a_next_track_that_ends_inside_its_buffer() {
    timed(|| {
        // A ends 416 samples into its third buffer, and B 50 ms later, 112 ms before the next.
        let (engine, starts) = on_big_buffers(BUFFER, BUFFER as u64);
        let mut show = Show::on(engine, &[0], vec![], false);
        let frames: Frames = Arc::default();
        show.engine.set_artnet_with(
            ArtnetConfig {
                enabled: true,
                interface: None,
                target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
                offset_frames: 0,
            },
            Box::new(ArtnetRecorder(frames.clone())),
        );
        show.seq += 1;
        show.engine.load(show.seq, Some(track("a", "a.wav", 0.35)));
        show.engine
            .set_next(Some(track("b", "b.wav", 0.05)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        show.play();
        show.wait(|state| {
            state.track_id.as_deref() == Some("b") && state.status == Status::Stopped
        });
        // Past the end of the buffer B ends in.
        sleep(Duration::from_millis(500));
        // A's last frame is due 16.7 ms before the switch.
        if let Some(unseen) = overslept(&mut show, Duration::from_millis(15)) {
            return vec![unseen];
        }
        let frames = frames.lock().unwrap().clone();
        let last = frames
            .iter()
            .position(|(_, timecode)| *timecode == [10, 0, 0, 0]);
        let Some(last) = last else {
            return vec![Timing::Off(format!("no last frame of A: {frames:?}"))];
        };
        // A's last frame is half one: 0.35 s.
        let end = frames[last].0 + Duration::from_secs_f64(0.5 / 30.0 + 0.05);
        let starts = starts.lock().unwrap().clone();
        let after = starts.iter().find(|start| **start > end);
        if after.is_none_or(|after| after.duration_since(end) < Duration::from_millis(70)) {
            return vec![Timing::Unseen(
                "B did not end well inside a buffer".to_string(),
            )];
        }
        // B is frames 0 and 1.
        let past: Vec<[u8; 4]> = frames[last + 1..]
            .iter()
            .map(|(_, timecode)| *timecode)
            .filter(|timecode| *timecode > [1, 0, 0, 0] && timecode[1..] == [0, 0, 0])
            .collect();
        if !past.is_empty() {
            return vec![Timing::Off(format!("sent past B's end: {past:?}"))];
        }
        // Not by sending nothing after A.
        if !frames[last + 1..]
            .iter()
            .any(|(_, timecode)| *timecode == [0; 4])
        {
            return vec![Timing::Off(format!("no frame of B: {frames:?}"))];
        }
        vec![Timing::Held]
    });
}

fn next_track_from_its_first_sample(show: &mut Show) -> Vec<Timing> {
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
    // Mark 3 is due at 0.2 s of B. Waited for longer, the probe would see some stall anyway.
    show.wait(|state| state.track_id.as_deref() == Some("b") && state.position_samples > at(0.25));
    // A sender that did not run until past a cue rightly drops it.
    if let Some(unseen) = overslept(show, STALL) {
        return vec![unseen];
    }
    let marks = show.marks();
    if marks != [1, 2, 3] {
        return vec![Timing::Off(format!("sent {marks:?}"))];
    }
    // A ends at 0.3 s and B starts there.
    vec![show.apart(2, 1, 200.0), show.apart(3, 2, 200.0)]
}

/// A with its cue, then B, on a device that renders the switch to B some 340 ms before it is
/// heard: before A's cue at 0.1 s.
fn far_ahead_into_b(sending: impl FnOnce(&Engine)) -> Show {
    let mut show = Show::on(on_big_buffers(BUFFER, 8_192).0, &[0], vec![], false);
    sending(&show.engine);
    show.engine.set_osc_events("a", vec![cue(0.1, 0, 1)]);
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

/// A stall under `STALL` drops no cue far from a switch, but may drop one near it, such as C's
/// cue at 0.0. Timing checks need the 1 ms.
const STALL: Duration = Duration::from_millis(50);

fn overslept(show: &mut Show, most: Duration) -> Option<Timing> {
    let worst = show.probe.worst();
    (worst > most).then(|| Timing::Stalled(format!("this machine overslept 1 ms by {worst:?}")))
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
    timed(|| {
        let stamps: Stamps = Arc::default();
        let sink = Box::new(MtcRecorder(stamps.clone()));
        let mut show = far_ahead_into_b(|engine| {
            engine.set_mtc_with(
                MtcConfig {
                    enabled: true,
                    port: None,
                    offset_frames: 0,
                },
                sink,
            )
        });
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        // The first is A's full frame, sent while it stands. Quarter frames go out every 8 ms.
        let stamps = stamps.lock().unwrap()[1..].to_vec();
        let until = stamps[0] + Duration::from_millis(400);
        if stamps.last().is_none_or(|last| *last < until) {
            return vec![Timing::Off("nothing sent into B".to_string())];
        }
        let gap = stamps
            .windows(2)
            .filter(|pair| pair[0] < until)
            .map(|pair| pair[1] - pair[0])
            .max()
            .unwrap_or_default();
        if gap >= Duration::from_millis(100) {
            return vec![Timing::Off(format!("nothing sent for {gap:?}"))];
        }
        vec![Timing::Held]
    });
}

/// `what` came `late` for what it checks: by the machine if without the time it `held` this
/// thread and the device's it would have come within `most`.
fn too_late(what: &str, late: Duration, held: Duration, most: Duration) -> Timing {
    let why = format!("{what} {late:?} after A's cue, held back {held:?}");
    if late.saturating_sub(held) <= most {
        Timing::Stalled(why)
    } else {
        Timing::Unseen(why)
    }
}

/// How late the first buffer after `asked` was rendered, on a device that renders `ahead` samples
/// before it is heard.
fn next_render_late(asked: Instant, ahead: u64, starts: &Starts, rendered: &Starts) -> Duration {
    let ahead = Duration::from_nanos(ahead * 1_000_000_000 / u64::from(SR));
    let (starts, rendered) = (starts.lock().unwrap(), rendered.lock().unwrap());
    let next = starts
        .iter()
        .zip(rendered.iter())
        .find(|(_, at)| **at > asked);
    next.map_or(Duration::ZERO, |(start, at)| {
        at.saturating_duration_since(*start - ahead)
    })
}

/// Loaded by the app before the switch into it is rendered, B is a new load, not that switch.
#[test]
fn loading_the_next_track_itself_drops_the_rest_of_a() {
    timed(|| {
        let (engine, starts, rendered, _) = on_big_buffers_with(BUFFER, 8_192, |_| {});
        let mut show = Show::on(engine, &[0], vec![], false);
        show.engine
            .set_osc_events("a", vec![cue(0.2, 0, 5), cue(0.4, 0, 1)]);
        show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
        show.seq += 1;
        show.engine.load(show.seq, Some(track("a", "one.wav", 1.0)));
        show.engine
            .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        show.play();
        show.wait_sent(1);
        show.seq += 1;
        let seq = show.seq;
        let asked = Instant::now();
        show.engine.load(seq, Some(track("b", "b.wav", 30.0)));
        show.wait(|state| state.seq >= seq);
        let loaded = Instant::now();
        show.play();
        show.wait(|state| state.status == Status::Playing && state.position_samples > at(0.1));
        sleep(Duration::from_millis(300));
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        // Fed to the sender by then, the load comes before A's cue at 0.4 s is due, 200 ms later.
        let late = loaded.duration_since(show.when(5).at);
        let most = Duration::from_millis(190);
        if late > most {
            // The load is taken by the next buffer, and told by the control thread.
            let held = asked.duration_since(show.when(5).at)
                + next_render_late(asked, 8_192, &starts, &rendered)
                + show.held();
            return vec![too_late("B loaded", late, held, most)];
        }
        let marks = show.marks();
        if marks != [5, 2] {
            return vec![Timing::Off(format!("sent {marks:?}"))];
        }
        vec![Timing::Held]
    });
}

#[test]
fn a_new_load_before_the_switch_is_heard_drops_the_rest_of_a() {
    timed(|| {
        let mut show = Show::on(on_big_buffers(BUFFER, 8_192).0, &[0], vec![], false);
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
        let asked = Instant::now();
        show.seq += 1;
        show.engine.load(show.seq, Some(track("c", "b.wav", 30.0)));
        show.wait(|state| state.track_id.as_deref() == Some("c"));
        let loaded = Instant::now();
        show.play();
        // C's first cue is heard only after two big buffers, some 340 ms after the load.
        let until = Instant::now() + Duration::from_secs(2);
        while show.marks().len() < 2 && Instant::now() < until {
            sleep(Duration::from_millis(1));
        }
        // By then a mark too many would show.
        sleep(Duration::from_millis(300));
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        let marks = show.marks();
        // Loaded this long after 0.15 s of A, A's cue at 0.27 s is rightly heard.
        let late = marks
            .contains(&5)
            .then(|| loaded.duration_since(show.when(5).at));
        // A's cue at 0.27 s is heard 120 ms after the one at 0.15 s.
        let most = Duration::from_millis(110);
        if let Some(late) = late.filter(|late| *late > most) {
            let held = asked.duration_since(show.when(5).at) + show.held();
            return vec![too_late("C loaded", late, held, most)];
        }
        if marks != [5, 4] {
            return vec![Timing::Off(format!("sent {marks:?}"))];
        }
        vec![Timing::Held]
    });
}

/// Holds the engine's control thread at its first report playing past 0.5 s, or on B, as a
/// loaded machine can, until let go.
#[derive(Default)]
struct Gate {
    held: Mutex<Held>,
    turned: Condvar,
}

#[derive(Default)]
struct Held {
    armed: bool,
    at: Option<TransportState>,
    released: bool,
}

impl Gate {
    fn hold(&self, event: EngineEvent) {
        let EngineEvent::Transport(state) = event else {
            return;
        };
        let mut held = self.held.lock().unwrap();
        let on_a = state.track_id.as_deref() == Some("a");
        if !held.armed || held.at.is_some() || (on_a && state.position_samples < at(0.5)) {
            return;
        }
        held.at = Some(state);
        self.turned.notify_all();
        while !held.released {
            held = self.turned.wait(held).unwrap();
        }
    }

    fn arm(&self) {
        self.held.lock().unwrap().armed = true;
    }

    fn held(&self) -> TransportState {
        let held = self.held.lock().unwrap();
        let (held, _) = self
            .turned
            .wait_timeout_while(held, WAIT, |held| held.at.is_none())
            .unwrap();
        held.at.clone().expect("the control thread never held")
    }

    fn release(&self) {
        self.held.lock().unwrap().released = true;
        self.turned.notify_all();
    }
}

#[test]
fn clearing_the_next_track_as_the_switch_is_rendered_keeps_the_rest_of_a() {
    rest_of_a_as_the_switch_is_rendered(false, |engine, _, _| {
        engine.set_next(None, EndAction::Stop)
    });
}

#[test]
fn replacing_the_next_track_as_the_switch_is_rendered_keeps_the_rest_of_a() {
    rest_of_a_as_the_switch_is_rendered(false, |engine, _, _| {
        engine.set_next(Some(track("c", "c.wav", 30.0)), EndAction::PlayNext)
    });
}

/// Sent before its music was decoded, B is loaded with it by the control thread as it follows the
/// switch: a load of its own, not the app's, so the rest of A still goes out (#69).
#[test]
fn music_of_b_decoded_as_the_switch_is_rendered_keeps_the_rest_of_a() {
    timed(|| {
        let decoded = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(Gate::default());
        let events = gate.clone();
        let loader = holding("b.wav", decoded.clone());
        let (engine, ..) =
            on_big_buffers_loading(loader, BUFFER, 8_192, move |event| events.hold(event));
        let mut show = Show::on(engine, &[0], vec![], false);
        show.engine
            .set_osc_events("a", vec![cue(0.4, 0, 9), cue(0.95, 0, 1)]);
        show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
        show.seq += 1;
        show.engine.load(show.seq, Some(track("a", "one.wav", 1.0)));
        show.engine
            .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        gate.arm();
        show.play();
        if gate.held().track_id.as_deref() != Some("a") {
            gate.release();
            return vec![Timing::Unseen("B was followed before the hold".to_string())];
        }
        // Sent as heard, the cue at 0.4 s tells when A ends.
        let switch = show.when(9).at + Duration::from_millis(600);
        // Rendered at least 170 ms before it is heard, the switch is on the audio side by now.
        sleep(
            switch
                .saturating_duration_since(Instant::now())
                .saturating_sub(Duration::from_millis(140)),
        );
        decoded.store(true, Ordering::SeqCst);
        // Decoded while the control thread is held: it hears of it before it follows the switch.
        sleep(Duration::from_millis(30));
        gate.release();
        show.wait(|state| {
            state.track_id.as_deref() == Some("b") && state.position_samples > at(0.1)
        });
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        let marks = show.marks();
        if marks != [9, 1, 2] {
            return vec![Timing::Off(format!("sent {marks:?}"))];
        }
        vec![Timing::Held]
    });
}

#[test]
fn replacing_the_next_track_twice_as_the_switch_is_rendered_keeps_the_rest_of_a() {
    rest_of_a_as_the_switch_is_rendered(false, |engine, _, _| {
        // C reads B's file, so it is sent at once; D replaces it before the audio side takes C.
        engine.set_next(Some(track("c", "b.wav", 30.0)), EndAction::PlayNext);
        engine.set_next(Some(track("d", "d.wav", 30.0)), EndAction::PlayNext);
    });
}

#[test]
fn replacing_a_next_track_the_switch_was_rendered_to_sends_the_rest_of_a_and_it() {
    rest_of_a_and_c_once_the_switch_to_c_is_rendered(|engine| {
        engine.set_next(Some(track("d", "d.wav", 30.0)), EndAction::PlayNext)
    });
}

#[test]
fn clearing_a_next_track_the_switch_was_rendered_to_sends_the_rest_of_a_and_it() {
    rest_of_a_and_c_once_the_switch_to_c_is_rendered(|engine| {
        engine.set_next(None, EndAction::PlayNext)
    });
}

/// Armed later than this after the render before the switch's, the hold may come after the
/// switch is followed: that is rendered 170 ms later, and the position is told every 50 ms.
const ARMED_BY: Duration = Duration::from_millis(100);

/// Next C is sent after the render before the switch's, which takes it and the switch to C while
/// the control thread is held; `change` comes before the switch is followed (#83).
fn rest_of_a_and_c_once_the_switch_to_c_is_rendered(change: impl Fn(&Engine)) {
    timed(|| {
        let gate = Arc::new(Gate::default());
        let events = gate.clone();
        let (engine, starts, rendered, _) =
            on_big_buffers_with(BUFFER, 8_192, move |event| events.hold(event));
        let mut show = Show::on(engine, &[0], vec![], false);
        show.engine
            .set_osc_events("a", vec![cue(0.4, 0, 9), cue(0.95, 0, 1)]);
        for (id, mark) in [("b", 2), ("c", 3), ("d", 4)] {
            show.engine.set_osc_events(id, vec![cue(0.0, 0, mark)]);
        }
        show.seq += 1;
        show.engine.load(show.seq, Some(track("a", "one.wav", 1.0)));
        show.engine
            .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        show.play();
        show.wait_sent(1);
        let switch = show.when(9).at + Duration::from_millis(600);
        let buffer = Duration::from_nanos(BUFFER as u64 * 1_000_000_000 / u64::from(SR));
        let rendered_past = |at: Instant| {
            let until = Instant::now() + WAIT;
            loop {
                let last = starts.lock().unwrap().last().copied();
                if let Some(last) = last.filter(|last| *last + buffer > at) {
                    return last;
                }
                assert!(Instant::now() < until, "nothing rendered past {at:?}");
                sleep(Duration::from_millis(1));
            }
        };
        let before = rendered_past(switch - buffer);
        if before > switch - buffer {
            return vec![Timing::Unseen(
                "the buffer before the switch's was rendered too soon".to_string(),
            )];
        }
        let index = starts
            .lock()
            .unwrap()
            .iter()
            .rposition(|start| *start == before);
        // Not pushed yet, it was rendered just now.
        let before_rendered = index
            .and_then(|index| rendered.lock().unwrap().get(index).copied())
            .unwrap_or_else(Instant::now);
        // Some 110 ms before the switch's buffer is rendered: C is sent and the hold comes first.
        // A thread sleep ran over by 65 ms on macOS CI, enough to miss the hold.
        spin_sleep::sleep(Duration::from_millis(60));
        show.engine
            .set_next(Some(track("c", "b.wav", 30.0)), EndAction::PlayNext);
        let c_sent = Instant::now();
        spin_sleep::sleep(Duration::from_millis(5));
        let late = before_rendered.elapsed();
        if late > ARMED_BY {
            let over = late.saturating_sub(Duration::from_millis(65));
            return vec![Timing::Stalled(format!(
                "this machine overslept the 60 ms before C by {over:?}"
            ))];
        }
        gate.arm();
        let state = gate.held();
        let held = Instant::now();
        if state.track_id.as_deref() != Some("a") {
            gate.release();
            // Held a buffer after the render before the switch's, the switch was rendered first.
            let hold_late = held.duration_since(before_rendered);
            if hold_late > buffer {
                return vec![Timing::Stalled(format!(
                    "this machine held the control thread {hold_late:?} after the render before the switch's"
                ))];
            }
            return vec![Timing::Unseen("A was left before the hold".to_string())];
        }
        rendered_past(switch);
        change(&show.engine);
        gate.release();
        show.wait(|state| {
            state.track_id.as_deref() != Some("a") && state.position_samples > at(0.1)
        });
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        if let Some(unseen) = near_a_buffer_end(&starts, BUFFER, switch) {
            return vec![unseen];
        }
        let index = starts
            .lock()
            .unwrap()
            .iter()
            .rposition(|start| *start <= switch);
        let rendered_at = index.and_then(|index| rendered.lock().unwrap().get(index).copied());
        if rendered_at.is_none_or(|at| at <= held) {
            return vec![Timing::Unseen(
                "the switch was rendered before the hold".to_string(),
            )];
        }
        let after = show.engine.state().track_id;
        if after.as_deref() != Some("c") {
            let why = format!("{after:?} played after A, not C");
            // Rendered this long after C was sent, the switch's buffer had C on the audio side.
            let taken = rendered_at.is_some_and(|at| at > c_sent + Duration::from_millis(20));
            if after.as_deref() == Some("b") && taken {
                return vec![Timing::Off(why)];
            }
            return vec![Timing::Unseen(why)];
        }
        let marks = show.marks();
        if marks != [9, 1, 3] {
            return vec![Timing::Off(format!("sent {marks:?}"))];
        }
        vec![Timing::Held]
    });
}

/// B runs on in silence from its first sample, a control tick or more late (#76).
#[test]
fn losing_the_device_as_the_switch_is_rendered_sends_the_rest_of_a_and_b() {
    rest_of_a_as_the_switch_is_rendered(false, lose_as_the_switch_is_rendered);
}

#[test]
fn artnet_goes_on_into_b_when_the_device_is_lost_as_the_switch_is_rendered() {
    rest_of_a_as_the_switch_is_rendered(true, lose_as_the_switch_is_rendered);
}

fn lose_as_the_switch_is_rendered(_: &Engine, plug: &Plug, switch: Instant) {
    // Until 15 ms past the run on's due, while B is not heard yet.
    plug.pull(switch - Duration::from_millis(40))
}

/// `change` to the next track B (#70), or to the clock (#76), is taken before the switch to B is
/// followed, in the same tick of the control thread. `artnet`: B's first frame is checked too.
fn rest_of_a_as_the_switch_is_rendered(artnet: bool, change: impl Fn(&Engine, &Plug, Instant)) {
    timed(|| {
        let gate = Arc::new(Gate::default());
        let events = gate.clone();
        let (engine, starts, rendered, plug) =
            on_big_buffers_with(BUFFER, 8_192, move |event| events.hold(event));
        let mut show = Show::on(engine, &[0], vec![], false);
        let frames: Frames = Arc::default();
        if artnet {
            show.engine.set_artnet_with(
                ArtnetConfig {
                    enabled: true,
                    interface: None,
                    target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
                    offset_frames: 0,
                },
                Box::new(ArtnetRecorder(frames.clone())),
            );
        }
        show.engine
            .set_osc_events("a", vec![cue(0.4, 0, 9), cue(0.95, 0, 1)]);
        show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
        show.seq += 1;
        show.engine.load(show.seq, Some(track("a", "one.wav", 1.0)));
        show.engine
            .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        gate.arm();
        show.play();
        let state = gate.held();
        if state.track_id.as_deref() != Some("a") {
            gate.release();
            return vec![Timing::Unseen("B was followed before the hold".to_string())];
        }
        // Sent within a ms of when it is heard, unlike the position told.
        show.wait_sent(1);
        let switch = show.when(9).at + Duration::from_millis(600);
        // Rendered at least 170 ms before it is heard, the switch is on the audio side by now.
        sleep(
            switch
                .saturating_duration_since(Instant::now())
                .saturating_sub(Duration::from_millis(140)),
        );
        change(&show.engine, &plug, switch);
        let released = Instant::now();
        gate.release();
        show.wait(|state| {
            state.track_id.as_deref() == Some("b") && state.position_samples > at(0.1)
        });
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        let starts = starts.lock().unwrap();
        let index = starts.iter().rposition(|start| *start <= switch);
        let rendered_at = index.and_then(|index| rendered.lock().unwrap().get(index).copied());
        if rendered_at.is_none_or(|at| at >= released) {
            return vec![Timing::Unseen(
                "the switch was rendered after the hold".to_string(),
            )];
        }
        if artnet {
            return vec![a_frame_after_the_last_of_a(&mut show, &frames)];
        }
        let marks = show.marks();
        if marks != [9, 1, 2] {
            return vec![Timing::Off(format!("sent {marks:?}"))];
        }
        vec![Timing::Held]
    });
}

/// A is one second at 30 fps: B's 00:00:00:00 goes out a frame after A's last 00:00:00:29.
fn a_frame_after_the_last_of_a(show: &mut Show, frames: &Frames) -> Timing {
    if let Some(unseen) = overslept(show, Duration::from_millis(1)) {
        return unseen;
    }
    let frames = frames.lock().unwrap().clone();
    let last = frames
        .iter()
        .rposition(|(_, timecode)| *timecode == [29, 0, 0, 0]);
    let Some((last, first)) = last.and_then(|last| Some((frames[last], *frames.get(last + 1)?)))
    else {
        return Timing::Off(format!("no frame after A's last: {frames:?}"));
    };
    let apart = first.0.duration_since(last.0).as_secs_f64() * 1e3;
    // Off by 13 ms or more unfixed: 5 ms is room for a busy CI machine.
    if first.1 != [0; 4] || (apart - 1e3 / 30.0).abs() > 5.0 {
        return Timing::Off(format!("{:?} {apart:.3} ms after A's last frame", first.1));
    }
    Timing::Held
}

#[test]
fn a_load_of_the_next_track_just_cleared_drops_the_rest_of_a() {
    timed(|| {
        let gate = Arc::new(Gate::default());
        let events = gate.clone();
        let (engine, ..) = on_big_buffers_with(BUFFER, 8_192, move |event| events.hold(event));
        let mut show = Show::on(engine, &[0], vec![], false);
        show.engine
            .set_osc_events("a", vec![cue(0.3, 0, 5), cue(0.4, 0, 1)]);
        show.seq += 1;
        show.engine.load(show.seq, Some(track("a", "one.wav", 1.0)));
        show.engine
            .set_next(Some(track("b", "b.wav", 30.0)), EndAction::PlayNext);
        show.wait(|state| state.track_id.as_deref() == Some("a"));
        show.play();
        show.wait_sent(1);
        // Loaded before the audio side takes the clearing, which it renders a buffer ahead; held,
        // the control thread is told it was taken only once A's cue at 0.4 s is due.
        gate.arm();
        show.engine.set_next(None, EndAction::Stop);
        show.seq += 1;
        let seq = show.seq;
        show.engine.load(seq, Some(track("b", "b.wav", 30.0)));
        let loaded = Instant::now();
        gate.held();
        sleep(Duration::from_millis(150));
        gate.release();
        show.wait(|state| state.seq >= seq);
        sleep(Duration::from_millis(300));
        if let Some(unseen) = overslept(&mut show, STALL) {
            return vec![unseen];
        }
        // Heard at least 170 ms after it is loaded, the load would leave A's cue at 0.4 s due.
        let late = loaded.duration_since(show.when(5).at);
        if late > Duration::from_millis(80) {
            // Nothing but this thread's own sleeps comes between.
            return vec![Timing::Stalled(format!(
                "B loaded {late:?} after A's 0.3 s"
            ))];
        }
        let marks = show.marks();
        if marks != [5] {
            return vec![Timing::Off(format!("sent {marks:?}"))];
        }
        vec![Timing::Held]
    });
}

#[test]
fn a_track_loaded_while_playing_and_played_150_ms_later_sends_its_first_cue() {
    timed(|| load_while_playing_then_play(Duration::from_millis(150)));
}

/// A plays past its cue, B is loaded over it and played `after` later.
fn load_while_playing_then_play(after: Duration) -> Vec<Timing> {
    let mut show = Show::on(on_big_buffers(BUFFER, 8_192).0, &[0], vec![], false);
    show.engine.set_osc_events("a", vec![cue(0.3, 0, 1)]);
    show.engine.set_osc_events("b", vec![cue(0.0, 0, 2)]);
    show.seq += 1;
    show.engine.load(show.seq, Some(track("a", "a.wav", 1.0)));
    show.wait(|state| state.track_id.as_deref() == Some("a"));
    show.play();
    show.wait_sent(1);
    show.seq += 1;
    show.engine.load(show.seq, Some(track("b", "b.wav", 30.0)));
    show.wait(|state| state.track_id.as_deref() == Some("b"));
    sleep(after);
    show.play();
    // B's cue is heard some two big buffers after the play.
    let until = Instant::now() + Duration::from_secs(2);
    while show.marks().len() < 2 && Instant::now() < until {
        sleep(Duration::from_millis(1));
    }
    if let Some(unseen) = overslept(&mut show, STALL) {
        return vec![unseen];
    }
    let (marks, state) = (show.marks(), show.engine.state());
    if marks != [1, 2] {
        return vec![Timing::Off(format!(
            "sent {marks:?}, B at {:.3} s, {:?}",
            state.position_samples as f64 / f64::from(SR),
            state.status
        ))];
    }
    vec![Timing::Held]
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
    show.wait(|_| show.marks().contains(&6));
    show.played_past(1.3);
    // 1.0 s may or may not have been heard yet when it turned on.
    let marks = show.marks();
    assert!(marks == [5, 6] || marks == [6], "{marks:?}");
}

#[test]
fn a_cue_waiting_for_its_offset_goes_out_when_the_offset_is_lowered() {
    for lowered in [100, 0, -100] {
        let mut show = Show::new(&[250], vec![], false);
        show.load(vec![cue(0.3, 0, 1), cue(1.0, 0, 2)]);
        show.play();
        show.played_past(0.35);
        show.engine.set_osc(true, false, vec![destination(lowered)]);
        show.played_past(1.4);
        assert_eq!(show.marks(), [1, 2], "{lowered}");
    }
}

#[test]
fn new_offsets_while_playing_send_each_cue_once() {
    let mut show = Show::new(&[200], vec![], false);
    let cues: Vec<_> = (1..=30)
        .map(|k| cue(0.05 * f64::from(k), 0, k as u8))
        .collect();
    show.load(cues);
    show.play();
    for (k, offset_ms) in [0, 200, -100, 50, -200, 250, 0].into_iter().enumerate() {
        show.played_past(0.3 + 0.15 * k as f64);
        show.engine
            .set_osc(true, false, vec![destination(offset_ms)]);
    }
    show.played_past(1.8);
    assert_eq!(show.marks(), (1..=30).collect::<Vec<u8>>());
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

#[test]
fn a_cue_waiting_for_its_offset_goes_out_when_the_address_changes() {
    let mut show = Show::new(&[250], vec![], false);
    show.load(vec![cue(0.3, 0, 1), cue(1.0, 0, 2)]);
    show.play();
    show.played_past(0.35);
    let before = show.sent.clone();
    let after = show.send_to(true);
    show.played_past(1.1);
    let mut all = before.lock().unwrap().clone();
    all.extend(after.lock().unwrap().iter().cloned());
    let marks: Vec<u8> = all.iter().map(|(_, _, bytes)| bytes[0]).collect();
    assert_eq!(marks, [1, 2]);
}

/// The second of two gets another address: each cue goes out once, to its own destination, and
/// only what the new sink sends is counted.
#[test]
fn a_new_address_leaves_the_other_destination_as_it_was() {
    let mut show = Show::new(&[200, 250], vec![], false);
    let cues = (1..=15)
        .flat_map(|k| [0, 1].map(|dest| cue(0.05 * f64::from(k), dest, k as u8 + 100 * dest)))
        .collect();
    show.load(cues);
    show.play();
    show.played_past(0.5);
    let before = show.sent.clone();
    let after: Sent = Arc::default();
    let moved = OscDestination {
        target: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 53_001),
        ..destination(250)
    };
    let recorder = Recorder {
        sent: after.clone(),
        broken: vec![],
    };
    let destinations = vec![destination(200), moved];
    show.engine
        .set_osc_with(true, false, destinations, Box::new(recorder));
    show.played_past(1.1);
    let mut all = before.lock().unwrap().clone();
    all.extend(after.lock().unwrap().iter().cloned());
    for dest in [0, 1] {
        let marks: Vec<u8> = (all.iter().filter(|(_, to, _)| *to == dest))
            .map(|(_, _, bytes)| bytes[0] - 100 * dest)
            .collect();
        assert_eq!(marks, (1..=15).collect::<Vec<u8>>(), "{dest}");
        let sent = after.lock().unwrap();
        let sent = sent.iter().filter(|(_, to, _)| *to == dest).count();
        assert_eq!(
            status_sent(&show.engine)[usize::from(dest)],
            (sent as u64, 0)
        );
    }
}

#[test]
fn off_drops_a_cue_waiting_for_its_offset() {
    let mut show = Show::new(&[250], vec![], false);
    show.load(vec![cue(0.3, 0, 1)]);
    show.play();
    show.played_past(0.35);
    let before = show.sent.clone();
    let after = show.send_to(false);
    show.played_past(0.8);
    assert!(before.lock().unwrap().is_empty() && after.lock().unwrap().is_empty());
}

#[test]
fn a_cue_waiting_for_its_offset_goes_out_when_another_device_is_chosen() {
    let (engine, _) = on_big_buffers(512, 512);
    let mut show = Show::on(engine, &[250], vec![], false);
    show.load(vec![cue(0.3, 0, 1), cue(1.0, 0, 2)]);
    show.play();
    show.played_past(0.35);
    show.engine.set_device(None);
    sleep(Duration::from_millis(400));
    assert_ne!(show.engine.state().status, Status::Playing);
    assert_eq!(show.marks(), [1]);
}

const BUFFER: usize = 8_192;

/// Renders buffers of `frames` once their first sample is due less `ahead` frames, so with no
/// lead the anchor heard is up to a buffer behind the playhead.
struct BigBuffers {
    frames: usize,
    ahead: u64,
    starts: Starts,
    rendered: Starts,
    plug: Arc<Plug>,
}

/// The device open on `BigBuffers`, to unplug.
#[derive(Default)]
struct Plug {
    pulled: AtomicBool,
    health: Mutex<Option<Arc<Health>>>,
    held_until: Mutex<Option<Instant>>,
}

impl Plug {
    /// The control thread, once it has told the device lost, is held until `until`.
    fn pull(&self, until: Instant) {
        *self.held_until.lock().unwrap() = Some(until);
        self.pulled.store(true, Ordering::SeqCst);
        if let Some(health) = self.health.lock().unwrap().as_ref() {
            health.lose("unplugged".into());
        }
    }

    fn hold(&self, event: &EngineEvent) {
        let EngineEvent::Status(status) = event else {
            return;
        };
        if status.device.is_some() {
            return;
        }
        let until = self.held_until.lock().unwrap().take();
        if let Some(until) = until {
            sleep(until.saturating_duration_since(Instant::now()));
        }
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

impl Devices for BigBuffers {
    fn list(&self) -> Vec<DeviceInfo> {
        if self.plug.pulled.load(Ordering::SeqCst) {
            return vec![];
        }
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
        if self.plug.pulled.load(Ordering::SeqCst) {
            return Err(Problem::DeviceOpen("unplugged".into()));
        }
        let mut renderer = make(SR, 2);
        let (buffer, ahead) = (self.frames, self.ahead);
        let (starts, rendered) = (self.starts.clone(), self.rendered.clone());
        let health = Arc::new(Health::default());
        // As a real device reports it: without one, 170 ms between callbacks looks like a stall.
        health.note_latency(buffer as u64 * 1_000_000_000 / u64::from(SR), buffer);
        *self.plug.health.lock().unwrap() = Some(health.clone());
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
                    starts
                        .lock()
                        .unwrap()
                        .push(epoch + Duration::from_nanos(at));
                    rendered.lock().unwrap().push(Instant::now());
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
    let (engine, _) = on_big_buffers(BUFFER, 0);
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
