//! A track told a new length while it plays: its file changed, and its music is the new one's.

use std::any::Any;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::{
    ChannelSource, DeviceInfo, EndAction, Engine, EngineEvent, Loader, LoopRange, LtcRenderer,
    LtcSlot, LtcSlotState, Media, MediaError, MediaInfo, OpenDevice, OscDestination, OscEvent,
    OscSink, Problem, Resume, Status, StreamConfig, TrackSpec, TransportState,
};
use timecode::ltc::LtcDecoder;
use timecode::FrameRate;

const SR: u32 = 48_000;
const BLOCK: usize = 480;
/// One frame at 25 fps.
const FRAME: i64 = 1_920;
/// 01:00:00:00 at 25 fps.
const START: u64 = 90_000;
/// The music counts: sample i of "a" is i + 1 of these, and of any other track minus that.
const STEP: f32 = 1.0 / (1 << 23) as f32;
const FADE: usize = 480;

fn samples(seconds: f64) -> i64 {
    (seconds * f64::from(SR)) as i64
}

#[derive(Default)]
struct Heard {
    left: Vec<f32>,
    right: Vec<f32>,
}

/// Two devices, "music" and "ltc". "music" stops asking for audio once a block holds sample
/// `stop_at` of "a", until it is let go on.
struct Fake {
    stop_at: Arc<AtomicI64>,
    stopped: Arc<AtomicBool>,
    refused: AtomicBool,
    /// Opened, it does not call back until this is off.
    mute: Arc<AtomicBool>,
    health: Mutex<Option<Arc<Health>>>,
    opens: AtomicU64,
    music: Arc<Mutex<Heard>>,
    ltc: Arc<Mutex<Heard>>,
    /// The longest a block was rendered after it was due, in samples.
    late: Arc<AtomicI64>,
}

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

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake {
            stop_at: Arc::new(AtomicI64::new(i64::MAX)),
            stopped: Arc::default(),
            refused: AtomicBool::new(false),
            mute: Arc::default(),
            health: Mutex::default(),
            opens: AtomicU64::new(0),
            music: Arc::default(),
            ltc: Arc::default(),
            late: Arc::default(),
        })
    }

    fn run(
        &self,
        name: &str,
        epoch: Instant,
        mut render: impl FnMut(&mut [f32], u64) + Send + 'static,
    ) -> Opened {
        let music = name == "music";
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let heard = if music { &self.music } else { &self.ltc }.clone();
        let (stop_at, stopped) = (self.stop_at.clone(), self.stopped.clone());
        let (mute, late) = (self.mute.clone(), self.late.clone());
        let thread = std::thread::spawn(move || {
            let mut began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; BLOCK * 2];
            while !stopping.load(Ordering::SeqCst) {
                let last = heard.lock().unwrap().left.last().copied().unwrap_or(0.0);
                let holds = music && (last / STEP) as i64 > stop_at.load(Ordering::SeqCst);
                if holds || (music && mute.load(Ordering::SeqCst)) {
                    let held = Instant::now();
                    // Still alive, so the engine does not give the device up.
                    if holds {
                        beat.callback();
                        stopped.store(true, Ordering::SeqCst);
                    }
                    sleep(Duration::from_millis(1));
                    began += held.elapsed();
                    continue;
                }
                let due = began.elapsed().as_nanos() as u64 * u64::from(SR) / 1_000_000_000;
                if clock + BLOCK as u64 > due {
                    sleep(Duration::from_millis(2));
                    continue;
                }
                late.fetch_max((due - clock) as i64 - BLOCK as i64, Ordering::SeqCst);
                let at = began.saturating_duration_since(epoch).as_nanos() as u64
                    + clock * 1_000_000_000 / u64::from(SR);
                render(&mut out, at);
                beat.callback();
                let mut heard = heard.lock().unwrap();
                heard.left.extend(out.iter().step_by(2));
                heard.right.extend(out.iter().skip(1).step_by(2));
                clock += BLOCK as u64;
            }
        });
        Opened {
            info: OpenDevice {
                id: None,
                name: name.into(),
                channels: 2,
                sample_rate: SR,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        }
    }

    /// Runs up to the block that holds sample `at` of "a", and stands there.
    fn stand_at(&self, at: i64) {
        self.stop_at.store(at, Ordering::SeqCst);
        wait_until("the device stands", || self.stopped.load(Ordering::SeqCst));
    }

    fn go_on(&self) {
        self.stop_at.store(i64::MAX, Ordering::SeqCst);
        self.stopped.store(false, Ordering::SeqCst);
    }

    fn invalidate(&self) {
        let health = self.health.lock().unwrap().clone().unwrap();
        health.invalidate("the sample rate changed".into());
    }
}

impl Devices for Fake {
    fn list(&self) -> Vec<DeviceInfo> {
        ["music", "ltc"]
            .map(|name| DeviceInfo {
                id: None,
                name: name.into(),
                channels: 2,
                is_default: name == "music",
            })
            .to_vec()
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        if self.refused.load(Ordering::SeqCst) {
            return Err(Problem::DeviceOpen("busy".into()));
        }
        self.opens.fetch_add(1, Ordering::SeqCst);
        let mut renderer = make(SR, 2);
        let opened = self.run("music", epoch, move |out, at| renderer.render(out, at));
        *self.health.lock().unwrap() = Some(opened.health.clone());
        Ok(opened)
    }

    fn open_ltc(
        &self,
        _: &DeviceRef,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(SR, 2);
        Ok(self.run("ltc", epoch, move |out, at| renderer.render(out, at)))
    }
}

/// Files as long as told here, whatever their tracks say.
fn counting(seconds: f64, open: Arc<AtomicBool>) -> Loader {
    Arc::new(
        move |path: &Path, _: &[u16], rate: u32, cancel: &AtomicBool| {
            while !open.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
                sleep(Duration::from_millis(1));
            }
            let step = if path == Path::new("a.wav") {
                STEP
            } else {
                -STEP
            };
            let left: Box<[f32]> = (1..=samples(seconds)).map(|i| i as f32 * step).collect();
            let info = MediaInfo {
                sample_rate: SR,
                channels: 2,
                frames: left.len() as u64,
            };
            let media = Media {
                sample_rate: rate,
                right: left.clone(),
                left,
            };
            Ok::<_, MediaError>((media, info))
        },
    )
}

fn track(id: &str, seconds: f64) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: SR,
        frames: samples(seconds) as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: START,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

struct Osc(Arc<Mutex<Vec<u8>>>);

impl OscSink for Osc {
    fn send(&mut self, _: u8, packet: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().push(packet[0]);
        Ok(())
    }
}

/// Music on the first channel of "music", its LTC on the second.
struct Rig {
    engine: Engine,
    fake: Arc<Fake>,
    told: Arc<Mutex<Vec<TransportState>>>,
    cues: Arc<Mutex<Vec<u8>>>,
}

fn rig(loader: Loader) -> Rig {
    rig_on(loader, StreamConfig::in_memory_only())
}

fn rig_on(loader: Loader, stream: StreamConfig) -> Rig {
    let fake = Fake::new();
    let devices: Arc<dyn Devices> = fake.clone();
    let told: Arc<Mutex<Vec<TransportState>>> = Arc::default();
    let sink = told.clone();
    let engine = Engine::start_with_devices(loader, devices, stream, move |event| {
        if let EngineEvent::Transport(state) = event {
            sink.lock().unwrap().push(state);
        }
    });
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
    let cues: Arc<Mutex<Vec<u8>>> = Arc::default();
    engine.set_osc_with(
        true,
        false,
        vec![OscDestination {
            target: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 53_000),
            interface: None,
            offset_ms: 0,
        }],
        Box::new(Osc(cues.clone())),
    );
    Rig {
        engine,
        fake,
        told,
        cues,
    }
}

impl Rig {
    /// "a" told as `seconds` long, playing from `from`.
    fn play_a(&self, seconds: f64, from: f64) {
        self.engine.load(1, Some(track("a", seconds)));
        self.engine.seek(2, samples(from));
        self.engine.play(3);
        self.past(from + 0.05);
    }

    fn past(&self, seconds: f64) {
        wait_until(&format!("past {seconds} s"), || {
            let state = self.engine.state();
            state.status == Status::Playing && state.position_samples > samples(seconds)
        });
    }

    /// As the app sends it: with where it was told, to go on from there if it must.
    fn new_length(&self, seconds: f64) {
        self.new_length_with(seconds, None);
    }

    fn new_length_with(&self, seconds: f64, next: Option<(TrackSpec, EndAction)>) {
        let resume = Resume {
            position_samples: self.engine.state().position_samples,
            play: true,
        };
        self.engine.edit(5, track("a", seconds), next, Some(resume));
    }

    /// The same while the device stands: taken in by the engine before the device goes on.
    fn new_length_while_it_stands(&self, seconds: f64, next: Option<(TrackSpec, EndAction)>) {
        self.new_length_with(seconds, next);
        sleep(Duration::from_millis(100));
        self.fake.go_on();
    }

    /// The samples of the tracks heard, from the first one on: "a" from 1, others below 0.
    fn heard(&self) -> Vec<i64> {
        let heard = self.fake.music.lock().unwrap();
        let all = heard.left.iter().map(|s| (s / STEP).round() as i64);
        all.skip_while(|&s| s == 0).collect()
    }

    fn states(&self) -> Vec<(Status, i64)> {
        let told = self.told.lock().unwrap();
        told.iter()
            .skip_while(|state| state.status != Status::Playing)
            .map(|state| (state.status, state.position_samples))
            .collect()
    }

    /// Never stopped, never back: but for as long as the device stood, which the line told runs
    /// on through and a new length read then does not.
    fn assert_told_playing_on(&self) {
        let states = self.states();
        let late = self.fake.late.load(Ordering::SeqCst);
        let on =
            |pair: &[(Status, i64)]| pair[1].0 == Status::Playing && pair[1].1 >= pair[0].1 - late;
        assert!(states.windows(2).all(on), "{late} late: {states:?}");
    }
}

/// Past its fade-in, each sample is the next one: nothing left out, silent or twice.
#[track_caller]
fn assert_unbroken(heard: &[i64]) {
    let run = &heard[FADE.min(heard.len())..];
    let broken = run.windows(2).position(|pair| pair[1] != pair[0] + 1);
    let around = broken.map(|at| &run[at.saturating_sub(2)..(at + 4).min(run.len())]);
    assert_eq!(broken, None, "{around:?}");
}

/// The timecode frames in `heard`, in order: none left out.
#[track_caller]
fn assert_ltc_unbroken(heard: &[f32], past: i64) {
    let frames: Vec<u64> = LtcDecoder::new(SR)
        .push(heard)
        .iter()
        .map(|frame| frame.timecode.to_frame_number(FrameRate::F25).unwrap())
        .collect();
    let broken = frames.windows(2).find(|pair| pair[1] != pair[0] + 1);
    assert_eq!(broken, None, "{frames:?}");
    let last = frames.last().copied().unwrap_or(0);
    assert!(last >= START + (past / FRAME) as u64, "ended at {last}");
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "waited too long: {what}");
        sleep(Duration::from_millis(1));
    }
}

fn open() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

#[test]
fn a_longer_file_plays_on_past_the_old_end_without_a_break() {
    let rig = rig(counting(4.0, open()));
    let every = samples(0.04) as usize;
    let cue = |n: usize| OscEvent {
        sample: (n * every) as i64 + 7,
        dest: 0,
        bytes: vec![n as u8],
    };
    // From 0.2 s: played as it is loaded, the track is new to a sender that wakes late.
    rig.engine.set_osc_events("a", (5..100).map(cue).collect());
    rig.engine.set_ltc_slots(vec![Some(LtcSlot {
        device: "ltc".into(),
        device_id: None,
        routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
        delay_ms: 0,
        music: false,
    })]);
    wait_until("the LTC slot", || {
        rig.engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    rig.play_a(1.0, 0.0);
    rig.past(0.4);
    rig.new_length(4.0);
    rig.past(1.5);

    assert_unbroken(&rig.heard());
    rig.assert_told_playing_on();
    assert_eq!(rig.engine.state().seq, 5);
    let past = samples(1.3);
    assert_ltc_unbroken(&rig.fake.music.lock().unwrap().right, past);
    assert_ltc_unbroken(&rig.fake.ltc.lock().unwrap().right, past);
    let cues = rig.cues.lock().unwrap().clone();
    let all: Vec<u8> = (5..).take(cues.len()).collect();
    assert_eq!(cues, all, "each cue once");
    assert!(cues.len() > 28, "the cues past the old end: {}", cues.len());
}

#[test]
fn a_length_that_comes_in_the_last_block_plays_on() {
    let rig = rig(counting(4.0, open()));
    rig.play_a(1.0, 0.5);
    rig.fake.stand_at(samples(1.0) - BLOCK as i64 - 1);
    rig.new_length_while_it_stands(4.0, None);
    rig.past(1.2);
    assert_unbroken(&rig.heard());
    rig.assert_told_playing_on();
}

/// The app still took it for playing: from where it was told last, as before.
#[test]
fn a_length_that_comes_just_after_the_old_end_plays_on() {
    let rig = rig(counting(4.0, open()));
    rig.play_a(1.0, 0.5);
    rig.fake.stand_at(samples(1.0) - 1);
    sleep(Duration::from_millis(50));
    let resume = Resume {
        position_samples: samples(1.0) - 960,
        play: true,
    };
    rig.engine.edit(5, track("a", 4.0), None, Some(resume));
    sleep(Duration::from_millis(100));
    rig.fake.go_on();
    rig.past(1.2);
}

#[test]
fn a_length_that_comes_in_the_last_block_moves_the_next_track_to_the_new_end() {
    let rig = rig(counting(1.5, open()));
    let next = || Some((track("b", 1.5), EndAction::PlayNext));
    rig.play_a(1.0, 0.5);
    rig.engine
        .set_next(Some(track("b", 1.5)), EndAction::PlayNext);
    sleep(Duration::from_millis(100));
    rig.fake.stand_at(samples(1.0) - BLOCK as i64 - 1);
    rig.new_length_while_it_stands(1.5, next());
    wait_until("b", || {
        let state = rig.engine.state();
        state.track_id.as_deref() == Some("b") && state.position_samples > samples(0.1)
    });
    let heard = rig.heard();
    let b = heard.iter().position(|&s| s < 0).unwrap();
    assert_unbroken(&heard[..b]);
    assert_eq!(heard[b - 1], samples(1.5));
    let of_b: Vec<i64> = heard[b..].iter().map(|s| -s).collect();
    assert_eq!(of_b[0], 1);
    assert!(of_b.windows(2).all(|pair| pair[1] == pair[0] + 1));
}

#[test]
fn a_length_that_comes_just_after_the_switch_leaves_the_next_track_playing() {
    let rig = rig(counting(1.5, open()));
    rig.play_a(1.0, 0.5);
    rig.engine
        .set_next(Some(track("b", 1.5)), EndAction::PlayNext);
    sleep(Duration::from_millis(100));
    rig.fake.stand_at(samples(1.0) - 1);
    rig.new_length_while_it_stands(1.5, Some((track("b", 1.5), EndAction::PlayNext)));
    sleep(Duration::from_millis(400));
    let state = rig.engine.state();
    assert_eq!(state.track_id.as_deref(), Some("b"));
    assert_eq!(state.status, Status::Playing);
    let of_b: Vec<i64> = rig.heard().into_iter().filter(|&s| s < 0).collect();
    assert_eq!(of_b[0], -1);
    assert!(of_b.windows(2).all(|pair| pair[1] == pair[0] - 1));
}

#[test]
fn a_loop_to_the_old_end_goes_round_where_it_was_set() {
    let rig = rig(counting(4.0, open()));
    let (a, b) = (samples(0.6), samples(1.0));
    rig.engine.load(1, Some(track("a", 1.0)));
    rig.engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        sample_rate: SR,
        start_sample: a as u64,
        end_sample: b as u64,
    }));
    rig.engine.seek(2, samples(0.5));
    rig.engine.play(3);
    rig.past(0.7);
    rig.new_length(4.0);
    sleep(Duration::from_millis(1_000));
    let state = rig.engine.state();
    assert_eq!(state.loop_range, Some((a as u64, b as u64)));
    let heard = rig.heard();
    let turns: Vec<(i64, i64)> = heard[FADE..]
        .windows(2)
        .filter(|pair| pair[1] != pair[0] + 1)
        .map(|pair| (pair[0], pair[1]))
        .collect();
    assert!(!turns.is_empty());
    assert!(turns.iter().all(|turn| *turn == (b, a + 1)), "{turns:?}");
}

#[test]
fn a_shorter_file_plays_to_its_new_end() {
    let rig = rig(counting(1.0, open()));
    rig.play_a(4.0, 0.5);
    rig.new_length(1.0);
    wait_until("the end", || rig.engine.state().status == Status::Stopped);
    sleep(Duration::from_millis(50));
    let heard = rig.heard();
    let sounds = heard.iter().position(|&s| s == 0).unwrap();
    assert_unbroken(&heard[..sounds]);
    assert_eq!(heard[sounds - 1], samples(1.0));
    assert_eq!(rig.engine.state().position_samples, samples(1.0));
}

/// On a device at 48 kHz: an end between two of its samples is told exactly.
fn stops_at_its_new_end_exactly(file_rate: u32, lengths: [u64; 3]) {
    let loader: Loader = Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let left: Box<[f32]> = vec![0.1; rate as usize * 4].into();
        let info = MediaInfo {
            sample_rate: file_rate,
            channels: 2,
            frames: u64::from(file_rate) * 4,
        };
        let media = Media {
            sample_rate: rate,
            right: left.clone(),
            left,
        };
        Ok::<_, MediaError>((media, info))
    });
    let rig = rig(loader);
    let of = |frames| TrackSpec {
        sample_rate: file_rate,
        frames,
        ..track("a", 1.0)
    };
    for (seq, frames) in [0, 10, 20].into_iter().zip(lengths) {
        rig.engine.load(seq + 1, Some(of(100_003)));
        rig.engine.seek(seq + 2, 40_000);
        rig.engine.play(seq + 3);
        wait_until("plays", || {
            let state = rig.engine.state();
            state.seq == seq + 3 && state.position_samples > 41_000
        });
        let resume = Resume {
            position_samples: rig.engine.state().position_samples,
            play: true,
        };
        rig.engine.edit(seq + 5, of(frames), None, Some(resume));
        wait_until("the end", || rig.engine.state().status == Status::Stopped);
        let state = rig.engine.state();
        assert_eq!(
            (state.seq, state.position_samples as u64),
            (seq + 5, frames)
        );
    }
}

#[test]
fn a_file_at_44_1_khz_stops_at_its_new_end_exactly() {
    stops_at_its_new_end_exactly(44_100, [50_001, 60_013, 110_009]);
}

#[test]
fn a_file_at_96_khz_stops_at_its_new_end_exactly() {
    stops_at_its_new_end_exactly(96_000, [60_001, 80_013, 110_009]);
}

#[test]
fn a_file_shorter_than_where_it_plays_stops_at_its_new_end() {
    let rig = rig(counting(1.0, open()));
    rig.play_a(4.0, 1.5);
    rig.new_length(1.0);
    wait_until("the stop", || rig.engine.state().seq == 5);
    sleep(Duration::from_millis(200));
    let state = rig.engine.state();
    assert_eq!(
        (state.status, state.position_samples),
        (Status::Stopped, samples(1.0))
    );
    let states = rig.states();
    assert!(
        states.iter().all(|(_, at)| *at >= samples(1.0)),
        "{states:?}"
    );
}

#[test]
fn a_file_shorter_than_where_it_plays_goes_on_to_the_next_track() {
    let rig = rig(counting(1.0, open()));
    let next = || Some((track("b", 1.0), EndAction::PlayNext));
    rig.play_a(4.0, 1.5);
    rig.engine
        .set_next(Some(track("b", 1.0)), EndAction::PlayNext);
    sleep(Duration::from_millis(100));
    rig.new_length_with(1.0, next());
    wait_until("b", || {
        let state = rig.engine.state();
        state.track_id.as_deref() == Some("b") && state.position_samples > samples(0.3)
    });
    let of_b: Vec<i64> = rig.heard().into_iter().filter(|&s| s < 0).collect();
    assert_eq!(of_b[0], -1);
    assert!(of_b.windows(2).all(|pair| pair[1] == pair[0] - 1));
    let states = rig.states();
    assert!(
        states.iter().all(|(status, _)| *status == Status::Playing),
        "{states:?}"
    );
}

#[test]
fn a_file_shorter_than_where_its_play_began_does_not_return_past_its_new_end() {
    let rig = rig(counting(1.0, open()));
    rig.engine.set_return_to_start(1, true);
    rig.play_a(4.0, 1.5);
    rig.new_length(1.0);
    wait_until("the stop", || rig.engine.state().status == Status::Stopped);
    assert_eq!(rig.engine.state().position_samples, samples(1.0));
}

#[test]
fn a_file_shorter_than_where_it_is_paused_stands_at_its_new_end() {
    let rig = rig(counting(1.0, open()));
    rig.play_a(4.0, 1.5);
    rig.engine.pause(4);
    wait_until("paused", || rig.engine.state().status == Status::Paused);
    let resume = Resume {
        position_samples: rig.engine.state().position_samples,
        play: false,
    };
    rig.engine.edit(5, track("a", 1.0), None, Some(resume));
    wait_until("the answer", || rig.engine.state().seq == 5);
    sleep(Duration::from_millis(100));
    let state = rig.engine.state();
    assert_ne!(state.status, Status::Playing);
    assert_eq!(state.position_samples, samples(1.0));
}

#[test]
fn a_length_that_comes_while_the_music_is_read_plays_it_all() {
    let gate = Arc::new(AtomicBool::new(false));
    let rig = rig(counting(4.0, gate.clone()));
    rig.engine.load(1, Some(track("a", 1.0)));
    rig.engine.seek(2, samples(0.8));
    rig.engine.play(3);
    sleep(Duration::from_millis(50));
    let resume = Resume {
        position_samples: samples(0.8),
        play: true,
    };
    rig.engine.edit(5, track("a", 4.0), None, Some(resume));
    gate.store(true, Ordering::SeqCst);
    rig.past(1.2);
    assert_unbroken(&rig.heard());
}

fn wav(dir: &Path, seconds: f64) -> PathBuf {
    let path = dir.join("a.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for i in 1..=samples(seconds) {
        writer.write_sample(i as f32 * STEP).unwrap();
    }
    writer.finalize().unwrap();
    path
}

/// Read in small blocks, so none past the old end is there before the new length is.
#[test]
fn a_longer_file_played_from_a_cache_plays_on_past_the_old_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = wav(dir.path(), 6.0);
    let rig = rig_on(
        Arc::new(cuebo_engine::load_media),
        StreamConfig {
            in_memory_max_seconds: 0.5,
            block_frames: 4_096,
            ..StreamConfig::new(dir.path().join("cache"))
        },
    );
    let of = |seconds| TrackSpec {
        media: Some(path.clone()),
        ..track("a", seconds)
    };
    rig.engine.load(1, Some(of(1.0)));
    rig.engine.play(3);
    rig.past(0.3);
    let resume = Resume {
        position_samples: rig.engine.state().position_samples,
        play: true,
    };
    rig.engine.edit(5, of(6.0), None, Some(resume));
    rig.past(2.0);
    assert_unbroken(&rig.heard());
    rig.assert_told_playing_on();
    assert_eq!(rig.engine.status().underruns, 0);
}

/// The device comes back after the length, or opens before it and calls back after.
fn new_length_as_the_device_comes_back(mute: bool) {
    let rig = rig(counting(4.0, open()));
    rig.play_a(1.2, 0.3);
    rig.fake.refused.store(!mute, Ordering::SeqCst);
    rig.fake.mute.store(mute, Ordering::SeqCst);
    let opens = rig.fake.opens.load(Ordering::SeqCst);
    rig.fake.invalidate();
    if mute {
        wait_until("opened again", || {
            rig.fake.opens.load(Ordering::SeqCst) > opens
        });
    } else {
        wait_until("the silent clock", || rig.engine.status().device.is_none());
    }
    rig.new_length(4.0);
    sleep(Duration::from_millis(50));
    rig.fake.refused.store(false, Ordering::SeqCst);
    rig.fake.mute.store(false, Ordering::SeqCst);
    wait_until("the device", || rig.engine.status().device.is_some());
    // The position told runs on without the device, so it does not say what was heard.
    wait_until("0.2 s of sound past 1.8 s", || {
        let heard = rig.heard();
        let since_silence = heard.iter().rev().take_while(|&&s| s != 0).count();
        heard.last() > Some(&samples(1.8)) && since_silence as i64 > samples(0.2)
    });
    rig.assert_told_playing_on();
    let heard = rig.heard();
    let back = heard.iter().rposition(|&s| s == 0).map_or(0, |at| at + 1);
    assert_unbroken(&heard[back..]);
}

#[test]
fn a_length_that_comes_on_the_silent_clock_holds_once_the_device_is_back() {
    new_length_as_the_device_comes_back(false);
}

#[test]
fn a_length_that_comes_while_the_device_opens_holds_once_it_plays() {
    new_length_as_the_device_comes_back(true);
}
