//! OSC of the cues on the silent clock: each cue once, when it is heard.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cuebo_engine::{
    EndAction, Engine, Loader, Media, MediaError, MediaInfo, OscDestination, OscEvent, OscOutState,
    OscSink, Status, TrackSpec,
};
use timecode::FrameRate;

const SR: u32 = 48_000;
const WAIT: Duration = Duration::from_secs(5);

type Sent = Arc<Mutex<Vec<(Instant, u8, Vec<u8>)>>>;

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
            .push((Instant::now(), dest, packet.to_vec()));
        Ok(())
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
}

impl Show {
    fn new(offsets: &[i32], broken: Vec<u8>, muted: bool) -> Show {
        let engine = Engine::start_with(silence(), |_| {});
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
        }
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

    fn when(&self, mark: u8) -> Instant {
        let sent = self.sent.lock().unwrap();
        sent.iter()
            .find(|(_, _, bytes)| bytes[0] == mark)
            .map(|(at, _, _)| *at)
            .unwrap()
    }
}

fn assert_apart(later: Instant, earlier: Instant, ms: f64) {
    let apart = later.duration_since(earlier).as_secs_f64() * 1e3;
    assert!((apart - ms).abs() <= 2.0, "{apart:.3} ms apart, not {ms}");
}

#[test]
fn each_cue_goes_out_once_when_it_is_heard() {
    let mut show = Show::new(&[0], vec![], false);
    show.load(vec![cue(0.2, 0, 1), cue(0.7, 0, 2)]);
    show.play();
    show.wait_sent(2);
    show.played_past(0.9);
    assert_eq!(show.marks(), [1, 2]);
    assert_apart(show.when(2), show.when(1), 500.0);
    let status = show.engine.status().osc;
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].state, OscOutState::Sending);
    assert_eq!((status[0].sent, status[0].missed), (2, 0));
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
    let mut show = Show::new(&[-100, 0, 150], vec![], false);
    show.load(vec![cue(0.4, 0, 1), cue(0.4, 1, 2), cue(0.4, 2, 3)]);
    show.play();
    show.wait_sent(3);
    assert_eq!(show.marks(), [1, 2, 3]);
    assert_apart(show.when(2), show.when(1), 100.0);
    assert_apart(show.when(3), show.when(2), 150.0);
}

#[test]
fn the_next_track_sends_from_its_first_sample() {
    let mut show = Show::new(&[0], vec![], false);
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
    assert_apart(show.when(2), show.when(1), 200.0);
    assert_apart(show.when(3), show.when(2), 200.0);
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
