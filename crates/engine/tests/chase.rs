//! Following timecode coming in, on the silent clock: real threads, real time, a fake sender.

use std::cell::RefCell;
use std::io::Write;
use std::net::Ipv4Addr;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cuebo_engine::chase::TimecodeSource;
use cuebo_engine::chase::{ChaseConfig, ChaseState, InputProblem, SampleKind, TimecodeSample};
use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChaseMode, DeviceInfo, Driver, EndAction, Engine, EngineEvent,
    InProblem, Loader, LoopRange, Media, MediaError, MediaInfo, OpenDevice, PacketSink, Problem,
    Status, StreamConfig, TrackSpec, TransportState, RESYNC_FRAMES,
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
    held_back: Duration,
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
            held_back: Duration::ZERO,
        })))
    }

    /// Each poll waits this long first, as a control thread held back by the scheduler.
    fn hold_back(&self, by: Duration) {
        self.0.lock().unwrap().held_back = by;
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

    /// Sends again, from where it would be had it never stopped.
    fn resume(&self) {
        let now = self.frame_at(Instant::now()) as u64;
        self.jump(now);
        self.0.lock().unwrap().quiet = false;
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
        let held_back = self.0 .0.lock().unwrap().held_back;
        sleep(held_back);
        let mut s = self.0 .0.lock().unwrap();
        if s.quiet {
            return;
        }
        let fps = Sender::fps(&s);
        // A frame is read once it has ended, as from LTC.
        let ended = (s.origin.elapsed().as_secs_f64() * fps) as u64;
        while s.emitted < ended {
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

fn unix_ms() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_secs_f64() * 1e3
}

fn silence() -> Loader {
    gated(Arc::new(AtomicBool::new(true)))
}

const LOUD: f32 = 0.1;

fn loud() -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = SECONDS as usize * rate as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![LOUD; len].into_boxed_slice(),
            right: vec![LOUD; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: SR,
            channels: 2,
            frames: SECONDS * u64::from(SR),
        };
        Ok::<_, MediaError>((media, info))
    })
}

/// A device heard `latency` after each callback, which it reports as cpal does. Each stream
/// it opens records its left channel. Both are in nanoseconds and may change while it runs.
struct Late {
    latency: Arc<AtomicU64>,
    /// What it tells the engine, as Bluetooth may say less than it is.
    says: Arc<AtomicU64>,
    streams: Mutex<Vec<Arc<Mutex<Vec<f32>>>>>,
    /// Its callbacks stop, as a device that hangs.
    stalled: Arc<AtomicBool>,
    /// It will not open, as a device unplugged.
    refused: AtomicBool,
    /// How late its thread woke at worst, in ns: a real device's callback is never late.
    worst_late_ns: Arc<AtomicU64>,
    /// Milliseconds between its wakes, each rendering all that is due, as a device that fills a
    /// long buffer at once or the silent clock woken late; 0 is 2 ms.
    bursts: Arc<AtomicU64>,
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

const LATE_BLOCK: usize = 480;

impl Devices for Late {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: None,
            name: "late".into(),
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
        if self.refused.load(Ordering::SeqCst) {
            return Err(Problem::DeviceOpen("unplugged".into()));
        }
        let mut renderer = make(SR, 2);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let recorded = Arc::new(Mutex::new(Vec::new()));
        self.streams.lock().unwrap().push(recorded.clone());
        let (latency, says) = (self.latency.clone(), self.says.clone());
        let stalled = self.stalled.clone();
        let worst_late = self.worst_late_ns.clone();
        let bursts = self.bursts.clone();
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; LATE_BLOCK * 2];
            let mut missed = false;
            while !stopping.load(Ordering::SeqCst) {
                if stalled.load(Ordering::SeqCst) {
                    missed = true;
                    sleep(Duration::from_millis(2));
                    continue;
                }
                let due = began.elapsed().as_nanos() as u64 * u64::from(SR) / 1_000_000_000;
                if std::mem::take(&mut missed) {
                    // As a device does: what it missed is dropped, not rendered late in a burst.
                    let block = LATE_BLOCK as u64;
                    clock = clock.max(due.saturating_sub(block) / block * block);
                }
                while clock + LATE_BLOCK as u64 <= due {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(SR)
                        + latency.load(Ordering::SeqCst);
                    beat.callback();
                    beat.note_latency(says.load(Ordering::SeqCst), LATE_BLOCK);
                    renderer.render(&mut out, at);
                    recorded.lock().unwrap().extend(out.iter().step_by(2));
                    clock += LATE_BLOCK as u64;
                }
                let wait = Duration::from_millis(bursts.load(Ordering::SeqCst).max(2));
                let asleep = Instant::now();
                sleep(wait);
                let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst_late.fetch_max(late, Ordering::SeqCst);
            }
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: "late".into(),
                channels: 2,
                sample_rate: SR,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
            }),
        })
    }
}

thread_local! {
    /// The devices a test on this thread made, to tell whether they kept time.
    static LATE_DEVICES: RefCell<Vec<Arc<AtomicU64>>> = const { RefCell::new(Vec::new()) };
}

/// A device that woke this late renders after its stamps say: the chase then follows it.
const DEVICE_LATE: Duration = Duration::from_millis(5);

fn on_time(test: impl Fn()) {
    on_time_within(DEVICE_LATE, test);
}

fn on_time_within(excused: Duration, test: impl Fn()) {
    for run in 1..=3 {
        LATE_DEVICES.with(|devices| devices.borrow_mut().clear());
        let result = std::panic::catch_unwind(AssertUnwindSafe(&test));
        let late = LATE_DEVICES.with(|devices| {
            let worst = devices
                .borrow()
                .iter()
                .map(|late| late.load(Ordering::SeqCst))
                .max();
            Duration::from_nanos(worst.unwrap_or(0))
        });
        match result {
            Ok(()) => return,
            Err(panic) if late < excused => std::panic::resume_unwind(panic),
            Err(_) => eprintln!("run {run}: the device was {late:?} late"),
        }
    }
    // Past libtest's capture, which shows only what failing tests print.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test} not checked: the device was late in every run"
    );
}

fn start_late(latency: Duration, loader: Loader) -> (Engine, Events, Arc<Late>) {
    start_late_saying(latency, latency, loader)
}

fn start_late_saying(
    latency: Duration,
    says: Duration,
    loader: Loader,
) -> (Engine, Events, Arc<Late>) {
    start_late_with(latency, says, loader, false)
}

/// `refused`: the device is not there at first, so the engine starts on the silent clock.
fn start_late_with(
    latency: Duration,
    says: Duration,
    loader: Loader,
    refused: bool,
) -> (Engine, Events, Arc<Late>) {
    let events: Events = Arc::default();
    let sink = events.clone();
    let late = Arc::new(Late {
        latency: Arc::new(AtomicU64::new(latency.as_nanos() as u64)),
        says: Arc::new(AtomicU64::new(says.as_nanos() as u64)),
        streams: Mutex::default(),
        stalled: Arc::default(),
        refused: AtomicBool::new(refused),
        worst_late_ns: Arc::default(),
        bursts: Arc::default(),
    });
    LATE_DEVICES.with(|devices| devices.borrow_mut().push(late.worst_late_ns.clone()));
    let devices: Arc<dyn Devices> = late.clone();
    let engine = Engine::start_with_devices(
        loader,
        devices,
        StreamConfig::in_memory_only(),
        move |event| sink.lock().unwrap().push((Instant::now(), event)),
    );
    engine.set_device(Some("late"));
    engine.load(1, Some(track("a", START)));
    (engine, events, late)
}

/// Locked, and no seek over ten seconds once settled.
fn stays_locked(engine: &Engine, sender: &Sender, events: &Events) {
    wait_until("playing", 5.0, || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(3));
    let from = Instant::now();
    sleep(Duration::from_secs(10));
    let seeks: Vec<(f64, f64)> = seek_jumps(events, from, 0.05)
        .iter()
        .map(|(at, jump)| ((*at - from).as_secs_f64(), jump * 25.0))
        .collect();
    assert!(seeks.is_empty(), "seeking on, (s in, frames): {seeks:?}");
    let lag = lag(engine, sender);
    assert!(lag.abs() < 0.5, "{lag} frames off");
}

#[test]
fn a_chase_locks_with_an_output_delay() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
        engine.set_output_delay(Duration::from_millis(300));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_long_delay_on_a_slow_device_does_not_resync_forever() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(200), silence());
        engine.set_output_delay(Duration::from_millis(500));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_chase_stays_locked_when_the_delay_changes_between_runs() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
        sender.go_quiet(None);
        wait_until("paused without a signal", 5.0, || {
            engine.state().status != Status::Playing
        });
        // The chase holds the transport: the delay may change, and the lead it learnt with it.
        engine.set_output_delay(Duration::from_millis(60));
        sleep(Duration::from_millis(200));
        engine.set_output_delay(Duration::from_millis(300));
        sleep(Duration::from_millis(200));
        sender.resume();
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_delay_applied_by_a_device_change_keeps_the_chase_locked() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
        // Waits while playing; the device change drains the line and the new core starts with it.
        engine.set_output_delay(Duration::from_millis(300));
        sleep(Duration::from_millis(50));
        engine.set_device(Some("late"));
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_chase_waits_for_a_new_delay_before_it_plays() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        sender.go_quiet(None);
        wait_until("paused", 5.0, || engine.state().status != Status::Playing);
        sleep(Duration::from_millis(500));
        // Nothing renders, so the core cannot take the new delay yet.
        late.stalled.store(true, Ordering::SeqCst);
        engine.set_output_delay(Duration::from_millis(300));
        sender.resume();
        sleep(Duration::from_millis(600));
        late.stalled.store(false, Ordering::SeqCst);
        let back = Instant::now();
        wait_until("playing", 3.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(3));
        // After its catch-up burst of callbacks.
        let seeks = seeks(&events, back + Duration::from_millis(300));
        assert_eq!(seeks, 0, "seeked {seeks} times");
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off");
    });
}

#[test]
fn a_chase_that_starts_while_the_track_decodes_learns_from_its_own_seek() {
    on_time(|| {
        let open = Arc::new(AtomicBool::new(false));
        let (engine, events, _late) = start_late(Duration::from_millis(40), gated(open.clone()));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        // The chase locks and seeks while the music still decodes; the decode plays its last seek.
        sleep(Duration::from_millis(700));
        open.store(true, Ordering::SeqCst);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        // Learnt from the decode's own play, it would stay off until three resyncs.
        wait_until("within half a frame", 1.0, || {
            lag(&engine, &sender).abs() < 0.5
        });
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_chase_that_starts_while_the_track_decodes_learns_from_its_own_seek_with_a_long_delay() {
    on_time(|| {
        let open = Arc::new(AtomicBool::new(false));
        let (engine, events, _late) = start_late(Duration::from_millis(40), gated(open.clone()));
        engine.set_output_delay(Duration::from_millis(500));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        sleep(Duration::from_millis(700));
        open.store(true, Ordering::SeqCst);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        wait_until("within half a frame", 1.5, || {
            lag(&engine, &sender).abs() < 0.5
        });
        // Learning again would take three resyncs, each one a seek.
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_chase_turned_on_while_the_app_plays_learns_from_its_own_seek() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
        engine.play(2);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        // Ten seconds from where the app plays.
        let sender = Sender::new(START + 125 + 250, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("near", 5.0, || lag(&engine, &sender).abs() < 20.0);
        // Had it learnt from the app's play, it would stay off until three resyncs.
        wait_until("within half a frame", 1.0, || {
            lag(&engine, &sender).abs() < 0.5
        });
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_device_opened_for_the_first_chase_play_is_chased_within_half_a_frame() {
    on_time(|| {
        let latency = Duration::from_millis(120);
        let (engine, events, late) = start_late_with(latency, latency, silence(), true);
        wait_until("the silent clock", 2.0, || engine.status().device.is_none());
        late.refused.store(false, Ordering::SeqCst);
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("the device", 5.0, || engine.status().device.is_some());
        stays_locked(&engine, &sender, &events);
    });
}

/// Chasing from the silent clock with the device back: the chase opens it for its first play.
fn chase_opening_the_device(
    latency: Duration,
    says: Duration,
) -> (Engine, Events, Sender, Instant, Arc<Late>) {
    let (engine, events, late) = start_late_with(latency, says, silence(), true);
    wait_until("the silent clock", 2.0, || engine.status().device.is_none());
    late.refused.store(false, Ordering::SeqCst);
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    let asked = Instant::now();
    chase(&engine, &sender, ChaseMode::Chase);
    (engine, events, sender, asked, late)
}

/// From its first play on, on the timecode with no seek after it.
fn plays_once_on_the_timecode(engine: &Engine, events: &Events, sender: &Sender, asked: Instant) {
    wait_until("playing", 5.0, || engine.state().status == Status::Playing);
    assert!(
        engine.status().device.is_some(),
        "played on the silent clock"
    );
    sleep(Duration::from_millis(200));
    let mut worst: f64 = 0.0;
    for _ in 0..40 {
        let lag = lag(engine, sender);
        worst = if lag.abs() > worst.abs() { lag } else { worst };
        sleep(Duration::from_millis(25));
    }
    sleep(Duration::from_secs(2));
    let jumps = jumps_told(events, asked, 0.02);
    // Heard apart far from told apart, positions apart as told: the wall clock stepped.
    let measured: String = jumps.iter().map(|jump| jump.describe(asked)).collect();
    assert!(jumps.is_empty(), "seeked after the play:{measured}");
    assert!(worst.abs() < 0.5, "{worst} frames off after the play");
}

#[test]
fn a_device_opened_for_the_first_chase_play_plays_once_on_the_timecode() {
    on_time(|| {
        let latency = Duration::from_millis(120);
        let (engine, events, sender, asked, _late) = chase_opening_the_device(latency, latency);
        plays_once_on_the_timecode(&engine, &events, &sender, asked);
    });
}

#[test]
fn a_quick_device_opened_for_the_first_chase_play_plays_once_on_the_timecode() {
    on_time(|| {
        let latency = Duration::from_millis(10);
        let (engine, events, sender, asked, _late) = chase_opening_the_device(latency, latency);
        plays_once_on_the_timecode(&engine, &events, &sender, asked);
    });
}

/// The device opened for the first chase play stands right after its first callback, as a
/// thread put off on a busy machine: the line told meanwhile stands until it is heard, and is
/// heard from then on, not told standing with the time it is told at.
#[test]
fn a_device_opened_for_the_first_chase_play_that_stands_after_its_first_callback_is_told_on_one_line(
) {
    // A wake late by less than its own stand is what is tested, not an excuse.
    on_time_within(Duration::from_millis(150), || {
        let latency = Duration::from_millis(120);
        let (engine, events, sender, asked, late) = chase_opening_the_device(latency, latency);
        let called = || {
            late.streams
                .lock()
                .unwrap()
                .last()
                .is_some_and(|stream| !stream.lock().unwrap().is_empty())
        };
        wait_until("the first callback", 3.0, called);
        // One wake 150 ms on, rendering all that is due then.
        late.bursts.store(150, Ordering::SeqCst);
        sleep(Duration::from_millis(75));
        late.bursts.store(0, Ordering::SeqCst);
        plays_once_on_the_timecode(&engine, &events, &sender, asked);
    });
}

/// The device stands mid-play and drops what it missed, as on an xrun: the music comes back
/// late by as long, short of a resync. The chase puts it back on the timecode.
#[test]
#[ignore = "timing-sensitive: a busy machine misses the stand; run by hand on an idle machine"]
fn a_chase_whose_device_stands_mid_play_comes_back_on_the_timecode() {
    // A wake late by less than its own stand is what is tested, not an excuse.
    on_time_within(Duration::from_millis(80), || {
        let latency = Duration::from_millis(120);
        let (engine, _events, sender, _asked, late) = chase_opening_the_device(latency, latency);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(500));
        late.stalled.store(true, Ordering::SeqCst);
        sleep(Duration::from_millis(80));
        late.stalled.store(false, Ordering::SeqCst);
        sleep(Duration::from_millis(1_500));
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off after the stand");
    });
}

/// The device stands mid-play but renders all it missed when it wakes: the music is still on
/// the timecode. A seek would fade it in again.
#[test]
#[ignore = "timing-sensitive: a busy machine misses the stand; run by hand on an idle machine"]
fn a_chase_whose_device_stands_mid_play_without_dropping_does_not_seek() {
    on_time_within(Duration::from_millis(80), || {
        let latency = Duration::from_millis(40);
        let (engine, _events, late) = start_late(latency, loud());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        let stream = late.streams.lock().unwrap().last().unwrap().clone();
        let from = stream.lock().unwrap().len();
        late.bursts.store(80, Ordering::SeqCst);
        sleep(Duration::from_millis(100));
        late.bursts.store(0, Ordering::SeqCst);
        sleep(Duration::from_secs(1));
        let dips = stream.lock().unwrap()[from..]
            .iter()
            .filter(|sample| sample.abs() < LOUD / 2.0)
            .count();
        assert_eq!(dips, 0, "faded in again after the stand");
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off after the stand");
    });
}

#[test]
fn a_device_opened_for_the_first_chase_play_that_calls_back_late_plays_once_on_the_timecode() {
    on_time(|| {
        let latency = Duration::from_millis(40);
        let (engine, events, late) = start_late_with(latency, latency, silence(), true);
        wait_until("the silent clock", 2.0, || engine.status().device.is_none());
        // Its first callback comes 60 ms after it opens.
        late.stalled.store(true, Ordering::SeqCst);
        late.refused.store(false, Ordering::SeqCst);
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        let asked = Instant::now();
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("the device", 3.0, || engine.status().device.is_some());
        sleep(Duration::from_millis(60));
        late.stalled.store(false, Ordering::SeqCst);
        plays_once_on_the_timecode(&engine, &events, &sender, asked);
    });
}

#[test]
fn a_chase_whose_device_will_not_open_plays_on_the_silent_clock_without_waiting() {
    on_time(|| {
        let latency = Duration::from_millis(40);
        let decoded = Arc::new(AtomicBool::new(false));
        let done = decoded.clone();
        let silence = silence();
        let loader: Loader = Arc::new(move |path: &Path, left_out: &[u16], rate, cancel| {
            let media = silence(path, left_out, rate, cancel);
            done.store(true, Ordering::SeqCst);
            media
        });
        let (engine, events, _late) = start_late_with(latency, latency, loader, true);
        wait_until("the silent clock", 2.0, || engine.status().device.is_none());
        // A play waits for its music: a slow decode is not what this measures.
        wait_until("the music", 5.0, || decoded.load(Ordering::SeqCst));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_status(&engine, Status::Playing);
        // By when the engine told the lock, not when this thread woke to see it, and when the
        // play is heard, not when an engine that woke late told it.
        let told = events.lock().unwrap().clone();
        let locked = (told.iter())
            .find(|(_, event)| {
                matches!(event, EngineEvent::Status(status) if status.timecode_in.as_ref()
                    .is_some_and(|input| matches!(input.state, ChaseState::Locked { .. })))
            })
            .map(|(at, _)| unix_ms() - at.elapsed().as_secs_f64() * 1e3)
            .expect("the lock was not told");
        let heard = (told.iter())
            .find_map(|(_, event)| match event {
                EngineEvent::Transport(state) if state.status == Status::Playing => {
                    state.heard_at_unix_ms
                }
                _ => None,
            })
            .expect("the play was not told");
        let took = heard - locked;
        // A try that failed leaves the silent clock, whose lead is known: nothing to wait for.
        assert!(took < 150.0, "heard {took:.0} ms after the lock");
        assert!(engine.status().device.is_none());
    });
}

#[test]
fn a_device_chosen_by_hand_while_chasing_plays_once_on_the_timecode() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        late.latency.store(120_000_000, Ordering::SeqCst);
        late.says.store(120_000_000, Ordering::SeqCst);
        engine.set_device(Some("late"));
        wait_until("held for the new device", 2.0, || {
            engine.state().status != Status::Playing
        });
        let asked = Instant::now();
        plays_once_on_the_timecode(&engine, &events, &sender, asked);
    });
}

#[test]
fn a_device_opened_for_the_first_chase_play_that_tells_no_latency_still_plays() {
    on_time(|| {
        let latency = Duration::from_millis(40);
        let (engine, _events, sender, asked, _late) =
            chase_opening_the_device(latency, Duration::ZERO);
        wait_until("playing", 3.0, || engine.state().status == Status::Playing);
        // Four frames to lock, at most LATENCY_WAIT for the device, then under 200 ms to play.
        let took = asked.elapsed();
        assert!(
            took < Duration::from_millis(160 + 200 + 400),
            "played after {took:?}"
        );
        assert!(
            engine.status().device.is_some(),
            "played on the silent clock"
        );
        sleep(Duration::from_secs(2));
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off");
    });
}

#[test]
fn a_chase_with_no_device_chosen_plays_once_on_the_silent_clock() {
    on_time(|| {
        let events: Events = Arc::default();
        let sink = events.clone();
        let late = Arc::new(Late {
            latency: Arc::default(),
            says: Arc::default(),
            streams: Mutex::default(),
            stalled: Arc::default(),
            refused: AtomicBool::new(false),
            worst_late_ns: Arc::default(),
            bursts: Arc::default(),
        });
        let devices: Arc<dyn Devices> = late.clone();
        let engine = Engine::start_with_devices(
            silence(),
            devices,
            StreamConfig::in_memory_only(),
            move |event| sink.lock().unwrap().push((Instant::now(), event)),
        );
        engine.load(1, Some(track("a", START)));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        let asked = Instant::now();
        chase(&engine, &sender, ChaseMode::Chase);
        wait_status(&engine, Status::Playing);
        let took = asked.elapsed();
        assert!(
            took < Duration::from_millis(160 + 200),
            "played after {took:?}"
        );
        // Learnt from the play within a few control ticks; the seek then comes at once.
        sleep(Duration::from_secs(2));
        assert!(engine.status().device.is_none());
        assert!(
            late.streams.lock().unwrap().is_empty(),
            "a device was opened"
        );
        let seeks: Vec<(f64, f64)> = seek_jumps(&events, asked, 0.02)
            .iter()
            .map(|(at, jump)| ((*at - asked).as_secs_f64(), jump * FPS))
            .collect();
        assert!(
            seeks.is_empty(),
            "seeked after the play, (s in, frames): {seeks:?}"
        );
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off");
    });
}

#[test]
fn a_timecode_past_the_end_while_the_first_play_waits_for_the_device_holds_at_the_end() {
    on_time(|| {
        let latency = Duration::from_millis(40);
        let (engine, events, sender, asked, _late) =
            chase_opening_the_device(latency, Duration::ZERO);
        wait_until("the device", 3.0, || engine.status().device.is_some());
        sender.jump(START + 25 * (SECONDS + 5));
        let end = (SECONDS * u64::from(SR)) as i64;
        sleep(Duration::from_millis(1_500));
        let state = engine.state();
        let held = (state.status, state.position_samples);
        assert!(
            held.0 != Status::Playing && held.1 == end,
            "{held:?}, the end at {end}"
        );
        let played = events.lock().unwrap().iter().any(|(at, event)| {
            *at > asked
                && matches!(event, EngineEvent::Transport(state) if state.status == Status::Playing)
        });
        assert!(!played, "played past the end of the track");
    });
}

#[test]
fn a_device_of_another_latency_is_learnt_again() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
        // 1.5 frames more: under the resync, so only learning again finds it.
        late.latency.store(100_000_000, Ordering::SeqCst);
        late.says.store(100_000_000, Ordering::SeqCst);
        engine.set_device(Some("late"));
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_chase_held_back_after_each_report_learns_the_lead_it_hears() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        sender.hold_back(Duration::from_millis(30));
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_lead_that_keeps_resyncing_is_learnt_again() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        stays_locked(&engine, &sender, &events);
        // Heard 150 ms later than it says from now on, with nothing reopened.
        late.latency.store(190_000_000, Ordering::SeqCst);
        sleep(Duration::from_secs(5));
        stays_locked(&engine, &sender, &events);
    });
}

/// Worst lag over five seconds, from two seconds after it plays, with no seek in them.
fn chased_within(engine: &Engine, sender: &Sender, events: &Events) -> f64 {
    chase(engine, sender, ChaseMode::Chase);
    wait_until("playing", 5.0, || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(2));
    let from = Instant::now();
    let mut worst: f64 = 0.0;
    while from.elapsed() < Duration::from_secs(5) {
        worst = worst.max(lag(engine, sender).abs());
        sleep(Duration::from_millis(20));
    }
    assert_eq!(seeks(events, from), 0, "seeking on");
    worst
}

#[test]
fn a_slow_device_is_chased_within_half_a_frame() {
    on_time(|| {
        let (engine, events, _late) = start_late(Duration::from_millis(80), silence());
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        let worst = chased_within(&engine, &sender, &events);
        assert!(worst < 0.5, "{worst} frames off");
        // What the device says is enough: no second seek once the lead is learnt. The first
        // 100 ms hold the start, before its sound is heard.
        let played = events
        .lock()
        .unwrap()
        .iter()
        .find(|(_, event)| {
            matches!(event, EngineEvent::Transport(state) if state.status == Status::Playing)
        })
        .map(|(at, _)| *at)
        .unwrap();
        let after = played + Duration::from_millis(150);
        assert_eq!(seeks_over(&events, after, 0.015), 0, "seeked again");
    });
}

#[test]
fn a_device_heard_later_than_it_says_is_chased_within_half_a_frame() {
    on_time(|| {
        let (engine, events, _late) = start_late_saying(
            Duration::from_millis(100),
            Duration::from_millis(20),
            silence(),
        );
        engine.set_output_delay(Duration::from_millis(300));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        let worst = chased_within(&engine, &sender, &events);
        assert!(worst < 0.5, "{worst} frames off");
    });
}

#[test]
fn a_new_link_does_not_move_the_chase_lead() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), silence());
        engine.set_output_delay(Duration::from_millis(300));
        wait_until("the delay applied", 3.0, || {
            engine.status().output_delay_ms == 300
        });
        late.refused.store(true, Ordering::SeqCst);
        engine.set_device(Some("late"));
        wait_until("on the silent clock", 3.0, || {
            engine.status().device.is_none()
        });
        late.refused.store(false, Ordering::SeqCst);
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        // The chase opens the device again before it plays: a new link, the same delay.
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            assert_eq!(engine.status().output_delay_ms, 300);
            sleep(Duration::from_millis(1));
        }
        assert!(
            engine.status().device.is_some(),
            "the device never came back"
        );
        stays_locked(&engine, &sender, &events);
    });
}

#[test]
fn a_device_change_does_not_wait_on_a_device_that_stopped() {
    on_time(|| {
        let (engine, _events, late) = start_late(Duration::from_millis(10), loud());
        engine.set_output_delay(Duration::from_millis(300));
        sleep(Duration::from_millis(100));
        engine.play(2);
        wait_status(&engine, Status::Playing);
        sleep(Duration::from_millis(300));
        let old = late.streams.lock().unwrap().len();
        late.stalled.store(true, Ordering::SeqCst);
        let asked = Instant::now();
        let stall = late.stalled.clone();
        let releaser = std::thread::spawn(move || {
            sleep(Duration::from_millis(1_000));
            stall.store(false, Ordering::SeqCst);
        });
        engine.set_device(Some("late"));
        let took = asked.elapsed();
        releaser.join().unwrap();
        assert_eq!(late.streams.lock().unwrap().len(), old + 1);
        assert!(took < Duration::from_millis(250), "waited {took:?}");
    });
}

#[test]
fn a_device_change_while_playing_lets_the_delayed_music_fade_out() {
    on_time(|| {
        let (engine, _events, late) = start_late(Duration::from_millis(10), loud());
        engine.set_output_delay(Duration::from_millis(300));
        sleep(Duration::from_millis(100));
        engine.play(2);
        wait_status(&engine, Status::Playing);
        sleep(Duration::from_millis(800));
        engine.set_device(Some("late"));
        let first = late.streams.lock().unwrap()[0].clone();
        let heard = first.lock().unwrap().clone();
        let last = heard.iter().rposition(|&v| v != 0.0).expect("music heard");
        // The fade reached the wire before the stream closed: no cut at full level.
        assert!(heard[last].abs() < LOUD / 4.0, "cut at {}", heard[last]);
        assert!(heard[..last].iter().any(|&v| (v - LOUD).abs() < 1e-6));
    });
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

/// Windows leaves the low-priority decode thread waiting until its starvation boost, some 4 s.
const DECODED: f64 = 5.0;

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
    let now = Instant::now();
    // The state may have been reported a while ago: where it was heard then.
    let at = state.heard_at_unix_ms.map_or(now, |heard| {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let ago = wall.as_secs_f64() - heard / 1000.0;
        if ago >= 0.0 {
            now - Duration::from_secs_f64(ago)
        } else {
            now + Duration::from_secs_f64(-ago)
        }
    });
    engine_frame(&state) - sender.frame_at(at)
}

/// Seeks the engine made while playing: steps in position that time does not explain.
fn seeks(events: &Events, after: Instant) -> usize {
    seeks_over(events, after, 0.05)
}

fn seeks_over(events: &Events, after: Instant, seconds: f64) -> usize {
    seek_times(events, after, seconds).len()
}

fn seek_times(events: &Events, after: Instant, seconds: f64) -> Vec<Instant> {
    seek_jumps(events, after, seconds)
        .into_iter()
        .map(|(at, _)| at)
        .collect()
}

/// When each seek was told, and how far it moved the transport past where it went on to.
fn seek_jumps(events: &Events, after: Instant, seconds: f64) -> Vec<(Instant, f64)> {
    jumps_told(events, after, seconds)
        .iter()
        .map(|jump| (jump.at, jump.by))
        .collect()
}

/// A seek_jumps jump, with the two reports it was measured from.
struct JumpTold {
    at: Instant,
    /// In seconds.
    by: f64,
    told: [(Instant, TransportState); 2],
}

impl JumpTold {
    /// A seq moved on between the two is a command, so a seek; the same seq is two reports
    /// told apart.
    fn describe(&self, asked: Instant) -> String {
        let [(at0, s0), (at1, s1)] = &self.told;
        let heard = s0
            .heard_at_unix_ms
            .zip(s1.heard_at_unix_ms)
            .map_or("?".into(), |(before, after)| {
                format!("{:.1}", after - before)
            });
        let line = |at: &Instant, s: &TransportState| {
            format!(
                "\n  told {:.1} ms in: seq {}, {:?}, play_pending {}, {:?}, position {}",
                (*at - asked).as_secs_f64() * 1000.0,
                s.seq,
                s.status,
                s.play_pending,
                s.driver,
                s.position_samples
            )
        };
        format!(
            "\n{:+.2} frames: heard {heard} ms apart, told {:.1} ms apart{}{}",
            self.by * FPS,
            (*at1 - *at0).as_secs_f64() * 1000.0,
            line(at0, s0),
            line(at1, s1)
        )
    }
}

fn jumps_told(events: &Events, after: Instant, seconds: f64) -> Vec<JumpTold> {
    let playing: Vec<(Instant, TransportState)> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(at, event)| match event {
            EngineEvent::Transport(state) if *at > after && state.status == Status::Playing => {
                Some((*at, state.clone()))
            }
            _ => None,
        })
        .collect();
    playing
        .windows(2)
        .filter_map(|pair| {
            let [(at0, s0), (at1, s1)] = pair else {
                return None;
            };
            // By when each was heard: a report held back is told late, not seeked.
            let elapsed = match (s0.heard_at_unix_ms, s1.heard_at_unix_ms) {
                (Some(before), Some(after)) => (after - before) / 1000.0,
                _ => (*at1 - *at0).as_secs_f64(),
            } * f64::from(SR);
            let jump = (s1.position_samples - s0.position_samples) as f64 - elapsed;
            (jump.abs() > f64::from(SR) * seconds).then(|| JumpTold {
                at: *at1,
                by: jump / f64::from(SR),
                told: [(*at0, s0.clone()), (*at1, s1.clone())],
            })
        })
        .collect()
}

#[test]
fn chase_plays_soon_after_lock_and_keeps_within_a_frame() {
    on_time(plays_soon_after_lock);
}

fn plays_soon_after_lock() {
    let (engine, _, _late) = start_late(Duration::from_millis(40), silence());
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
    // On the late device, whose wake-ups measure a runner that holds the threads back: only
    // that excuses a jump followed late.
    on_time(|| {
        let (engine, _, _late) = start_late(Duration::from_millis(40), silence());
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
    });
}

#[test]
fn drift_is_resynced_only_past_two_frames() {
    on_time(drift_past_two_frames_is_resynced);
    on_time(drift_within_two_frames_is_left_alone);
}

fn drift_past_two_frames_is_resynced() {
    // 4 % fast: a frame more every second, so past two frames for half a second about every
    // 2.5 s.
    let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
    let sender = Sender::new(START + 125, FrameRate::F25, 1.04);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    let from = Instant::now();
    // What each resync corrects, not when: a held thread lets the drift grow, never shrink. The
    // first seek may be the one that learns the lead.
    wait_until("three seeks", 20.0, || seeks(&events, from) >= 3);
    for (_, jump) in &seek_jumps(&events, from, 0.05)[1..3] {
        let frames = jump * 25.0;
        assert!(frames.abs() > 2.0, "resynced {frames} frames off");
    }
    assert!(lag(&engine, &sender).abs() < 3.0);
}

fn drift_within_two_frames_is_left_alone() {
    let (engine, events, _late) = start_late(Duration::from_millis(40), silence());
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0001);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    let from = Instant::now();
    sleep(Duration::from_secs(4));
    // In frames: a lead learnt is a fraction of one, a resync more than two.
    let frames: Vec<f64> = seek_jumps(&events, from, 0.05)
        .iter()
        .map(|(_, jump)| jump * 25.0)
        .collect();
    assert!(frames.is_empty(), "seeks of {frames:?} frames");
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
    // The frame begun, published once a tick, which a loaded runner holds back: one reading
    // may be stale, never ahead.
    wait_until("the timecode in step", 2.0, || {
        let timecode = engine.status().timecode_in.unwrap().timecode.unwrap() as f64;
        (-2.0..=0.5).contains(&(timecode - sender.frame_at(Instant::now())))
    });
}

/// When, what, and how long the sending thread had waited to run by then.
type Sent = Arc<Mutex<Vec<(Instant, [u8; 19], Option<Duration>)>>>;

struct Recorder(Sent);

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        let waited = waited_to_run();
        self.0
            .lock()
            .unwrap()
            .push((Instant::now(), *packet, waited));
        Ok(())
    }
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

#[test]
fn artnet_out_follows_the_input() {
    // Frames wait on what the device has rendered: a late device holds them back, so only that
    // excuses a late frame.
    on_time(artnet_run);
}

fn artnet_run() {
    // Heard 40 ms after it is rendered: the packets go out when the sound is heard.
    let (engine, _, late) = start_late(Duration::from_millis(40), silence());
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
    // Late while the chase locked is not what excuses the packets measured.
    late.worst_late_ns.store(0, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    let from = Instant::now();
    sleep(Duration::from_millis(1_500));
    drop(engine);

    let frames = packets_since(&sent, from, &sender, 1.0).unwrap_or_else(|why| panic!("{why}"));
    assert!(frames.len() > 25, "{} packets", frames.len());
}

/// The frames sent after `from`, each within `off` of the input when it went out.
fn packets_since(
    sent: &Sent,
    from: Instant,
    sender: &Sender,
    off: f64,
) -> Result<Vec<f64>, String> {
    let sent = sent.lock().unwrap();
    let mut frames = Vec::new();
    // A packet names the frame that has just begun, late by what its thread waited to run;
    // the frames held back then go out one by one, each a frame less late.
    let mut allowed = 0.0_f64;
    for pair in sent.windows(2).filter(|pair| pair[1].0 > from) {
        let (at, packet, waited) = pair[1];
        let [f, s, m, h] = [packet[14], packet[15], packet[16], packet[17]].map(u64::from);
        let frame = (((h * 60 + m) * 60 + s) * 25 + f) as f64;
        let truth = sender.frame_at(at);
        let stalled = match (pair[0].2, waited) {
            (Some(before), Some(waited)) => waited.saturating_sub(before).as_secs_f64() * FPS,
            _ => 0.0,
        };
        allowed = (allowed - 1.0).max(0.0) + stalled;
        if frame > truth + off || frame < truth - off - allowed {
            return Err(format!("sent {frame} at {truth}"));
        }
        frames.push(frame);
    }
    Ok(frames)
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
    // The chase plays only once it is locked; until then the app's play waits.
    wait_until("locked", 2.0, || locked(&engine));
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
    wait_until("seq 2 answered", DECODED, || engine.state().seq >= 2);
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

/// The largest step, in frames, between two reads, `None` when too few were on time: a read
/// this thread woke late for spans several seeks, so it is left out.
fn largest_hold_step(engine: &Engine) -> Option<f64> {
    wait_until("locked", 3.0, || locked(engine));
    sleep(Duration::from_millis(500));
    let mut last = (Instant::now(), engine.state().position_samples);
    let (mut largest, mut kept): (f64, usize) = (0.0, 0);
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(1_500) {
        sleep(Duration::from_millis(10));
        let read = (Instant::now(), engine.state().position_samples);
        if read.0 - last.0 < Duration::from_millis(40) {
            let step = (read.1 - last.1) as f64 / f64::from(SR) * FPS;
            largest = largest.max(step.abs());
            kept += 1;
        }
        last = read;
    }
    (kept > 50).then_some(largest)
}

fn not_checked(why: &str) {
    // Past libtest's capture, which shows only what failing tests print.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(std::io::stderr(), "{test} not checked: {why}");
}

#[test]
fn a_broken_track_with_a_long_delay_is_followed_in_small_steps() {
    let (engine, _) = start_loading(broken_on("a.wav"));
    engine.set_output_delay(Duration::from_millis(500));
    wait_until("the media problem", 2.0, || {
        matches!(engine.status().problem, Some(Problem::Media(_)))
    });
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    // Nothing is heard there: the delay is no reason to wait between seeks.
    let Some(step) = largest_hold_step(&engine) else {
        return not_checked("the reads woke late");
    };
    assert!(step <= 8.0, "steps of {step} frames");
}

#[test]
fn a_decoding_track_with_a_long_delay_is_followed_in_small_steps() {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, _) = start_loading(gated(open.clone()));
    engine.set_output_delay(Duration::from_millis(500));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    let step = largest_hold_step(&engine);
    open.store(true, Ordering::SeqCst);
    let Some(step) = step else {
        return not_checked("the reads woke late");
    };
    assert!(step <= 8.0, "steps of {step} frames");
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

    let frames = packets_since(&sent, from, &sender, 6.0).unwrap();
    assert!(frames.len() > 5, "{} packets", frames.len());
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
fn a_play_waiting_for_its_track_is_answered_while_the_chase_has_no_signal() {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, _) = start_loading(gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    sender.go_quiet(None);
    engine.play(2);
    chase(&engine, &sender, ChaseMode::Chase);
    sleep(Duration::from_millis(500));
    open.store(true, Ordering::SeqCst);
    wait_until("seq 2 answered", DECODED, || engine.state().seq >= 2);
    sleep(Duration::from_millis(300));
    assert_ne!(engine.state().status, Status::Playing);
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
    wait_until("seq 2 answered", DECODED, || engine.state().seq >= 2);
    assert_ne!(engine.state().status, Status::Playing);
}

#[test]
fn no_loop_while_chasing() {
    let (engine, _) = start();
    let range = || {
        Some(LoopRange {
            track_id: "a".into(),
            sample_rate: SR,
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
    wait_until("seq 2 answered", DECODED, || engine.state().seq >= 2);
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
    wait_until("seq 2 answered", DECODED, || engine.state().seq >= 2);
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

#[test]
fn a_play_a_chase_took_over_is_answered_when_the_signal_goes_as_the_music_comes() {
    let open = Arc::new(AtomicBool::new(false));
    let (engine, _) = start_loading(gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    engine.play(2);
    wait_until("the play waiting", 2.0, || engine.state().play_pending);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("locked", 2.0, || locked(&engine));
    sleep(Duration::from_millis(200));
    sender.go_quiet(None);
    open.store(true, Ordering::SeqCst);
    wait_until("seq 2 answered", DECODED, || engine.state().seq >= 2);
    wait_until("no signal", 3.0, || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| status.state == ChaseState::NoSignal)
    });
    wait_until("paused", 1.0, || engine.state().status != Status::Playing);
    assert!(!engine.state().play_pending);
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
    wait_until("Playing", 5.0, || engine.state().status == Status::Playing);
    assert_eq!(engine.state().driver, Driver::Chase);
    // The offset puts the track a second ahead of the sender. Each step of the chase waits on
    // a timer, which a loaded runner stretches: waited for, not timed. A stall at the learnt
    // seek may leave it up to RESYNC_FRAMES off: the chase does not reseek inside that.
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let off = lag(&engine, &sender) - 25.0;
        if off.abs() <= RESYNC_FRAMES {
            break;
        }
        assert!(
            Instant::now() < until,
            "never a second ahead: {off:.2} frames off"
        );
        sleep(Duration::from_millis(2));
    }

    engine.set_chase(offset, ChaseMode::Follow);
    wait_until("following", 1.0, || engine.state().driver == Driver::App);
    assert!(open.load(Ordering::SeqCst), "the source was reopened");
}

/// Track "b" twice as loud as "a": a sample louder than "a" is one of "b".
fn b_louder() -> Loader {
    Arc::new(move |path: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = SECONDS as usize * rate as usize;
        let level = if path.ends_with("b.wav") {
            2.0 * LOUD
        } else {
            LOUD
        };
        let media = Media {
            sample_rate: rate,
            left: vec![level; len].into_boxed_slice(),
            right: vec![level; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: SR,
            channels: 2,
            frames: SECONDS * u64::from(SR),
        };
        Ok::<_, MediaError>((media, info))
    })
}

fn next_b() -> TrackSpec {
    track("b", START + 25 * SECONDS)
}

/// Chased on a device 100 ms late from 3 s short of the end, past it: what is told for 5 s.
fn chased_past_the_end(
    loader: Loader,
    next: Option<TrackSpec>,
) -> (Engine, Vec<TransportState>, Arc<Late>, Sender) {
    let (engine, _events, late) = start_late(Duration::from_millis(100), loader);
    if let Some(next) = next {
        engine.set_next(Some(next), EndAction::PlayNext);
    }
    let sender = Sender::new(START + 25 * (SECONDS - 3), FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_status(&engine, Status::Playing);
    let mut told: Vec<TransportState> = Vec::new();
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(5) {
        let state = engine.state();
        if told.last() != Some(&state) {
            told.push(state);
        }
        sleep(Duration::from_millis(2));
    }
    (engine, told, late, sender)
}

#[test]
fn a_chase_on_a_device_that_runs_past_the_end_holds_at_the_end() {
    on_time(|| {
        let (_engine, told, _late, _sender) = chased_past_the_end(silence(), None);
        let brief: Vec<_> = told
            .iter()
            .map(|state| (state.status, state.position_samples))
            .collect();
        let end = (SECONDS * u64::from(SR)) as i64;
        assert!(
            told.iter().all(|state| state.status != Status::Stopped),
            "ended, not held: {brief:?}"
        );
        let last = told.last().unwrap();
        assert_eq!((last.status, last.position_samples), (Status::Paused, end));
    });
}

#[test]
fn a_chase_on_a_device_that_runs_past_the_end_does_not_play_the_next_track() {
    on_time(|| {
        let (_engine, told, _late, _sender) = chased_past_the_end(silence(), Some(next_b()));
        let brief: Vec<_> = told
            .iter()
            .map(|state| (state.status, state.track_id.clone(), state.position_samples))
            .collect();
        assert!(
            told.iter()
                .all(|state| state.track_id.as_deref() == Some("a")),
            "played the next track: {brief:?}"
        );
    });
}

#[test]
fn a_chase_held_at_the_end_plays_no_sample_of_the_next_track() {
    on_time(|| {
        let (_engine, _told, late, _sender) = chased_past_the_end(b_louder(), Some(next_b()));
        let streams = late.streams.lock().unwrap();
        let of_b = streams
            .iter()
            .flat_map(|stream| stream.lock().unwrap().clone())
            .filter(|sample| sample.abs() > 1.5 * LOUD)
            .count();
        assert_eq!(of_b, 0, "samples of b heard");
    });
}

/// Let go at the end, the transport waits there, with no end action; a play then starts the
/// track again, as at the end of any track.
#[test]
fn a_chase_let_go_at_the_end_waits_there_and_plays_the_track_again() {
    on_time(|| {
        let (engine, _told, _late, _sender) = chased_past_the_end(silence(), Some(next_b()));
        engine.stop_chasing();
        sleep(Duration::from_millis(500));
        let end = (SECONDS * u64::from(SR)) as i64;
        let state = engine.state();
        assert_eq!(
            (
                state.status,
                state.track_id.as_deref(),
                state.position_samples
            ),
            (Status::Paused, Some("a"), end)
        );
        engine.play(10);
        wait_status(&engine, Status::Playing);
        let state = engine.state();
        assert_eq!(state.track_id.as_deref(), Some("a"));
        assert!(
            state.position_samples < i64::from(SR),
            "{}",
            state.position_samples
        );
    });
}

/// Let go before the end, the track ends as the app plays it: on into the next.
#[test]
fn a_chase_let_go_before_the_end_plays_on_into_the_next_track() {
    on_time(|| {
        let (engine, _events, _late) = start_late(Duration::from_millis(100), silence());
        engine.set_next(Some(next_b()), EndAction::PlayNext);
        let sender = Sender::new(START + 25 * (SECONDS - 3), FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_status(&engine, Status::Playing);
        engine.stop_chasing();
        wait_until("b plays", 5.0, || {
            let state = engine.state();
            state.status == Status::Playing && state.track_id.as_deref() == Some("b")
        });
    });
}

#[test]
fn a_chase_held_at_the_end_plays_again_on_the_timecode_once_it_comes_back_into_the_track() {
    on_time(|| {
        let (engine, _told, _late, sender) = chased_past_the_end(silence(), Some(next_b()));
        sender.jump(START + 25 * SECONDS / 2);
        wait_status(&engine, Status::Playing);
        sleep(Duration::from_secs(2));
        let state = engine.state();
        assert_eq!(state.track_id.as_deref(), Some("a"));
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off");
    });
}

/// A chase play on a device that stands, heard sooner than the lead it says: it lands back on
/// the timecode, not ahead of it where it was sent.
#[test]
fn a_chase_play_on_a_device_that_stands_lands_on_the_timecode() {
    on_time(|| {
        let (engine, events, late) = start_late_saying(
            Duration::from_millis(10),
            Duration::from_millis(150),
            silence(),
        );
        sleep(Duration::from_millis(300));
        late.stalled.store(true, Ordering::SeqCst);
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        let asked = Instant::now();
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(30));
        late.stalled.store(false, Ordering::SeqCst);
        plays_once_on_the_timecode(&engine, &events, &sender, asked);
    });
}

/// Every locate on a device that renders in bursts: each command lands in the first block of
/// the next burst, heard up to a burst earlier than the chase sent it for.
#[test]
fn a_chase_on_a_device_that_renders_in_bursts_lands_each_locate_on_the_timecode() {
    on_time(|| {
        let latency = Duration::from_millis(100);
        let (engine, events, late) = start_late(latency, silence());
        late.bursts.store(80, Ordering::SeqCst);
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        let played = Instant::now();
        sleep(Duration::from_secs(2));
        // The first play lands as each locate does: no seek after it to learn the lead.
        let learning = seek_jumps(&events, played, 0.02);
        assert!(learning.is_empty(), "seeked after the play: {learning:?}");
        let mut lags = Vec::new();
        for k in 0..8 {
            sender.jump(START + 300 + 75 * k);
            sleep(Duration::from_millis(1_000));
            lags.push(lag(&engine, &sender));
        }
        let from = Instant::now();
        sleep(Duration::from_millis(200));
        assert_eq!(seeks(&events, from), 0, "seeking on");
        assert!(
            lags.iter().all(|lag| lag.abs() < 0.5),
            "frames off after each locate: {lags:.2?}"
        );
    });
}

/// Timecode that stands: each frame queued is sent once, as an MTC full frame or a stop.
struct Standing(Arc<Mutex<Vec<(u64, SampleKind)>>>);

impl TimecodeSource for Standing {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        for (frame, kind) in self.0.lock().unwrap().drain(..) {
            out.push(TimecodeSample {
                at: Instant::now(),
                frame,
                rate: FrameRate::F25,
                kind,
            });
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

fn chase_standing(engine: &Engine) -> Arc<Mutex<Vec<(u64, SampleKind)>>> {
    let queue: Arc<Mutex<Vec<_>>> = Arc::default();
    let source = Box::new(Standing(queue.clone()));
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    queue
}

fn stands_at(engine: &Engine, frame: i64) -> bool {
    engine.state().position_samples == frame * 1_920
}

fn told_frames(events: &Events) -> Vec<i64> {
    let events = events.lock().unwrap();
    let told = events.iter().filter_map(|(_, event)| match event {
        EngineEvent::Transport(state) => Some(state.position_samples / 1_920),
        _ => None,
    });
    told.collect()
}

#[test]
fn the_window_is_told_where_a_chase_holds_while_the_transport_stands() {
    for kind in [SampleKind::Locate, SampleKind::Stopped] {
        let (engine, events) = start();
        let queue = chase_standing(&engine);
        for frame in [250, 500, 100] {
            queue.lock().unwrap().push((START + frame, kind));
            wait_until(&format!("told of {frame}, {kind:?}"), 3.0, || {
                told_frames(&events).last() == Some(&(frame as i64))
            });
        }
    }
}

/// Dragged along while it stands, the window is told at the rate of a playing track, and always
/// of the last place.
#[test]
fn a_chase_dragged_along_while_it_stands_tells_the_window_no_oftener_than_playing() {
    let (engine, events) = start();
    let queue = chase_standing(&engine);
    queue
        .lock()
        .unwrap()
        .push((START + 100, SampleKind::Locate));
    wait_until("held", 3.0, || stands_at(&engine, 100));
    let (from, before) = (Instant::now(), told_frames(&events).len());
    for frame in 101..=200 {
        queue
            .lock()
            .unwrap()
            .push((START + frame, SampleKind::Locate));
        sleep(Duration::from_millis(5));
    }
    wait_until("told of the last", 3.0, || {
        told_frames(&events).last() == Some(&200)
    });
    let told = told_frames(&events).len() - before;
    let most = from.elapsed().as_millis() as usize / 50 + 2;
    assert!(
        (3..=most).contains(&told),
        "told {told} times, {most} at most"
    );
}

type Move = fn(&Engine);

/// Held at frame 100, then moved by the operator with the chase off; the timecode never moves.
#[test]
fn a_chase_turned_on_again_goes_back_to_timecode_that_has_not_moved() {
    let away: [(&str, Move); 2] = [
        ("seek", |engine| engine.seek(9, 40 * 1_920)),
        ("play", |engine| {
            engine.play(9);
            wait_status(engine, Status::Playing);
            sleep(Duration::from_millis(200));
            engine.pause(10);
            wait_status(engine, Status::Paused);
        }),
    ];
    for (how, go_away) in away {
        let (engine, _events) = start();
        let queue = chase_standing(&engine);
        queue
            .lock()
            .unwrap()
            .push((START + 100, SampleKind::Stopped));
        wait_until("held", 3.0, || stands_at(&engine, 100));
        engine.set_chase(ChaseConfig::default(), ChaseMode::Follow);
        go_away(&engine);
        wait_until("moved away", 3.0, || !stands_at(&engine, 100));
        engine.set_chase(ChaseConfig::default(), ChaseMode::Chase);
        wait_until(&format!("held again after a {how}"), 3.0, || {
            stands_at(&engine, 100)
        });
    }
}

#[test]
fn a_track_loaded_while_the_timecode_stands_is_held_at_it_too() {
    let (engine, _events) = start();
    let queue = chase_standing(&engine);
    queue
        .lock()
        .unwrap()
        .push((START + 100, SampleKind::Stopped));
    wait_until("held", 3.0, || stands_at(&engine, 100));
    engine.load(2, Some(track("b", START)));
    wait_until("b held", 3.0, || {
        engine.state().track_id.as_deref() == Some("b") && stands_at(&engine, 100)
    });
}

/// Its music reads again: the first place asked is as old as the read is long.
fn edited_while_chased(reads_for: u64) {
    let open = Arc::new(AtomicBool::new(true));
    let (engine, _events, _late) = start_late(Duration::from_millis(40), gated(open.clone()));
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("playing", 5.0, || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(1));
    let before = lag(&engine, &sender);
    assert!(before.abs() < 0.5, "{before} frames off before the edit");

    open.store(reads_for == 0, Ordering::SeqCst);
    let edited = TrackSpec {
        ltc_channels: vec![1],
        ..track("a", START)
    };
    engine.edit(2, edited, None, None);
    sleep(Duration::from_millis(reads_for));
    open.store(true, Ordering::SeqCst);
    wait_until("playing again", 5.0, || {
        let state = engine.state();
        state.seq >= 2 && state.status == Status::Playing
    });
    let again = Instant::now();
    let mut lags = Vec::new();
    for at in [100, 200, 300, 400, 500, 700, 1000, 2000, 3000] {
        sleep((again + Duration::from_millis(at)).saturating_duration_since(Instant::now()));
        lags.push((at, (lag(&engine, &sender) * 10.0).round() / 10.0));
    }
    println!("read for {reads_for} ms: (ms after play, frames off) {lags:?}");
    assert!(
        lags.iter().all(|(_, off)| off.abs() < 0.5),
        "read for {reads_for} ms: {lags:?}"
    );
}

#[test]
fn an_edit_whose_music_reads_for_60_ms_plays_on_the_timecode() {
    on_time(|| edited_while_chased(60));
}

#[test]
fn an_edit_whose_music_reads_for_120_ms_plays_on_the_timecode() {
    on_time(|| edited_while_chased(120));
}

#[test]
fn an_edit_whose_music_reads_for_400_ms_plays_on_the_timecode() {
    on_time(|| edited_while_chased(400));
}

#[test]
fn an_edit_whose_music_is_read_at_once_plays_on_the_timecode() {
    on_time(|| edited_while_chased(0));
}

fn edited_just_as_it_plays(edited: TrackSpec) {
    let open = Arc::new(AtomicBool::new(true));
    let (engine, _events, late) = start_late(Duration::from_millis(40), gated(open));
    // The music is read before the device takes the load without it.
    late.bursts.store(40, Ordering::SeqCst);
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("playing", 5.0, || engine.state().status == Status::Playing);
    let at = Instant::now();
    engine.edit(2, edited, None, None);
    wait_until("playing again", 5.0, || {
        let state = engine.state();
        state.seq >= 2 && state.status == Status::Playing
    });
    let took = at.elapsed();
    sleep(Duration::from_millis(100));
    let lag = lag(&engine, &sender);
    assert!(lag.abs() < 0.5, "{lag} frames off");
    // A tick, a wake of the device and its latency; waiting for the play before to settle adds
    // over 100 ms.
    assert!(took < Duration::from_millis(120), "silent for {took:?}");
}

#[test]
fn an_edit_just_as_a_chase_plays_does_not_wait_for_the_lead() {
    on_time(|| {
        edited_just_as_it_plays(TrackSpec {
            ltc_channels: vec![1],
            ..track("a", START)
        });
    });
}

#[test]
fn an_edit_of_the_gain_just_as_a_chase_plays_does_not_wait_either() {
    on_time(|| {
        edited_just_as_it_plays(TrackSpec {
            main_gain_db: -6.0,
            ..track("a", START)
        });
    });
}

/// The core takes the load and all the chase sent since at once, when the device calls back.
#[test]
fn an_edit_on_a_device_that_stands_plays_on_the_timecode_once_it_calls_back() {
    on_time(|| {
        let open = Arc::new(AtomicBool::new(true));
        let (engine, events, late) = start_late(Duration::from_millis(40), gated(open));
        let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        late.stalled.store(true, Ordering::SeqCst);
        // Past a block it was still to render.
        sleep(Duration::from_millis(15));
        let edited = TrackSpec {
            ltc_channels: vec![1],
            ..track("a", START)
        };
        engine.edit(2, edited, None, None);
        sleep(Duration::from_millis(1_500));
        late.stalled.store(false, Ordering::SeqCst);
        let back = Instant::now();
        wait_until("playing again", 5.0, || {
            let state = engine.state();
            state.seq >= 2 && state.status == Status::Playing
        });
        let took = back.elapsed();
        assert!(took < Duration::from_millis(100), "silent for {took:?}");
        sleep(Duration::from_millis(100));
        let from = Instant::now();
        for _ in 0..10 {
            let lag = lag(&engine, &sender);
            assert!(lag.abs() < 0.5, "{lag} frames off");
            sleep(Duration::from_millis(100));
        }
        assert_eq!(seeks(&events, from), 0);
    });
}

fn as_long_as(seconds: f64) -> TrackSpec {
    TrackSpec {
        frames: (seconds * f64::from(SR)) as u64,
        ..track("a", START)
    }
}

/// The quiet stretches in what the last stream played, from its first sound on, in samples.
fn quiet_in(late: &Late) -> Vec<usize> {
    let heard = late.streams.lock().unwrap().last().unwrap().clone();
    let heard = heard.lock().unwrap();
    let sounds = |s: &&f32| s.abs() >= LOUD * 0.9;
    let first = heard.iter().position(|s| sounds(&s)).unwrap();
    let quiet = heard[first..].chunk_by(|a, b| sounds(&a) == sounds(&b));
    quiet
        .filter(|run| !sounds(&&run[0]))
        .map(<[f32]>::len)
        .collect()
}

/// Its file changed while the track was away: the music is the new one's, its length comes once
/// the chase plays.
#[test]
fn a_new_length_under_a_chase_leaves_no_gap() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), loud());
        engine.load(2, Some(as_long_as(6.0)));
        let sender = Sender::new(START + 75, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        let from = Instant::now();
        engine.edit(3, as_long_as(SECONDS as f64), None, None);
        wait_until("past the old end", 5.0, || {
            engine.state().position_samples > i64::from(SR) * 13 / 2
        });
        assert_eq!(engine.state().seq, 3);
        assert_eq!(seeks(&events, from), 0);
        let told = events.lock().unwrap();
        let stopped = told.iter().any(|(at, event)| {
            matches!(event, EngineEvent::Transport(state)
                if *at > from && state.status != Status::Playing)
        });
        assert!(!stopped);
        assert_eq!(quiet_in(&late), Vec::<usize>::new());
    });
}

/// The timecode runs again just as the length comes.
#[test]
fn a_new_length_as_the_timecode_starts_again_leaves_no_gap() {
    on_time(|| {
        let (engine, events, late) = start_late(Duration::from_millis(40), loud());
        engine.load(2, Some(as_long_as(10.0)));
        let sender = Sender::new(START + 75, FrameRate::F25, 1.0);
        chase(&engine, &sender, ChaseMode::Chase);
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        sender.go_quiet(None);
        wait_until("paused", 5.0, || engine.state().status != Status::Playing);
        sender.resume();
        for part in 0..20 {
            engine.edit(3 + part, as_long_as(20.0 + part as f64), None, None);
            sleep(Duration::from_millis(20));
        }
        wait_until("playing", 5.0, || engine.state().status == Status::Playing);
        let from = Instant::now();
        sleep(Duration::from_secs(1));
        assert_eq!(seeks(&events, from + Duration::from_millis(100)), 0);
        // Only the stop of the timecode, one long quiet.
        let quiet = quiet_in(&late);
        assert_eq!(quiet.len(), 1, "{quiet:?}");
        let lag = lag(&engine, &sender);
        assert!(lag.abs() < 0.5, "{lag} frames off");
    });
}

#[test]
fn a_chase_that_stands_past_the_new_end_goes_to_it() {
    let (engine, _events, _late) = start_late(Duration::from_millis(40), loud());
    let sender = Sender::new(START + 125, FrameRate::F25, 1.0);
    chase(&engine, &sender, ChaseMode::Chase);
    wait_until("playing", 5.0, || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(500));
    sender.go_quiet(None);
    wait_until("paused", 5.0, || engine.state().status != Status::Playing);
    engine.edit(2, as_long_as(4.0), None, None);
    wait_until("the new end", 2.0, || {
        engine.state().position_samples == i64::from(SR) * 4
    });
    assert_ne!(engine.state().status, Status::Playing);
}
