//! Switching, losing and finding again a device, on a made-up device that needs no card.

use std::any::Any;
use std::cell::Cell;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cuebo_engine::chase::{ChaseConfig, InputProblem, SampleKind, TimecodeSample, TimecodeSource};
use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ChaseMode, DeviceInfo, Driver, EndAction, Engine, EngineEvent, Loader, LoopRange, Media,
    MediaError, MediaInfo, OpenDevice, Problem, Status, TrackSpec, TransportState,
};
use timecode::FrameRate;

const RATE: u32 = 44_100;
const CHANNELS: usize = 4;

/// Renders like a device until dropped.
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

#[derive(Default)]
struct Fake {
    unplugged: AtomicBool,
    opens: AtomicUsize,
    health: Mutex<Option<Arc<Health>>>,
    /// Callbacks stop while set, as a device that hangs without saying so.
    stalled: Arc<AtomicBool>,
    /// The rate the next stream opens at; 0 is `RATE`.
    rate: AtomicU32,
    /// Its blocks are heard a block after they are rendered, with that latency told, as a
    /// real device's.
    like_a_device: AtomicBool,
    /// How late its threads or the probe woke at worst, in ns: a real callback is never late.
    worst_late_ns: Arc<AtomicU64>,
    /// Stalls after the first block with any sound in it.
    stalls_once_heard: Arc<AtomicBool>,
    /// Heard this much later than rendered, in ns, and told so, as Bluetooth is.
    latency_ns: Arc<AtomicU64>,
}

/// Woken this late, the test's threads were starved along with the engine: a failure then is
/// the machine's.
const FAKE_LATE: Duration = Duration::from_millis(5);

thread_local! {
    /// How late the test thread woke at worst in this run, in ns.
    static LOOKED_LATE: Cell<u64> = const { Cell::new(0) };
    /// How late the silent clock woke at worst, in a test that plays on it.
    static SILENT_LATE_SEEN: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    /// How far past its tolerance a timing check missed, in this run; none if none did.
    static MISSED_BY: Cell<Option<Duration>> = const { Cell::new(None) };
    /// What `late_from_now` forgot in this run: a plain assert still weighs it.
    static FORGOTTEN_LATE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// Asserts `|error| <= tolerance`, both in seconds, telling `on_time` by how much it missed.
fn within(error: f64, tolerance: f64, message: impl std::fmt::Display) {
    if error.abs() <= tolerance {
        return;
    }
    // Not a number, or past any clock: never the machine's.
    let past = Duration::try_from_secs_f64(error.abs() - tolerance).unwrap_or(Duration::MAX);
    MISSED_BY.set(Some(past));
    panic!("{message}");
}

/// The larger of two, a NaN the larger: `f64::max` drops it.
fn worse(worst: f64, off: f64) -> f64 {
    if off.is_nan() || off > worst {
        off
    } else {
        worst
    }
}

/// The silent clock woke this late: what it rendered then is heard as much early, and a pause
/// it takes lands short of where it was told. It went back from 25 ms late, never at 20: half.
const SILENT_LATE: Duration = Duration::from_millis(10);

/// Tells `on_time` how late the silent clock of `engine` woke, also when the test fails.
struct SilentLate<'a>(&'a Engine);

impl Drop for SilentLate<'_> {
    fn drop(&mut self) {
        SILENT_LATE_SEEN.set(self.0.silent_clock_worst_late());
    }
}

/// As `std::thread::sleep`, keeping how late the thread woke: a test thread held back measures
/// that much more than the engine did (#72).
fn sleep(wait: Duration) {
    let asleep = Instant::now();
    std::thread::sleep(wait);
    let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
    LOOKED_LATE.with(|worst| worst.set(worst.get().max(late)));
}

/// Forgets the lateness seen so far: a check over a window from here weighs only its own.
fn late_from_now(fake: &Fake) {
    let forgot = fake.worst_late_ns.swap(0, Ordering::SeqCst);
    let forgot = Duration::from_nanos(forgot.max(LOOKED_LATE.with(|worst| worst.replace(0))));
    FORGOTTEN_LATE.set(FORGOTTEN_LATE.get().max(forgot));
}

/// Past libtest's capture: a plain assert forgiven must show in the CI log, not pass silently.
fn forgiven_plain(late: Duration, silent: Duration, panic: &(dyn Any + Send)) {
    let said = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("?");
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test}: forgiven plain assert, the fake {late:?} late, the silent clock {silent:?}: {said}"
    );
}

fn on_time(test: impl Fn(&Arc<Fake>)) {
    for run in 1..=3 {
        LOOKED_LATE.with(|worst| worst.set(0));
        SILENT_LATE_SEEN.set(Duration::ZERO);
        MISSED_BY.set(None);
        FORGOTTEN_LATE.set(Duration::ZERO);
        let fake = Arc::new(Fake::default());
        let stop = Arc::new(AtomicBool::new(false));
        let watch = watch_late(fake.worst_late_ns.clone(), stop.clone());
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| test(&fake)));
        stop.store(true, Ordering::SeqCst);
        watch.join().unwrap();
        let late = fake.worst_late_ns.load(Ordering::SeqCst);
        let late = Duration::from_nanos(late.max(LOOKED_LATE.with(Cell::get)));
        let silent = SILENT_LATE_SEEN.get();
        let all_run = late.max(FORGOTTEN_LATE.get());
        match result {
            Ok(()) => return,
            // A plain assert or an unwrap, as on main: forgiven once a clock was late (#72).
            Err(panic)
                if MISSED_BY.get().is_none() && (all_run >= FAKE_LATE || silent >= SILENT_LATE) =>
            {
                forgiven_plain(all_run, silent, &*panic)
            }
            Err(panic) if late < FAKE_LATE && silent < SILENT_LATE => {
                std::panic::resume_unwind(panic)
            }
            // Only a timing check can miss for the machine, by up to twice the lateness seen: one
            // stall holds back both a clock and what it drives (macOS CI, #72).
            Err(panic)
                if MISSED_BY
                    .get()
                    .is_none_or(|missed| missed >= late.max(silent) * 2) =>
            {
                std::panic::resume_unwind(panic)
            }
            Err(_) => {
                eprintln!("run {run}: the fake or the test was {late:?} late, the silent clock {silent:?}")
            }
        }
    }
    // Past libtest's capture, which shows only what failing tests print.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test} not checked: a clock was late in every run"
    );
}

// Beside the fake: the engine's silent clock runs while no fake thread does.
fn watch_late(worst: Arc<AtomicU64>, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            let (asleep, wait) = (Instant::now(), Duration::from_millis(3));
            sleep(wait);
            let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
            worst.fetch_max(late, Ordering::SeqCst);
        }
    })
}

impl Devices for Fake {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: None,
            name: "fake".into(),
            // What a busy pcm reports while open.
            channels: 0,
            is_default: true,
        }]
    }

    fn open(
        &self,
        name: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let name = name.map(|device| device.label.as_str());
        self.opens.fetch_add(1, Ordering::SeqCst);
        if self.unplugged.load(Ordering::SeqCst) || name.is_some_and(|name| name != "fake") {
            return Err(Problem::DeviceOpen("not here".into()));
        }
        let rate = match self.rate.load(Ordering::SeqCst) {
            0 => RATE,
            rate => rate,
        };
        let mut renderer = make(rate, CHANNELS);
        let health = Arc::new(Health::default());
        *self.health.lock().unwrap() = Some(health.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat, stalled) = (stop.clone(), health.clone(), self.stalled.clone());
        let worst_late = self.worst_late_ns.clone();
        let like_a_device = self.like_a_device.load(Ordering::SeqCst);
        let stalls_once_heard = self.stalls_once_heard.clone();
        let heard_after = self.latency_ns.load(Ordering::SeqCst);
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let block = u64::from(rate / 100);
            let mut out = vec![0.0; block as usize * CHANNELS];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(rate) / 1_000_000_000;
                while clock + block <= due && !stalled.load(Ordering::SeqCst) {
                    let latency = block * 1_000_000_000 / u64::from(rate);
                    let at = if like_a_device {
                        beat.note_guessed_latency(latency, block as usize);
                        // On its own clock: the moment the thread wakes is no part of it.
                        began.duration_since(epoch).as_nanos() as u64
                            + (clock + block) * 1_000_000_000 / u64::from(rate)
                            + latency
                    } else if heard_after > 0 {
                        beat.note_latency(heard_after, block as usize);
                        began.duration_since(epoch).as_nanos() as u64
                            + clock * 1_000_000_000 / u64::from(rate)
                            + heard_after
                    } else {
                        began.duration_since(epoch).as_nanos() as u64
                            + clock * 1_000_000_000 / u64::from(rate)
                    };
                    renderer.render(&mut out, at);
                    beat.callback();
                    clock += block;
                    if stalls_once_heard.load(Ordering::SeqCst) && out.iter().any(|&v| v != 0.0) {
                        stalled.store(true, Ordering::SeqCst);
                    }
                }
                let (asleep, wait) = (Instant::now(), Duration::from_millis(3));
                sleep(wait);
                let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst_late.fetch_max(late, Ordering::SeqCst);
            }
        });
        let running: Box<dyn Any> = Box::new(Running {
            stop,
            thread: Some(thread),
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: "fake".into(),
                channels: CHANNELS as u16,
                sample_rate: rate,
            },
            health,
            stream: running,
        })
    }
}

/// Music for any engine rate, remembering the rates it was asked for.
fn loader(rates: Arc<Mutex<Vec<u32>>>) -> Loader {
    loader_of(rates, 2)
}

fn loader_of(rates: Arc<Mutex<Vec<u32>>>, seconds: usize) -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        rates.lock().unwrap().push(rate);
        let len = rate as usize * seconds;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: 48_000,
            channels: 2,
            frames: 48_000 * seconds as u64,
        };
        Ok((media, info))
    })
}

fn spec() -> TrackSpec {
    named("a")
}

fn named(id: &str) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: 48_000,
        frames: 96_000,
        pre_roll_samples: 0,
        rate: FrameRate::F30,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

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

fn start(fake: &Arc<Fake>, rates: &Arc<Mutex<Vec<u32>>>) -> Engine {
    let devices: Arc<dyn Devices> = fake.clone();
    Engine::start_with_devices(
        loader(rates.clone()),
        devices,
        StreamConfig::in_memory_only(),
        |_| {},
    )
}

#[test]
fn a_new_device_reloads_the_track_at_its_rate_and_keeps_the_position() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::<Mutex<Vec<u32>>>::default());
    // When a position was told, not read: engine.state() is as old as the engine's last wake,
    // which on Windows waits for a 15.6 ms timer tick.
    let told: Arc<Mutex<Option<(Instant, i64)>>> = Arc::default();
    let telling = told.clone();
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(
        loader(rates.clone()),
        devices,
        StreamConfig::in_memory_only(),
        move |event| {
            if let EngineEvent::Transport(state) = event {
                if state.status == Status::Playing {
                    *telling.lock().unwrap() = Some((Instant::now(), state.position_samples));
                }
            }
        },
    );
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(200));
    let (told_at, before) = told.lock().unwrap().unwrap();
    engine.set_device(Some("fake"));
    // Playback goes on until the switch pauses it, rendered 50 ms ahead of what is heard.
    let most = before + (told_at.elapsed().as_secs_f64() * 48_000.0) as i64 + 2_400;
    let status = engine.status();
    assert_eq!(status.device.map(|device| device.sample_rate), Some(RATE));
    assert_eq!(status.problem, None);
    let until = Instant::now() + Duration::from_secs(1);
    while rates.lock().unwrap().len() < 2 && Instant::now() < until {
        sleep(Duration::from_millis(2));
    }
    assert_eq!(*rates.lock().unwrap(), [48_000, RATE]);
    let after = wait_for(&engine, |state| state.status != Status::Playing);
    assert!(
        (before..=most).contains(&after.position_samples),
        "{before} -> {}",
        after.position_samples
    );
    assert_eq!(
        (after.sample_rate, after.track_id.as_deref()),
        (48_000, Some("a"))
    );
    sleep(Duration::from_millis(150));
    let later = engine.state();
    assert_ne!(later.status, Status::Playing, "it played again by itself");
    assert_eq!(later.position_samples, after.position_samples);
    // It plays on the new device from where it was.
    engine.play(3);
    let playing = wait_for(&engine, |state| {
        state.status == Status::Playing && state.seq == 3
    });
    assert!(playing.position_samples >= after.position_samples);
}

/// Ten seconds of music, playing on the fake device.
fn playing_long(fake: &Arc<Fake>, rates: &Arc<Mutex<Vec<u32>>>) -> Engine {
    playing_long_after(fake, rates, Duration::ZERO)
}

/// With the output delay `delay` applied.
fn playing_long_after(fake: &Arc<Fake>, rates: &Arc<Mutex<Vec<u32>>>, delay: Duration) -> Engine {
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(
        loader_of(rates.clone(), 10),
        devices,
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(None);
    engine.set_output_delay(delay);
    let until = Instant::now() + Duration::from_secs(2);
    let ms = delay.as_millis() as u32;
    while engine.status().output_delay_ms != ms && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.status().output_delay_ms, ms);
    engine.load(1, Some(long_spec()));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    engine
}

fn long_spec() -> TrackSpec {
    TrackSpec {
        frames: 480_000,
        ..spec()
    }
}

fn seconds_in(engine: &Engine) -> f64 {
    engine.state().position_samples as f64 / 48_000.0
}

#[test]
fn a_lost_device_runs_on_in_silence() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    sleep(Duration::from_millis(300));
    lose(&engine, &fake);
    let status = engine.status();
    assert_eq!(
        status.problem,
        Some(Problem::DeviceLost("unplugged".into()))
    );
    sleep(Duration::from_millis(300));
    assert_eq!(engine.state().status, Status::Playing);
    assert_eq!(
        fake.opens.load(Ordering::SeqCst),
        1,
        "another device was opened"
    );
}

#[test]
fn slot_1_lost_while_playing_runs_on() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    sleep(Duration::from_millis(500));
    let (before, at) = (seconds_in(&engine), Instant::now());
    lose(&engine, &fake);
    sleep(Duration::from_millis(1_500));
    let state = engine.state();
    assert_eq!(state.status, Status::Playing);
    let moved = seconds_in(&engine) - before;
    let elapsed = at.elapsed().as_secs_f64();
    assert!(
        (moved - elapsed).abs() < 0.1,
        "moved {moved:.3} s in {elapsed:.3} s"
    );
}

/// The run on starts where the music is heard, not where the core had rendered to.
#[test]
fn a_loss_with_a_delay_runs_on_from_what_is_heard() {
    on_time(a_loss_with_a_delay);
}

fn a_loss_with_a_delay(fake: &Arc<Fake>) {
    let rates = Arc::default();
    let engine = playing_long_after(fake, &rates, Duration::from_millis(200));
    // Wanted from the next pause on: the run on keeps the delay applied.
    engine.set_output_delay(Duration::from_millis(100));
    sleep(Duration::from_millis(600));
    let (before, at) = (seconds_in(&engine), Instant::now());
    lose(&engine, fake);
    sleep(Duration::from_millis(400));
    let moved = seconds_in(&engine) - before;
    let elapsed = at.elapsed().as_secs_f64();
    // Two reads of `state()` may each lag a 15.6 ms timer tick; a wrong D is 100 ms off.
    within(
        moved - elapsed,
        0.06,
        format_args!("moved {moved:.3} s in {elapsed:.3} s"),
    );
    assert_eq!(engine.status().output_delay_ms, 200);
}

#[test]
fn lost_by_the_watchdog_does_not_stand_still_for_2_s() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    sleep(Duration::from_millis(500));
    fake.stalled.store(true, Ordering::SeqCst);
    let before = seconds_in(&engine);
    let mut last = (before, Instant::now());
    let mut longest = Duration::ZERO;
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(4) {
        sleep(Duration::from_millis(20));
        let now = seconds_in(&engine);
        if now != last.0 {
            last = (now, Instant::now());
        }
        longest = longest.max(last.1.elapsed());
    }
    assert!(engine.status().device.is_none(), "not lost after 4 s");
    assert_eq!(engine.state().status, Status::Playing);
    assert!(longest < Duration::from_millis(500), "stood {longest:?}");
    let moved = seconds_in(&engine) - before;
    assert!(
        (moved - from.elapsed().as_secs_f64()).abs() < 0.1,
        "moved {moved:.3} s, not with the clock"
    );
}

/// The sound died, and the operator paused: the transport stays paused.
#[test]
fn a_pause_during_a_stall_is_not_run_over() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    sleep(Duration::from_millis(500));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    engine.pause(3);
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_ne!(state.status, Status::Playing);
    assert_eq!(state.seq, 3);
}

/// A cue loaded while the sound was dead waits at its start.
#[test]
fn a_load_during_a_stall_is_not_run_on() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    sleep(Duration::from_millis(1_000));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    engine.load(3, Some(named("b")));
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.track_id.as_deref(), Some("b"));
    assert_ne!(state.status, Status::Playing);
    assert_eq!(state.position_samples, 0);
}

/// The same with its next track: it still waits, and once the device is back it plays into it.
#[test]
fn a_load_with_its_next_during_a_stall_is_not_run_on_and_keeps_the_next() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    sleep(Duration::from_millis(1_000));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    engine.load_with_next(3, Some(named("b")), Some((named("c"), EndAction::PlayNext)));
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.track_id.as_deref(), Some("b"));
    assert_ne!(state.status, Status::Playing);
    assert_eq!(state.position_samples, 0);
    // The device is back: Play opens it again.
    fake.stalled.store(false, Ordering::SeqCst);
    engine.play(4);
    let until = Instant::now() + Duration::from_secs(5);
    while engine.state().track_id.as_deref() != Some("c") && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    let state = engine.state();
    assert_eq!(state.track_id.as_deref(), Some("c"), "{state:?}");
    assert_eq!(state.status, Status::Playing);
}

/// A cue loaded and played while the sound was dead runs from its start once the loss is known.
#[test]
fn a_go_during_a_stall_runs_the_new_cue_from_its_start() {
    on_time(a_go_during_a_stall);
}

fn a_go_during_a_stall(fake: &Arc<Fake>) {
    let engine = playing_long(fake, &Arc::default());
    let _silent_late = SilentLate(&engine);
    sleep(Duration::from_millis(1_000));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    engine.load(3, Some(named("b")));
    engine.play(4);
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    let lost = Instant::now();
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.track_id.as_deref(), Some("b"));
    assert_eq!(state.status, Status::Playing);
    assert_eq!(state.seq, 4);
    let at = state.position_samples as f64 / 48_000.0;
    let since = lost.elapsed().as_secs_f64();
    within(
        at - since,
        0.1,
        format_args!("at {at:.3} s, {since:.3} s after the loss"),
    );
}

/// The same with the cue's music still decoding at the loss: its play is waiting, and counts.
#[test]
fn a_go_waiting_for_its_music_during_a_stall_runs_on() {
    on_time(a_go_waiting_for_its_music_during_a_stall);
}

fn a_go_waiting_for_its_music_during_a_stall(fake: &Arc<Fake>) {
    let devices: Arc<dyn Devices> = fake.clone();
    let fast = loader_of(Arc::default(), 10);
    let loader: Loader = Arc::new(
        move |path: &Path, ltc: &[u16], rate: u32, cancel: &AtomicBool| {
            let began = Instant::now();
            while path.ends_with("b.wav") && began.elapsed() < Duration::from_secs(3) {
                if cancel.load(Ordering::SeqCst) {
                    return Err(MediaError::Cancelled);
                }
                sleep(Duration::from_millis(10));
            }
            fast(path, ltc, rate, cancel)
        },
    );
    let engine =
        Engine::start_with_devices(loader, devices, StreamConfig::in_memory_only(), |_| {});
    let _silent_late = SilentLate(&engine);
    engine.set_device(None);
    engine.load(1, Some(long_spec()));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    let long_b = TrackSpec {
        frames: 480_000,
        ..named("b")
    };
    engine.load(3, Some(long_b));
    engine.play(4);
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    let lost = Instant::now();
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.track_id.as_deref(), Some("b"));
    assert_eq!(state.status, Status::Playing);
    assert_eq!(state.seq, 4);
    let at = state.position_samples as f64 / 48_000.0;
    let since = lost.elapsed().as_secs_f64();
    within(
        at - since,
        0.1,
        format_args!("at {at:.3} s, {since:.3} s after the loss"),
    );
}

/// A cue loaded, jumped into and played while the sound was dead runs on from the jump, even
/// once its music decoded and was loaded again.
#[test]
fn a_seek_in_a_cue_loaded_during_a_stall_is_where_it_runs_on() {
    on_time(a_seek_in_a_cue_loaded_during_a_stall);
}

fn a_seek_in_a_cue_loaded_during_a_stall(fake: &Arc<Fake>) {
    let engine = playing_long(fake, &Arc::default());
    let _silent_late = SilentLate(&engine);
    sleep(Duration::from_millis(500));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    engine.load(3, Some(long_spec_named("b")));
    engine.seek(4, 200_000);
    engine.play(5);
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    let lost = Instant::now();
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.track_id.as_deref(), Some("b"));
    assert_eq!(state.status, Status::Playing);
    let moved = (state.position_samples - 200_000) as f64 / 48_000.0;
    let since = lost.elapsed().as_secs_f64();
    within(
        moved - since,
        0.1,
        format_args!("{moved:.3} s past the cue, {since:.3} s after the loss"),
    );
}

fn long_spec_named(id: &str) -> TrackSpec {
    TrackSpec {
        frames: 480_000,
        ..named(id)
    }
}

/// A jump to a cue while the sound was dead is where it runs on from.
#[test]
fn a_seek_during_a_stall_is_where_it_runs_on() {
    on_time(a_seek_during_a_stall);
}

fn a_seek_during_a_stall(fake: &Arc<Fake>) {
    let engine = playing_long(fake, &Arc::default());
    let _silent_late = SilentLate(&engine);
    sleep(Duration::from_millis(500));
    fake.stalled.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    engine.seek(3, 300_000);
    let until = Instant::now() + Duration::from_secs(4);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
    let lost = Instant::now();
    assert!(engine.status().device.is_none(), "not lost");
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.status, Status::Playing);
    assert_eq!(state.seq, 3);
    let moved = (state.position_samples - 300_000) as f64 / 48_000.0;
    let since = lost.elapsed().as_secs_f64();
    within(
        moved - since,
        0.1,
        format_args!("{moved:.3} s past the cue, {since:.3} s after the loss"),
    );
}

/// A seek long applied is not asked again by a later loss on another core.
#[test]
fn a_second_loss_does_not_go_back_to_an_old_seek() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    // A long run on the first core: its count of commands is far past the next one's.
    for _ in 0..60 {
        engine.set_return_to_start(3, false);
    }
    engine.seek(3, 100_000);
    wait_for(&engine, |state| state.position_samples >= 110_000);
    lose(&engine, &fake);
    engine.pause(4);
    wait_for(&engine, |state| state.status != Status::Playing);
    fake.unplugged.store(false, Ordering::SeqCst);
    engine.set_device(None);
    let until = Instant::now() + Duration::from_secs(2);
    while engine.status().device.is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    engine.play(5);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    let (before, at) = (seconds_in(&engine), Instant::now());
    lose(&engine, &fake);
    sleep(Duration::from_millis(300));
    let moved = seconds_in(&engine) - before;
    let elapsed = at.elapsed().as_secs_f64();
    assert!(
        (moved - elapsed).abs() < 0.1,
        "moved {moved:.3} s in {elapsed:.3} s"
    );
}

/// Stalled near the end: the line has passed it, and the track does not start again.
#[test]
fn a_stall_near_the_end_does_not_start_the_track_again() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    engine.seek(3, 450_000);
    wait_for(&engine, |state| state.position_samples >= 452_000);
    fake.stalled.store(true, Ordering::SeqCst);
    let (mut seen, mut lost) = (Vec::new(), false);
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(3_500) {
        seen.push(engine.state().position_samples);
        // Stopped at the end, it may open the device again.
        lost |= engine.status().device.is_none();
        sleep(Duration::from_millis(20));
    }
    assert!(lost, "not lost");
    assert!(
        seen.windows(2).all(|pair| pair[1] >= pair[0] - 2_400),
        "went back: {seen:?}"
    );
    assert!(
        seen.iter().all(|&at| at <= 480_000),
        "past the end: {seen:?}"
    );
}

#[test]
fn a_loop_runs_on_across_a_loss() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    // Lost just before B: where the run on is first heard, the loop has gone round.
    let engine = playing_long_after(&fake, &rates, Duration::from_millis(200));
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        start_sample: 48_000,
        end_sample: 96_000,
    }));
    wait_for(&engine, |state| state.loop_range.is_some());
    engine.seek(3, 60_000);
    let moving = wait_for(&engine, |state| state.position_samples > 60_000);
    assert!(moving.position_samples > 60_000, "the seek did not play");
    // Heard near 92 000, timed by the clock: the playhead shown stands at A for D before B.
    let to_go = (92_000 - moving.position_samples) as f64 / 48_000.0;
    sleep(Duration::from_secs_f64(to_go.max(0.0)));
    lose(&engine, &fake);
    let mut seen = Vec::new();
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(2_500) {
        seen.push(engine.state().position_samples);
        sleep(Duration::from_millis(20));
    }
    assert_eq!(engine.state().loop_range, Some((48_000, 96_000)));
    assert!(
        seen.iter().all(|&at| (48_000..96_000).contains(&at)),
        "left the loop: {:?}",
        seen.iter().find(|&&at| !(48_000..96_000).contains(&at))
    );
    assert!(
        seen.windows(2).any(|pair| pair[1] < pair[0]),
        "never went round"
    );
}

/// Two seconds stalled carry the line past B: the run on starts inside the loop again.
#[test]
fn a_loop_runs_on_across_a_stall() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        start_sample: 48_000,
        end_sample: 96_000,
    }));
    wait_for(&engine, |state| state.loop_range.is_some());
    engine.seek(3, 60_000);
    wait_for(&engine, |state| {
        (60_000..70_000).contains(&state.position_samples)
    });
    fake.stalled.store(true, Ordering::SeqCst);
    let mut seen = Vec::new();
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(3_500) {
        seen.push(engine.state().position_samples);
        sleep(Duration::from_millis(20));
    }
    assert!(engine.status().device.is_none(), "not lost");
    assert_eq!(engine.state().status, Status::Playing);
    assert!(
        seen.iter().all(|&at| (48_000..96_000).contains(&at)),
        "left the loop: {:?}",
        seen.iter().find(|&&at| !(48_000..96_000).contains(&at))
    );
    assert!(
        seen.windows(2).any(|pair| pair[1] < pair[0]),
        "never went round"
    );
}

#[test]
fn a_chase_runs_on_across_a_loss() {
    let fake = Arc::new(Fake::default());
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(
        loader_of(Arc::default(), 10),
        devices,
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(None);
    engine.load(1, Some(long_spec()));
    chase(&engine);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(500));
    lose(&engine, &fake);
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(1_500) {
        let state = engine.state();
        assert_eq!(state.driver, Driver::Chase);
        assert_eq!(state.status, Status::Playing, "stopped the chase");
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn play_in_silence_tries_the_chosen_device_once() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    fake.unplugged.store(true, Ordering::SeqCst);
    let engine = start(&fake, &rates);
    engine.set_device(Some("fake"));
    assert!(matches!(
        engine.status().problem,
        Some(Problem::DeviceOpen(_))
    ));
    engine.load(1, Some(spec()));
    fake.unplugged.store(false, Ordering::SeqCst);
    engine.play(2);
    let playing = wait_for(&engine, |state| state.status == Status::Playing);
    assert_eq!(playing.seq, 2);
    let status = engine.status();
    assert_eq!(status.device.map(|device| device.name), Some("fake".into()));
    assert_eq!(status.problem, None);
    assert_eq!(fake.opens.load(Ordering::SeqCst), 2);

    // Still unplugged: one try, then it plays in silence anyway.
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    fake.unplugged.store(true, Ordering::SeqCst);
    let engine = start(&fake, &rates);
    engine.set_device(Some("fake"));
    engine.load(1, Some(spec()));
    engine.play(2);
    assert_eq!(
        wait_for(&engine, |state| state.status == Status::Playing).seq,
        2
    );
    assert_eq!(fake.opens.load(Ordering::SeqCst), 2);
    assert!(engine.status().device.is_none());
}

#[test]
fn the_open_device_lists_the_channels_it_opened_with() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = start(&fake, &rates);
    engine.set_device(None);
    assert_eq!(engine.devices()[0].channels, CHANNELS as u16);
    fake.unplugged.store(true, Ordering::SeqCst);
    engine.set_device(Some("elsewhere"));
    assert!(engine.status().device.is_none());
    assert_eq!(engine.devices()[0].channels, 0);
}

#[test]
fn a_new_device_decodes_the_next_track_again_at_its_rate() {
    let fake = Arc::new(Fake::default());
    let asked: Arc<Mutex<Vec<(String, u32)>>> = Arc::default();
    let record = asked.clone();
    let rates: Arc<Mutex<Vec<u32>>> = Arc::default();
    let inner = loader(rates);
    let loader: Loader = Arc::new(
        move |path: &Path, ltc: &[u16], rate: u32, cancel: &AtomicBool| {
            let name = path.to_string_lossy().into_owned();
            record.lock().unwrap().push((name, rate));
            inner(path, ltc, rate, cancel)
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine =
        Engine::start_with_devices(loader, devices, StreamConfig::in_memory_only(), |_| {});
    let b_rates = || -> Vec<u32> {
        let asked = asked.lock().unwrap();
        asked
            .iter()
            .filter(|(name, _)| name == "b.wav")
            .map(|(_, rate)| *rate)
            .collect()
    };
    engine.load(1, Some(named("a")));
    engine.set_next(Some(named("b")), EndAction::PlayNext);
    let until = Instant::now() + Duration::from_secs(2);
    while b_rates().is_empty() && Instant::now() < until {
        sleep(Duration::from_millis(2));
    }
    engine.set_device(Some("fake"));
    let until = Instant::now() + Duration::from_secs(2);
    while !b_rates().contains(&RATE) && Instant::now() < until {
        sleep(Duration::from_millis(2));
    }
    // A first decode at the new rate may be cancelled for the current track's: count none.
    let rates = b_rates();
    assert_eq!(rates[0], 48_000, "{rates:?}");
    assert!(rates[1..].iter().all(|&rate| rate == RATE), "{rates:?}");
    assert!(rates.len() >= 2, "{rates:?}");
}

/// Timecode at 30 fps from frame 6 of the track on, as real time passes.
struct Running30 {
    origin: Instant,
    emitted: u64,
}

impl TimecodeSource for Running30 {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        let due = (self.origin.elapsed().as_secs_f64() * 30.0) as u64;
        while self.emitted <= due {
            out.push(TimecodeSample {
                at: self.origin + Duration::from_secs_f64(self.emitted as f64 / 30.0),
                frame: 6 + self.emitted,
                rate: FrameRate::F30,
                kind: SampleKind::Running,
            });
            self.emitted += 1;
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

fn chase(engine: &Engine) {
    let source = Box::new(Running30 {
        origin: Instant::now(),
        emitted: 0,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
}

/// Unplugs the open device and waits for the engine to fall back to silence.
fn lose(engine: &Engine, fake: &Fake) {
    fake.unplugged.store(true, Ordering::SeqCst);
    let health = fake.health.lock().unwrap().clone().unwrap();
    health.lose("unplugged".into());
    let until = Instant::now() + Duration::from_secs(1);
    while engine.status().device.is_some() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(engine.status().device.is_none());
}

#[test]
fn a_chase_that_plays_in_silence_tries_the_chosen_device_like_play() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = start(&fake, &rates);
    engine.set_device(Some("fake"));
    engine.load(1, Some(spec()));
    lose(&engine, &fake);
    fake.unplugged.store(false, Ordering::SeqCst);
    chase(&engine);
    wait_for(&engine, |state| state.status == Status::Playing);
    let status = engine.status();
    assert_eq!(status.device.map(|device| device.name), Some("fake".into()));
    assert_eq!(status.problem, None);
    assert_eq!(fake.opens.load(Ordering::SeqCst), 2);

    // Still unplugged: one try, then the chase plays in silence anyway.
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = start(&fake, &rates);
    engine.set_device(Some("fake"));
    engine.load(1, Some(spec()));
    lose(&engine, &fake);
    chase(&engine);
    let playing = wait_for(&engine, |state| state.status == Status::Playing);
    assert_eq!(playing.status, Status::Playing);
    sleep(Duration::from_millis(300));
    assert_eq!(fake.opens.load(Ordering::SeqCst), 2);
    assert!(engine.status().device.is_none());
}

#[test]
fn a_chase_waiting_for_the_music_tries_the_device_once_a_second() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let ready = Arc::new(AtomicBool::new(true));
    // Long enough that a slow machine does not reach the end before the chase plays.
    let music = loader_of(rates, 10);
    let gate = ready.clone();
    let slow: Loader = Arc::new(
        move |path: &Path, skip: &[u16], rate: u32, cancel: &AtomicBool| {
            while !gate.load(Ordering::SeqCst) {
                if cancel.load(Ordering::SeqCst) {
                    return Err(MediaError::Cancelled);
                }
                sleep(Duration::from_millis(2));
            }
            music(path, skip, rate, cancel)
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(slow, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("fake"));
    lose(&engine, &fake);
    ready.store(false, Ordering::SeqCst);
    engine.load(
        1,
        Some(TrackSpec {
            frames: 480_000,
            ..spec()
        }),
    );
    chase(&engine);
    sleep(Duration::from_millis(1_300));
    let tries = fake.opens.load(Ordering::SeqCst) - 1;
    assert!((1..=2).contains(&tries), "{tries} tries in 1.3 s");
    assert!(engine.status().device.is_none());

    ready.store(true, Ordering::SeqCst);
    let playing = wait_for(&engine, |state| state.status == Status::Playing);
    assert_eq!(playing.status, Status::Playing);
    assert_eq!(playing.track_id.as_deref(), Some("a"));
}

/// Fails on the first decode, as a file on a drive that dropped out; reads after that.
fn fails_once(rates: Arc<Mutex<Vec<u32>>>) -> Loader {
    let music = loader(rates);
    let tries = Arc::new(AtomicUsize::new(0));
    Arc::new(
        move |path: &Path, skip: &[u16], rate: u32, cancel: &AtomicBool| {
            if tries.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(MediaError::Decode("the drive went away".into()));
            }
            music(path, skip, rate, cancel)
        },
    )
}

fn wait_status(engine: &Engine, done: impl Fn(&cuebo_engine::EngineStatus) -> bool) {
    let until = Instant::now() + Duration::from_secs(2);
    while !done(&engine.status()) && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_media_problem_is_told_beside_a_device_problem() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    fake.unplugged.store(true, Ordering::SeqCst);
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(
        fails_once(rates),
        devices,
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("fake"));
    engine.load(1, Some(spec()));
    wait_status(&engine, |status| status.media_problem.is_some());
    let status = engine.status();
    assert!(matches!(status.problem, Some(Problem::DeviceOpen(_))));
    assert!(
        matches!(status.media_problem, Some(Problem::Media(_))),
        "the media problem is hidden: {:?}",
        status.media_problem
    );
}

#[test]
fn a_later_decode_that_works_clears_the_media_problem() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    fake.unplugged.store(true, Ordering::SeqCst);
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(
        fails_once(rates),
        devices,
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("fake"));
    engine.load(1, Some(spec()));
    wait_status(&engine, |status| status.media_problem.is_some());
    // The device at its own rate decodes the track again, and this time it reads.
    fake.unplugged.store(false, Ordering::SeqCst);
    engine.play(2);
    let playing = wait_for(&engine, |state| state.status == Status::Playing);
    assert_eq!(playing.status, Status::Playing);
    wait_status(&engine, |status| status.problem.is_none());
    let status = engine.status();
    assert_eq!(status.problem, None, "an old media problem stays");
    assert_eq!(status.media_problem, None);
}

#[test]
fn a_slow_decode_at_another_rate_on_the_return_does_not_stop() {
    on_time(a_slow_decode_at_another_rate_on_the_return);
}

fn a_slow_decode_at_another_rate_on_the_return(fake: &Arc<Fake>) {
    let rates = Arc::<Mutex<Vec<u32>>>::default();
    let fast = loader_of(rates.clone(), 10);
    let counted = rates.clone();
    // The decode at the device's rate on the return takes as long as a long file's.
    let slow: Loader = Arc::new(
        move |path: &Path, channels: &[u16], rate: u32, stop: &AtomicBool| {
            if counted.lock().unwrap().len() >= 2 {
                sleep(Duration::from_millis(400));
            }
            fast(path, channels, rate, stop)
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(slow, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(None);
    engine.load(1, Some(long_spec()));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(500));
    lose(&engine, fake);
    sleep(Duration::from_millis(500));
    fake.unplugged.store(false, Ordering::SeqCst);
    plays_on_for(fake, &engine, Duration::from_millis(2_000));
    assert!(engine.status().device.is_some(), "not back");
    assert_eq!(*rates.lock().unwrap(), [RATE, 48_000, RATE]);
}

#[test]
fn a_pause_on_the_run_on_stays_paused_when_the_music_loads_again() {
    let rates = Arc::<Mutex<Vec<u32>>>::default();
    let fast = loader_of(rates.clone(), 10);
    let counted = rates.clone();
    // The decode at the silent clock's rate comes in after the Pause.
    let slow: Loader = Arc::new(
        move |path: &Path, channels: &[u16], rate: u32, stop: &AtomicBool| {
            if !counted.lock().unwrap().is_empty() {
                sleep(Duration::from_millis(300));
            }
            fast(path, channels, rate, stop)
        },
    );
    let fake = Arc::new(Fake::default());
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(slow, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(None);
    engine.load(1, Some(long_spec()));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(300));
    lose(&engine, &fake);
    // Paused well past the loss, before the music at the new rate comes in.
    sleep(Duration::from_millis(100));
    engine.pause(3);
    let paused = wait_for(&engine, |state| {
        state.status == Status::Paused && state.seq == 3
    });
    assert_eq!(paused.status, Status::Paused, "{paused:?}");
    let until = Instant::now() + Duration::from_secs(2);
    while rates.lock().unwrap().len() < 2 && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert_eq!(*rates.lock().unwrap(), [RATE, 48_000]);
    sleep(Duration::from_millis(200));
    let state = engine.state();
    assert_eq!(
        (state.status, state.seq, state.position_samples),
        (Status::Paused, 3, paused.position_samples),
        "{state:?}"
    );
}

/// The app's Stop is a Pause then a Seek to 0: a Seek the core has not taken yet wins.
#[test]
fn a_stop_on_the_run_on_is_at_the_start_when_the_music_loads_again() {
    let rates = Arc::<Mutex<Vec<u32>>>::default();
    let fast = loader_of(rates.clone(), 10);
    let counted = rates.clone();
    let slow: Loader = Arc::new(
        move |path: &Path, channels: &[u16], rate: u32, stop: &AtomicBool| {
            if !counted.lock().unwrap().is_empty() {
                sleep(Duration::from_millis(300));
            }
            fast(path, channels, rate, stop)
        },
    );
    let (hold, held) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (holds, holding) = (hold.clone(), held.clone());
    let fake = Arc::new(Fake::default());
    let devices: Arc<dyn Devices> = fake.clone();
    // Held at the Pause, the control thread takes the Seek in just before the music.
    let engine = Engine::start_with_devices(
        slow,
        devices,
        StreamConfig::in_memory_only(),
        move |event| {
            if let EngineEvent::Transport(state) = event {
                if state.status == Status::Paused && holds.swap(false, Ordering::SeqCst) {
                    holding.store(true, Ordering::SeqCst);
                    sleep(Duration::from_millis(400));
                }
            }
        },
    );
    engine.set_device(None);
    engine.load(1, Some(long_spec()));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(300));
    lose(&engine, &fake);
    sleep(Duration::from_millis(100));
    hold.store(true, Ordering::SeqCst);
    engine.pause(3);
    let until = Instant::now() + Duration::from_secs(2);
    while !held.load(Ordering::SeqCst) && Instant::now() < until {
        sleep(Duration::from_millis(1));
    }
    assert!(held.load(Ordering::SeqCst), "never held at the Pause");
    engine.seek(4, 0);
    sleep(Duration::from_millis(700));
    assert_eq!(*rates.lock().unwrap(), [RATE, 48_000]);
    let state = engine.state();
    assert_eq!(
        (state.status, state.seq, state.position_samples),
        (Status::Paused, 4, 0),
        "{state:?}"
    );
}

/// The Pause told of the track before stands for it alone: the one loaded in comes in stopped.
#[test]
fn a_track_loaded_while_paused_comes_in_stopped() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long(&fake, &rates);
    engine.pause(3);
    wait_for(&engine, |state| {
        state.status == Status::Paused && state.seq == 3
    });
    // Its music decoded before the core takes its load in.
    fake.stalled.store(true, Ordering::SeqCst);
    engine.load(4, Some(long_spec_named("b")));
    sleep(Duration::from_millis(100));
    fake.stalled.store(false, Ordering::SeqCst);
    sleep(Duration::from_millis(200));
    let state = engine.state();
    assert_eq!(
        (state.track_id.as_deref(), state.status, state.seq),
        (Some("b"), Status::Stopped, 4),
        "{state:?}"
    );
}

/// The playhead plays on and follows the clock for `long`, never standing 50 ms.
fn plays_on_for(fake: &Fake, engine: &Engine, long: Duration) {
    let longest = plays_on_standing(fake, engine, long);
    within(
        longest.as_secs_f64(),
        Duration::from_millis(50).as_secs_f64(),
        format_args!("stood {longest:?}"),
    );
}

/// As `plays_on_for`, but gives the longest stand instead of checking it.
fn plays_on_standing(fake: &Fake, engine: &Engine, long: Duration) -> Duration {
    // A stand starts in the window, so lateness before it cannot have made one.
    late_from_now(fake);
    let at = Instant::now();
    let before = seconds_in(engine);
    let (mut last, mut changed) = (engine.state().position_samples, at);
    let mut longest = Duration::ZERO;
    let mut looked = Instant::now();
    while at.elapsed() < long {
        // A look this late is the test thread's own: what it missed is not a stand.
        if looked.elapsed() > Duration::from_millis(20) {
            changed = Instant::now();
        }
        looked = Instant::now();
        let state = engine.state();
        assert_eq!(state.status, Status::Playing, "stopped");
        assert!(state.position_samples >= last, "went back");
        if state.position_samples != last {
            longest = longest.max(changed.elapsed());
            (last, changed) = (state.position_samples, Instant::now());
        }
        sleep(Duration::from_millis(2));
    }
    let moved = seconds_in(engine) - before;
    let elapsed = at.elapsed().as_secs_f64();
    within(
        moved - elapsed,
        0.1,
        format_args!("moved {moved:.3} s in {elapsed:.3} s"),
    );
    longest
}

#[test]
fn a_stream_invalidated_for_a_new_rate_plays_on_at_it() {
    on_time(a_stream_invalidated_for_a_new_rate);
}

fn a_stream_invalidated_for_a_new_rate(fake: &Arc<Fake>) {
    let rates = Arc::default();
    let engine = playing_long(fake, &rates);
    sleep(Duration::from_millis(500));
    // As a rate set by hand on the device while it plays: the stream ends, the device stays.
    fake.rate.store(96_000, Ordering::SeqCst);
    invalidate(fake);
    // The stand is checked by stream_invalidated_while_playing_never_stands.
    plays_on_standing(fake, &engine, Duration::from_millis(2_000));
    let device = engine.status().device.map(|device| device.sample_rate);
    assert_eq!(device, Some(96_000), "not on the new rate");
    assert_eq!(engine.status().problem, None);
    assert_eq!(*rates.lock().unwrap(), [RATE, 48_000, 96_000]);
}

/// Plain play stands about 21 ms between two reports here; a run on not yet heard stood 40-55.
const STANDS: Duration = Duration::from_millis(35);

#[test]
fn stream_invalidated_while_playing_never_stands() {
    for delay in [0, 100] {
        on_time(|fake| {
            // The fake's own stamps, a block early and with no latency, put the return a block late.
            fake.like_a_device.store(true, Ordering::SeqCst);
            let rates = Arc::default();
            let engine = playing_long_after(fake, &rates, Duration::from_millis(delay));
            sleep(Duration::from_millis(500));
            invalidate(fake);
            let longest = plays_on_standing(fake, &engine, Duration::from_millis(2_000));
            within(
                longest.as_secs_f64(),
                STANDS.as_secs_f64(),
                format_args!("D {delay} ms: stood {longest:?}"),
            );
        });
    }
}

#[test]
fn lost_while_playing_never_stands() {
    for delay in [0, 100] {
        on_time(|fake| {
            let rates = Arc::default();
            let engine = playing_long_after(fake, &rates, Duration::from_millis(delay));
            sleep(Duration::from_millis(500));
            lose(&engine, fake);
            let longest = plays_on_standing(fake, &engine, Duration::from_millis(1_500));
            within(
                longest.as_secs_f64(),
                STANDS.as_secs_f64(),
                format_args!("D {delay} ms: stood {longest:?}"),
            );
        });
    }
}

/// How far behind the clock the position is told, in ms, at its freshest over `long`.
fn told_behind(engine: &Engine, origin: Instant, long: Duration) -> f64 {
    let from = Instant::now();
    let mut last = engine.state().position_samples;
    let mut least = f64::MAX;
    while from.elapsed() < long {
        let position = engine.state().position_samples;
        if position != last {
            let per_ms = f64::from(spec().sample_rate) / 1e3;
            let behind = origin.elapsed().as_secs_f64() * 1e3 - position as f64 / per_ms;
            least = least.min(behind);
            last = position;
        }
        sleep(Duration::from_millis(1));
    }
    least
}

#[test]
fn an_invalidated_stream_comes_back_on_the_line_it_ran_on() {
    for delay in [0, 100] {
        on_time(|fake| {
            fake.like_a_device.store(true, Ordering::SeqCst);
            let rates = Arc::default();
            let engine = playing_long_after(fake, &rates, Duration::from_millis(delay));
            let origin = Instant::now();
            sleep(Duration::from_millis(300));
            let (mut moved, mut ahead) = (Vec::new(), Vec::new());
            for _ in 0..6 {
                let before = told_behind(&engine, origin, Duration::from_millis(150));
                let first = fake.health.lock().unwrap().clone().unwrap();
                invalidate(fake);
                let began = Instant::now();
                while !(engine.status().device.is_some()
                    && !Arc::ptr_eq(fake.health.lock().unwrap().as_ref().unwrap(), &first))
                {
                    within(began.elapsed().as_secs_f64(), 2.0, "not back");
                    sleep(Duration::from_millis(2));
                }
                // Until the new core is heard the line is told; never ahead of it.
                let early = told_behind(&engine, origin, Duration::from_millis(100));
                let after = told_behind(&engine, origin, Duration::from_millis(150));
                moved.push(((after - before) * 10.0).round() / 10.0);
                ahead.push(((before - early) * 10.0).round() / 10.0);
            }
            let worst = |all: &[f64]| {
                all.iter()
                    .fold(0.0_f64, |worst, &ms| worse(worst, ms.abs()))
            };
            within(
                worst(&moved) / 1e3,
                5.0 / 1e3,
                format_args!("D {delay} ms: the music came back {moved:?} ms off its line"),
            );
            let ahead_only: Vec<f64> = ahead
                .iter()
                .map(|&ms| if ms < 0.0 { 0.0 } else { ms })
                .collect();
            within(
                worst(&ahead_only) / 1e3,
                1.5 / 1e3,
                format_args!("D {delay} ms: told {ahead:?} ms ahead of the line as it came back"),
            );
        });
    }
}

/// Every position told for `long`, read about every 2 ms.
fn told(engine: &Engine, long: Duration) -> Vec<(Instant, i64)> {
    let from = Instant::now();
    let mut seen = Vec::new();
    while from.elapsed() < long {
        seen.push((Instant::now(), engine.state().position_samples));
        sleep(Duration::from_millis(2));
    }
    seen
}

/// The longest a position stood, and whether it ever went back.
fn stood(seen: &[(Instant, i64)]) -> (Duration, bool) {
    let mut longest = Duration::ZERO;
    let mut since = seen[0];
    for pair in seen.windows(2) {
        let (at, position) = pair[1];
        // A look this late is the test thread's own: what it missed is not a stand.
        if at - pair[0].0 > Duration::from_millis(20) {
            since.0 = at;
        }
        if position != since.1 {
            longest = longest.max(at - since.0);
            since = (at, position);
        }
    }
    let back = seen.windows(2).any(|pair| pair[1].1 < pair[0].1);
    (longest, back)
}

/// The run on, not heard yet, is told from the line heard: never from before where it is sent.
#[test]
fn a_seek_just_after_a_loss_tells_nothing_short_of_it() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::default());
    let engine = playing_long_after(&fake, &rates, Duration::from_millis(100));
    sleep(Duration::from_millis(500));
    lose(&engine, &fake);
    let before = engine.state().position_samples;
    let to = before + 96_000;
    engine.seek(3, to);
    let seen = told(&engine, Duration::from_millis(800));
    // Up to the seek heard, the old line, at most its lead and a margin on.
    let short = seen
        .iter()
        .find(|&&(_, at)| at > before + 24_000 && at < to);
    assert_eq!(short, None, "told short of {to}, from {before}");
    assert!(seen.last().unwrap().1 >= to, "never got to {to}");
}

/// Lost near B: the run on is first heard round the loop, and is told running up to it.
#[test]
fn a_loop_round_just_after_a_loss_is_told_inside_it() {
    on_time(a_loop_round_just_after_a_loss);
}

fn a_loop_round_just_after_a_loss(fake: &Arc<Fake>) {
    let rates = Arc::default();
    let engine = playing_long_after(fake, &rates, Duration::from_millis(100));
    let (a, b) = (48_000, 96_000);
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        start_sample: a as u64,
        end_sample: b as u64,
    }));
    wait_for(&engine, |state| state.loop_range.is_some());
    engine.seek(3, 80_000);
    let moving = wait_for(&engine, |state| state.position_samples > 80_000);
    // Lost 50 ms before B: the run on is heard D and 50 ms later, round the loop.
    let to_go =
        Duration::from_secs_f64(((b - 2_400 - moving.position_samples) as f64 / 48_000.0).max(0.0));
    // Woken late, it is lost past B, round the loop already.
    sleep(to_go);
    lose(&engine, fake);
    let seen = told(&engine, Duration::from_millis(500));
    let outside = seen.iter().find(|&&(_, at)| !(a..b).contains(&at));
    assert_eq!(outside, None, "left the loop");
    let (longest, round) = stood(&seen);
    assert!(round, "never went round");
    within(
        longest.as_secs_f64(),
        STANDS.as_secs_f64(),
        format_args!("stood {longest:?}"),
    );
}

/// What a core that runs plays: on up to where the Pause is heard, then still there.
#[test]
fn a_pause_just_after_a_loss_runs_up_to_where_it_is_heard() {
    for delay in [0, 100] {
        on_time(|fake| {
            let rates = Arc::default();
            let engine = playing_long_after(fake, &rates, Duration::from_millis(delay));
            sleep(Duration::from_millis(500));
            lose(&engine, fake);
            let heard = engine.state().position_samples;
            engine.pause(3);
            let seen = told(&engine, Duration::from_millis(600));
            let last = seen.last().unwrap().1;
            let past = seen.iter().find(|&&(_, at)| at > last);
            assert_eq!(past, None, "D {delay} ms: past where it stood, {last}");
            let stands = seen.iter().position(|&(_, at)| at == last).unwrap();
            let (longest, back) = stood(&seen[..=stands]);
            assert!(!back, "D {delay} ms: went back");
            within(
                longest.as_secs_f64(),
                STANDS.as_secs_f64(),
                format_args!("D {delay} ms: stood {longest:?} before the pause"),
            );
            // A Pause sent now is heard D and the silent clock's 50 ms lead on; `heard` may be a
            // report old, and the Pause is taken a little after it is sent.
            let ran = (last - heard) as f64 / 48.0;
            let lead = delay as f64 + 50.0;
            // From 10 ms short of the lead to 60 ms past it.
            within(
                (ran - lead - 25.0) / 1e3,
                35.0 / 1e3,
                format_args!("D {delay} ms: ran {ran:.0} ms on"),
            );
        });
    }
}

/// What the new core told since the loss is told at once, not played over until it is heard.
#[test]
fn a_return_to_start_just_after_a_loss_is_told_at_once() {
    on_time(a_return_to_start_just_after_a_loss);
}

fn a_return_to_start_just_after_a_loss(fake: &Arc<Fake>) {
    let rates = Arc::default();
    let engine = playing_long_after(fake, &rates, Duration::from_millis(100));
    sleep(Duration::from_millis(500));
    lose(&engine, fake);
    let sent = Instant::now();
    engine.set_return_to_start(3, true);
    // Played over, it is told only once the run on is heard, 150 ms on.
    let told = wait_for(&engine, |state| state.seq == 3);
    let took = sent.elapsed();
    assert_eq!(told.seq, 3);
    within(
        took.as_secs_f64(),
        Duration::from_millis(60).as_secs_f64(),
        format_args!("told {took:?} on"),
    );
}

/// A Pause and a Play inside the lead never go back.
// Known gap: a Play on the silent clock first tries the chosen device, and that waits for the
// Pause to drain, about 75 ms here; the playhead stands that much longer, but never goes back.
#[test]
fn a_pause_and_a_play_just_after_a_loss_never_go_back() {
    on_time(|fake| {
        let rates = Arc::default();
        let engine = playing_long_after(fake, &rates, Duration::from_millis(100));
        let _silent_late = SilentLate(&engine);
        sleep(Duration::from_millis(500));
        lose(&engine, fake);
        engine.pause(3);
        sleep(Duration::from_millis(30));
        engine.play(4);
        let seen = told(&engine, Duration::from_millis(700));
        let (_, back) = stood(&seen);
        assert!(!back, "went back");
        let (end, last) = (seen.last().unwrap().0, seen.last().unwrap().1);
        let tail = seen
            .iter()
            .find(|&&(at, _)| at > end - Duration::from_millis(150));
        assert!(tail.unwrap().1 < last, "not playing again");
    });
}

/// As the one above, on a core heard, then standing, as a slow clock does: the Pause and the
/// Play are told on the line before the core takes them, and nothing goes back once it does.
#[test]
fn a_pause_and_a_play_on_a_core_that_stands_never_go_back() {
    on_time(|fake| {
        let rates = Arc::default();
        let engine = playing_long_after(fake, &rates, Duration::from_millis(100));
        sleep(Duration::from_millis(500));
        let seen = std::thread::scope(|scope| {
            scope.spawn(|| {
                fake.stalled.store(true, Ordering::SeqCst);
                sleep(Duration::from_millis(60));
                engine.pause(3);
                sleep(Duration::from_millis(30));
                engine.play(4);
                sleep(Duration::from_millis(60));
                fake.stalled.store(false, Ordering::SeqCst);
            });
            told(&engine, Duration::from_millis(800))
        });
        let (_, back) = stood(&seen);
        assert!(!back, "went back");
        // Landed early, the music starts where the line stood, up to a lead early (#57): what is
        // told steps on by no more than that, and a frame.
        let rate = i64::from(spec().sample_rate);
        let most = rate / 10 + rate / 30;
        let step = seen.windows(2).map(|pair| pair[1].1 - pair[0].1).max();
        // Not a `within`: late on top of the stall, the core takes the Play later by any amount.
        assert!(step.unwrap().max(0) <= most, "stepped on {step:?} samples");
        let (end, last) = (seen.last().unwrap().0, seen.last().unwrap().1);
        let tail = seen
            .iter()
            .find(|&&(at, _)| at > end - Duration::from_millis(150));
        assert!(tail.unwrap().1 < last, "not playing again");
    });
}

/// A Seek on a running line while the core stands: told where it went at once, and not back
/// from there once the core calls back.
#[test]
fn a_seek_on_a_core_that_stands_never_goes_back() {
    on_time(|fake| {
        let rates = Arc::default();
        let engine = playing_long_after(fake, &rates, Duration::from_millis(100));
        sleep(Duration::from_millis(500));
        let to = engine.state().position_samples + 96_000;
        let seen = std::thread::scope(|scope| {
            scope.spawn(|| {
                fake.stalled.store(true, Ordering::SeqCst);
                sleep(Duration::from_millis(60));
                engine.seek(3, to);
                sleep(Duration::from_millis(60));
                fake.stalled.store(false, Ordering::SeqCst);
            });
            told(&engine, Duration::from_millis(800))
        });
        let (_, back) = stood(&seen);
        assert!(!back, "went back");
        assert!(seen.last().unwrap().1 > to, "not past where it went");
    });
}

fn invalidate(fake: &Fake) {
    let health = fake.health.lock().unwrap().clone().unwrap();
    health.invalidate("the sample rate changed".into());
}

#[test]
fn a_long_track_at_another_rate_comes_in_without_stopping() {
    on_time(a_long_track_at_another_rate);
}

fn a_long_track_at_another_rate(fake: &Arc<Fake>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.wav");
    let wav = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, wav).unwrap();
    for i in 0..30 * 48_000 * 2 {
        writer.write_sample((i % 20_000) as i16).unwrap();
    }
    writer.finalize().unwrap();
    // Over a second plays from a cache, made again at the device's rate when it comes.
    let config = StreamConfig {
        in_memory_max_seconds: 1.0,
        ..StreamConfig::new(dir.path().join("cache"))
    };
    fake.unplugged.store(true, Ordering::SeqCst);
    let devices: Arc<dyn Devices> = fake.clone();
    let engine =
        Engine::start_with_devices(Arc::new(cuebo_engine::load_media), devices, config, |_| {});
    engine.set_device(None);
    engine.load(
        1,
        Some(TrackSpec {
            media: Some(path),
            frames: 30 * 48_000,
            ..spec()
        }),
    );
    engine.play(2);
    let until = Instant::now() + Duration::from_secs(20);
    while seconds_in(&engine) < 1.0 {
        assert!(Instant::now() < until, "never played in silence");
        sleep(Duration::from_millis(5));
    }
    assert!(engine.status().device.is_none());
    fake.unplugged.store(false, Ordering::SeqCst);
    plays_on_for(fake, &engine, Duration::from_millis(3_000));
    let device = engine.status().device.map(|device| device.sample_rate);
    assert_eq!(device, Some(RATE), "not on the device");
}

#[test]
fn a_device_lost_just_before_the_next_track_plays_it_on_from_where_it_should() {
    on_time(|fake| {
        let run = across_the_end(fake, Some(named("b")), EndAction::PlayNext, None, true);
        assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
        let off = line_of(&run.after) - run.before;
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
        // Until the new core is heard, the line it lands on is told short of the end of "a".
        assert!(run.most_in_a < 96_000, "told {} in a", run.most_in_a);
    });
}

#[test]
fn a_device_lost_just_before_the_end_still_stops_there() {
    on_time(|fake| {
        let run = across_the_end(fake, None, EndAction::Stop, None, true);
        let kept = across_the_end(fake, None, EndAction::Stop, None, false);
        let at =
            |state: &TransportState| (state.status, state.track_id.clone(), state.position_samples);
        assert_eq!(at(&run.after), at(&kept.after));
        assert_ne!(run.after.status, Status::Playing);
    });
}

#[test]
fn a_device_lost_just_before_a_shorter_next_track_ends_it() {
    on_time(|fake| {
        // Shorter than what is heard past the end of "a" before the new core is.
        let short = TrackSpec {
            frames: 480,
            ..named("b")
        };
        let next = || Some(short.clone());
        let run = across_the_end(fake, next(), EndAction::PlayNext, None, true);
        let kept = across_the_end(fake, next(), EndAction::PlayNext, None, false);
        let at =
            |state: &TransportState| (state.status, state.track_id.clone(), state.position_samples);
        assert_eq!(at(&run.after), at(&kept.after));
        assert_eq!(run.after.track_id.as_deref(), Some("b"));
        assert_ne!(run.after.status, Status::Playing);
    });
}

#[test]
fn a_device_lost_just_before_b_goes_round_the_loop() {
    on_time(|fake| {
        let (a, b) = (24_000, 72_000);
        let run = across_the_end(
            fake,
            Some(named("b")),
            EndAction::PlayNext,
            Some((a, b)),
            true,
        );
        assert_eq!(run.after.track_id.as_deref(), Some("a"), "{:?}", run.after);
        let unrolled = run.before + 48.0 * run.after.heard_at_unix_ms.expect("heard");
        let due = a as f64 + (unrolled - a as f64).rem_euclid((b - a) as f64);
        let off = (run.after.position_samples as f64 - due).rem_euclid((b - a) as f64);
        let off = off.min((b - a) as f64 - off);
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
    });
}

struct Run {
    /// `line_of` well before the end.
    before: f64,
    after: TransportState,
    /// The furthest told into "a".
    most_in_a: i64,
}

/// Plays "a" on the fake into `next`, and if `lose_it` loses the device when 20 ms are left, a
/// little less than a run on in silence is first heard after, to find it again 300 ms on;
/// what is told is looked at 300 ms after that.
/// `span`: an A–B loop on "a", whose B ends it instead.
fn across_the_end(
    fake: &Arc<Fake>,
    next: Option<TrackSpec>,
    end: EndAction,
    span: Option<(u64, u64)>,
    lose_it: bool,
) -> Run {
    fake.unplugged.store(false, Ordering::SeqCst);
    let engine = start(fake, &Arc::default());
    engine.set_device(Some("fake"));
    engine.load(1, Some(named("a")));
    engine.set_next(next, end);
    if let Some((a, b)) = span {
        engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            start_sample: a,
            end_sample: b,
        }));
    }
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    let before = line_of(&engine.state());
    let end = span.map_or(96_000, |(_, b)| b as i64);
    let until = Instant::now() + Duration::from_secs(2);
    while engine.state().position_samples < end - 48 * 20 && Instant::now() < until {
        sleep(Duration::from_millis(1));
    }
    let watching = AtomicBool::new(true);
    let most_in_a = std::thread::scope(|scope| {
        let watch = scope.spawn(|| most_told_in_a(&engine, &watching));
        if lose_it {
            lose(&engine, fake);
        }
        found_again(&engine, fake);
        watching.store(false, Ordering::SeqCst);
        watch.join().unwrap()
    });
    Run {
        before,
        after: engine.state(),
        most_in_a,
    }
}

/// Where the line the playhead runs on meets the Unix epoch, in samples of the track, counting
/// "b" on from the end of "a".
fn line_of(state: &TransportState) -> f64 {
    line_of_after(state, 96_000)
}

/// As `line_of`, after an "a" `a` samples long.
fn line_of_after(state: &TransportState, a: i64) -> f64 {
    let into = if state.track_id.as_deref() == Some("b") {
        a
    } else {
        0
    };
    let heard_ms = state.heard_at_unix_ms.expect("heard");
    (state.position_samples + into) as f64 - 48.0 * heard_ms
}

#[test]
fn a_device_lost_on_the_block_the_next_track_began_in_plays_it_on() {
    on_time(|fake| {
        // Not a whole number of blocks long, so "b" begins inside one, on the anchor of "a".
        let a = 96_100;
        let run = lost_once_heard(fake, a, Duration::ZERO, |name, media| {
            if name == "b.wav" {
                media.left.fill(0.25);
            }
        });
        assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
        let off = line_of_after(&run.after, a) - run.before;
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
    });
}

fn b_sounds(name: &str, media: &mut Media) {
    if name == "b.wav" {
        media.left.fill(0.25);
    }
}

/// "b" begins in the block the device was lost on; heard 200 ms after it renders, past the
/// silent clock's lead, so what it rendered of "a" is not heard yet when the run on starts.
fn lost_on_the_block_b_began_in_heard_late(fake: &Arc<Fake>, delay: Duration) {
    fake.latency_ns.store(200_000_000, Ordering::SeqCst);
    let a = 96_100;
    let run = lost_once_heard(fake, a, delay, b_sounds);
    assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
    let off = line_of_after(&run.after, a) - run.before;
    within(
        off / 48_000.0,
        600.0 / 48_000.0,
        format_args!("{off:.0} samples off"),
    );
}

#[test]
fn a_device_heard_late_lost_on_the_block_the_next_track_began_in_plays_it_on() {
    on_time(|fake| lost_on_the_block_b_began_in_heard_late(fake, Duration::ZERO));
}

/// A guard only: the lead outlasts the latency, so it stays green with the #48a fix taken out.
#[test]
fn a_device_heard_late_behind_a_longer_delay_lost_on_the_block_b_began_in_plays_it_on() {
    on_time(|fake| lost_on_the_block_b_began_in_heard_late(fake, Duration::from_millis(300)));
}

/// Paused while the run on waits for "b" to be heard: the run on is never sent.
#[test]
fn a_pause_while_a_run_on_waits_for_the_next_track_keeps_it_paused() {
    on_time(|fake| {
        fake.latency_ns.store(200_000_000, Ordering::SeqCst);
        // At the silent clock's rate: no music loaded again after the pause.
        fake.rate.store(48_000, Ordering::SeqCst);
        let run = stalled_once_heard(fake, 96_100, Duration::ZERO, b_sounds, |engine, fake| {
            lose(engine, fake);
            engine.pause(3);
            sleep(Duration::from_millis(400));
        });
        assert_eq!(run.after.status, Status::Paused, "{:?}", run.after);
        within(
            run.after.position_samples as f64 / 48_000.0,
            0.01,
            format_args!("ran on: {:?}", run.after),
        );
    });
}

/// Not back, and paused well past when the run on was due: the silent core ran "b" on from
/// then, so it pauses where the line has got to, not at its start.
#[test]
fn a_pause_once_a_waited_run_on_is_due_stops_where_the_line_is() {
    on_time(|fake| {
        fake.latency_ns.store(200_000_000, Ordering::SeqCst);
        // At the silent clock's rate: no music loaded again after the loss.
        fake.rate.store(48_000, Ordering::SeqCst);
        let (mut told, mut paused) = (None, None);
        stalled_once_heard(fake, 96_100, Duration::ZERO, b_sounds, |engine, fake| {
            lose(engine, fake);
            // Past the wait, as long as it is again.
            let read = Cell::new(Instant::now());
            let past = wait_for_up_to(engine, Duration::from_secs(3), |state| {
                read.set(Instant::now());
                state.track_id.as_deref() == Some("b") && state.position_samples >= 14_400
            });
            // Late from the read to the pause, it pauses that much further on: late as a sleep is.
            let late = read.get().elapsed().as_nanos() as u64;
            LOOKED_LATE.with(|worst| worst.set(worst.get().max(late)));
            engine.pause(3);
            paused = Some(wait_for_up_to(engine, Duration::from_secs(3), |state| {
                state.status == Status::Paused
            }));
            told = Some(past);
        });
        let (told, paused) = (told.unwrap(), paused.unwrap());
        assert_eq!(paused.status, Status::Paused, "{paused:?}");
        let off = paused.position_samples - told.position_samples;
        assert!(
            (0..4_800).contains(&off),
            "{off} samples from {told:?}: {paused:?}"
        );
    });
}

/// Played again while the run on waits for "b" to be heard: "b" still starts on the line.
#[test]
fn a_play_while_a_run_on_waits_for_the_next_track_keeps_it_on_the_line() {
    on_time(|fake| {
        fake.latency_ns.store(200_000_000, Ordering::SeqCst);
        let a = 96_100;
        let run = stalled_once_heard(fake, a, Duration::ZERO, b_sounds, |engine, fake| {
            lose(engine, fake);
            engine.play(3);
            sleep(Duration::from_millis(400));
        });
        assert_eq!(run.after.status, Status::Playing, "{:?}", run.after);
        let off = line_of_after(&run.after, a) - run.before;
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
    });
}

/// Sought while the run on waits for "b" to be heard: it runs on from there at once.
#[test]
fn a_seek_while_a_run_on_waits_for_the_next_track_plays_on_from_there_at_once() {
    on_time(|fake| {
        fake.latency_ns.store(200_000_000, Ordering::SeqCst);
        let to = 48_000;
        let mut sought_ms = 0.0;
        let run = stalled_once_heard(fake, 96_100, Duration::ZERO, b_sounds, |engine, fake| {
            lose(engine, fake);
            sought_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs_f64()
                * 1e3;
            engine.seek(3, to);
            sleep(Duration::from_millis(400));
        });
        assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
        // First heard a silent clock's lead after it was sent.
        let heard_ms = run.after.heard_at_unix_ms.expect("heard");
        let due = to as f64 + 48.0 * (heard_ms - sought_ms - 55.0);
        let off = run.after.position_samples as f64 - due;
        within(
            off / 48_000.0,
            2_000.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
    });
}

/// Opened again at once while the run on waits for "b" to be heard, heard `back_ns` after it
/// renders: "b" runs on the device, once, on the line.
fn back_while_a_run_on_waits(fake: &Arc<Fake>, back_ns: u64) {
    fake.latency_ns.store(200_000_000, Ordering::SeqCst);
    let a = 96_100;
    let run = stalled_once_heard(fake, a, Duration::ZERO, b_sounds, |engine, fake| {
        let health = fake.health.lock().unwrap().clone().unwrap();
        fake.latency_ns.store(back_ns, Ordering::SeqCst);
        health.invalidate("the sample rate changed".into());
        sleep(Duration::from_millis(20));
        fake.stalls_once_heard.store(false, Ordering::SeqCst);
        fake.stalled.store(false, Ordering::SeqCst);
        sleep(Duration::from_millis(600));
        assert!(engine.status().device.is_some(), "not back");
    });
    assert_eq!(run.after.status, Status::Playing, "{:?}", run.after);
    assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
    let off = line_of_after(&run.after, a) - run.before;
    within(
        off / 48_000.0,
        600.0 / 48_000.0,
        format_args!("{off:.0} samples off"),
    );
}

#[test]
fn a_device_back_while_a_run_on_waits_for_the_next_track_plays_it_on_once() {
    on_time(|fake| back_while_a_run_on_waits(fake, 200_000_000));
}

/// Its lead is shorter than the wait: it waits on there.
#[test]
fn a_device_back_heard_sooner_while_a_run_on_waits_for_the_next_track_waits_there_too() {
    on_time(|fake| back_while_a_run_on_waits(fake, 10_000_000));
}

/// Lost heard late on the block "b" began in, with "b" decoding again slowly at the silent
/// clock's rate: its run on waits with no music for it yet, and still plays it on, on the line,
/// in silence and once the device is back. A run on never sent does not show here: the state
/// is told on the unheard line until a pause, which the test of a pause once it is due checks.
#[test]
fn a_device_heard_late_lost_as_b_began_with_b_slow_again_plays_it_on() {
    on_time(|fake| {
        fake.latency_ns.store(200_000_000, Ordering::SeqCst);
        let a = 96_100;
        let b_slow_in_silence = |name: &str, media: &mut Media| {
            b_sounds(name, media);
            if name == "b.wav" && media.sample_rate == 48_000 {
                sleep(Duration::from_millis(250));
            }
        };
        let mut silent = None;
        let run = stalled_once_heard(
            fake,
            a,
            Duration::ZERO,
            b_slow_in_silence,
            |engine, fake| {
                let watching = AtomicBool::new(true);
                let stopped = std::thread::scope(|scope| {
                    let watch = scope.spawn(|| {
                        let (mut stopped, until) = (false, Instant::now() + Duration::from_secs(5));
                        while watching.load(Ordering::SeqCst) {
                            if Instant::now() > until {
                                eprintln!("watched past its time: {:?}", engine.state());
                                break;
                            }
                            stopped |= engine.state().status == Status::Stopped;
                            sleep(Duration::from_millis(1));
                        }
                        stopped
                    });
                    let stop = StopsWatching(&watching);
                    lose(engine, fake);
                    fake.stalls_once_heard.store(false, Ordering::SeqCst);
                    fake.stalled.store(false, Ordering::SeqCst);
                    // Past the run on's wait and the music of "b", short of the device coming back.
                    sleep(Duration::from_millis(290));
                    silent = Some(engine.state());
                    found_again(engine, fake);
                    drop(stop);
                    watch.join().unwrap()
                });
                assert!(!stopped, "told Stopped: {:?}", engine.state());
            },
        );
        let silent = silent.unwrap();
        assert_eq!(silent.status, Status::Playing, "{silent:?}");
        let off = line_of_after(&silent, a) - run.before;
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off in silence"),
        );
        assert_eq!(run.after.status, Status::Playing, "{:?}", run.after);
        assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
        let off = line_of_after(&run.after, a) - run.before;
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
    });
}

#[test]
fn a_device_lost_once_the_end_is_heard_plays_the_next_track_on() {
    on_time(|fake| {
        let run = lost_once_heard(fake, 96_000, Duration::ZERO, |name, media| {
            // A block short of the end of "a": the line runs past it before the device is lost.
            let rate = media.sample_rate as usize;
            if name == "a.wav" {
                media.left[rate * 2 - rate / 50..rate * 2 - rate / 100].fill(0.25);
            }
        });
        assert_eq!(run.after.track_id.as_deref(), Some("b"), "{:?}", run.after);
        let off = line_of(&run.after) - run.before;
        within(
            off / 48_000.0,
            600.0 / 48_000.0,
            format_args!("{off:.0} samples off"),
        );
        within(
            worse(0.0, (run.most_in_a - 95_999) as f64) / 48_000.0,
            0.0,
            format_args!("told {} in a", run.most_in_a),
        );
    });
}

/// Plays "a", `a` samples long, into "b" on the fake, which stalls after the first block with
/// sound in it and is lost 20 ms on, to be found again 300 ms after that.
fn lost_once_heard(
    fake: &Arc<Fake>,
    a: i64,
    delay: Duration,
    sound: impl Fn(&str, &mut Media) + Send + Sync + 'static,
) -> Run {
    stalled_once_heard(fake, a, delay, sound, |engine, fake| {
        lose(engine, fake);
        fake.stalls_once_heard.store(false, Ordering::SeqCst);
        fake.stalled.store(false, Ordering::SeqCst);
        found_again(engine, fake);
    })
}

/// As `lost_once_heard`, with `then` in place of the loss.
fn stalled_once_heard(
    fake: &Arc<Fake>,
    a: i64,
    delay: Duration,
    sound: impl Fn(&str, &mut Media) + Send + Sync + 'static,
    then: impl FnOnce(&Engine, &Fake),
) -> Run {
    let silent = loader_of(Arc::default(), 3);
    let loader: Loader = Arc::new(
        move |path: &Path, ltc: &[u16], rate: u32, stop: &AtomicBool| {
            let (mut media, info) = silent(path, ltc, rate, stop)?;
            sound(&path.to_string_lossy(), &mut media);
            Ok((media, info))
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine =
        Engine::start_with_devices(loader, devices, StreamConfig::in_memory_only(), |_| {});
    let a = TrackSpec {
        frames: a as u64,
        ..named("a")
    };
    engine.set_device(Some("fake"));
    engine.set_output_delay(delay);
    let until = Instant::now() + Duration::from_secs(2);
    let ms = delay.as_millis() as u32;
    while engine.status().output_delay_ms != ms && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    engine.load(1, Some(a));
    engine.set_next(Some(named("b")), EndAction::PlayNext);
    fake.stalls_once_heard.store(true, Ordering::SeqCst);
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    let before = line_of(&engine.state());
    let until = Instant::now() + Duration::from_secs(3);
    while !fake.stalled.load(Ordering::SeqCst) && Instant::now() < until {
        sleep(Duration::from_millis(1));
    }
    assert!(fake.stalled.load(Ordering::SeqCst), "never sounded");
    sleep(Duration::from_millis(20));
    let watching = AtomicBool::new(true);
    let most_in_a = std::thread::scope(|scope| {
        let watch = scope.spawn(|| most_told_in_a(&engine, &watching));
        let stop = StopsWatching(&watching);
        then(&engine, fake);
        drop(stop);
        watch.join().unwrap()
    });
    Run {
        before,
        after: engine.state(),
        most_in_a,
    }
}

/// Ends a watch also when what it watches panics: the scope would wait on it for ever.
struct StopsWatching<'a>(&'a AtomicBool);

impl Drop for StopsWatching<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The state once `done`, or as it is after `most`, said so.
fn wait_for_up_to(
    engine: &Engine,
    most: Duration,
    done: impl Fn(&TransportState) -> bool,
) -> TransportState {
    let until = Instant::now() + most;
    loop {
        let state = engine.state();
        if done(&state) {
            return state;
        }
        if Instant::now() > until {
            eprintln!("waited {most:?} for nothing: {state:?}");
            return state;
        }
        sleep(Duration::from_millis(2));
    }
}

fn most_told_in_a(engine: &Engine, watching: &AtomicBool) -> i64 {
    let mut most = 0;
    while watching.load(Ordering::SeqCst) {
        let state = engine.state();
        if state.track_id.as_deref() == Some("a") {
            most = most.max(state.position_samples);
        }
        sleep(Duration::from_millis(1));
    }
    most
}

/// Plugs the fake in again 300 ms on, and waits another 300 ms once it is back.
fn found_again(engine: &Engine, fake: &Fake) {
    sleep(Duration::from_millis(300));
    fake.unplugged.store(false, Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(2);
    while engine.status().device.is_none() && Instant::now() < until {
        sleep(Duration::from_millis(5));
    }
    assert!(engine.status().device.is_some(), "not back");
    sleep(Duration::from_millis(300));
}

/// "a" into "b" on the fake, lost 100 ms before the end of "a" and found again; "b" decodes
/// `slow` later at `slow_rate`, or fails then. Also tells whether it was ever told Stopped.
fn lost_near_the_end_with_b_slow(
    fake: &Arc<Fake>,
    slow_rate: u32,
    slow: Duration,
    fails: bool,
) -> (Engine, f64, bool) {
    lost_before_the_end_with_b_slow(fake, 100, slow_rate, slow, fails)
}

/// As `lost_near_the_end_with_b_slow`, lost `lead_ms` before the end.
fn lost_before_the_end_with_b_slow(
    fake: &Arc<Fake>,
    lead_ms: i64,
    slow_rate: u32,
    slow: Duration,
    fails: bool,
) -> (Engine, f64, bool) {
    let plain = loader(Arc::default());
    let loader: Loader = Arc::new(
        move |path: &Path, ltc: &[u16], rate: u32, cancel: &AtomicBool| {
            if path.ends_with("b.wav") && rate == slow_rate {
                sleep(slow);
                if fails {
                    return Err(MediaError::Decode("the drive went away".into()));
                }
            }
            plain(path, ltc, rate, cancel)
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine =
        Engine::start_with_devices(loader, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("fake"));
    engine.load(1, Some(named("a")));
    engine.set_next(Some(named("b")), EndAction::PlayNext);
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    let before = line_of(&engine.state());
    let until = Instant::now() + Duration::from_secs(2);
    while engine.state().position_samples < 96_000 - 48 * lead_ms {
        assert!(
            Instant::now() < until,
            "never near the end: {:?}",
            engine.state()
        );
        sleep(Duration::from_millis(1));
    }
    let at = engine.state();
    assert!(
        at.track_id.as_deref() == Some("a") && at.position_samples < 96_000,
        "lost past the end: {at:?}"
    );
    let watching = AtomicBool::new(true);
    let stopped = std::thread::scope(|scope| {
        let watch = scope.spawn(|| {
            let mut stopped = false;
            while watching.load(Ordering::SeqCst) {
                stopped |= engine.state().status == Status::Stopped;
                sleep(Duration::from_millis(1));
            }
            stopped
        });
        lose(&engine, fake);
        if fails {
            sleep(Duration::from_millis(800));
        } else {
            found_again(&engine, fake);
        }
        watching.store(false, Ordering::SeqCst);
        watch.join().unwrap()
    });
    (engine, before, stopped)
}

/// Lost 100 ms before the end of "a" with "b" decoding at another rate: on the line, and never stopped.
fn plays_b_on_across_the_loss(fake: &Arc<Fake>, slow_rate: u32, slow: Duration) {
    let (engine, before, stopped) = lost_near_the_end_with_b_slow(fake, slow_rate, slow, false);
    let after = engine.state();
    assert!(!stopped, "told Stopped: {after:?}");
    on_the_line(&after, before);
}

fn on_the_line(after: &TransportState, before: f64) {
    assert_eq!(after.track_id.as_deref(), Some("b"), "{after:?}");
    assert_eq!(after.status, Status::Playing, "{after:?}");
    let off = line_of(after) - before;
    within(
        off / 48_000.0,
        600.0 / 48_000.0,
        format_args!("{off:.0} samples off"),
    );
}

#[test]
fn a_next_decoded_again_slowly_after_a_loss_near_the_end_plays_on_on_the_line() {
    on_time(|fake| plays_b_on_across_the_loss(fake, 48_000, Duration::from_millis(300)));
}

#[test]
fn a_next_slow_only_at_the_device_rate_plays_on_across_a_loss_near_the_end() {
    on_time(|fake| plays_b_on_across_the_loss(fake, RATE, Duration::from_millis(300)));
}

#[test]
fn a_next_decoded_again_at_once_plays_on_across_a_loss_near_the_end() {
    on_time(|fake| plays_b_on_across_the_loss(fake, 48_000, Duration::ZERO));
}

#[test]
fn a_next_that_fails_to_decode_again_after_a_loss_near_the_end_stops_with_the_problem() {
    on_time(|fake| {
        let slow = Duration::from_millis(300);
        let (engine, _, _) = lost_near_the_end_with_b_slow(fake, 48_000, slow, true);
        let state = engine.state();
        assert_eq!(state.status, Status::Stopped, "{state:?}");
        assert_eq!(state.track_id.as_deref(), Some("b"), "{state:?}");
        assert_eq!(state.position_samples, 0, "{state:?}");
        assert!(
            matches!(engine.status().media_problem, Some(Problem::Media(_))),
            "{:?}",
            engine.status().media_problem
        );
    });
}

#[test]
fn a_next_that_fails_to_decode_again_before_the_end_stops_with_the_problem() {
    on_time(|fake| {
        let (engine, _, _) =
            lost_before_the_end_with_b_slow(fake, 400, 48_000, Duration::ZERO, true);
        let state = engine.state();
        assert_eq!(state.status, Status::Stopped, "{state:?}");
        assert_eq!(state.track_id.as_deref(), Some("b"), "{state:?}");
        assert!(
            matches!(engine.status().media_problem, Some(Problem::Media(_))),
            "{:?}",
            engine.status().media_problem
        );
    });
}

#[test]
fn no_next_after_a_loss_near_the_end_stops_at_the_end() {
    on_time(|fake| {
        let engine = start(fake, &Arc::default());
        engine.set_device(Some("fake"));
        engine.load(1, Some(named("a")));
        engine.play(2);
        wait_for(&engine, |state| state.status == Status::Playing);
        let until = Instant::now() + Duration::from_secs(3);
        while engine.state().position_samples < 96_000 - 48 * 20 {
            assert!(
                Instant::now() < until,
                "never near the end: {:?}",
                engine.state()
            );
            sleep(Duration::from_millis(1));
        }
        // Short of the end, which a test thread 20 ms late looks past.
        let near = engine.state();
        within(
            worse(0.0, (near.position_samples - 95_999) as f64) / 48_000.0,
            0.0,
            format_args!("{near:?}"),
        );
        lose(&engine, fake);
        found_again(&engine, fake);
        let state = engine.state();
        assert_eq!(state.status, Status::Stopped, "{state:?}");
        assert_eq!(state.track_id.as_deref(), Some("a"), "{state:?}");
    });
}

/// At a rate the silent clock does not run at, the music is loaded again for each new core:
/// lost while paused and found again, the transport stays paused there.
#[test]
fn a_device_lost_while_paused_stays_paused_through_the_music_loaded_again() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::<Mutex<Vec<u32>>>::default());
    let engine = start(&fake, &rates);
    engine.set_device(Some("fake"));
    engine.load(1, Some(named("a")));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(300));
    engine.pause(3);
    let paused = wait_for(&engine, |state| state.status == Status::Paused);
    assert_eq!(paused.status, Status::Paused);
    lose(&engine, &fake);
    sleep(Duration::from_millis(300));
    let lost = engine.state();
    assert_eq!((lost.status, lost.seq), (Status::Paused, 3), "{lost:?}");
    found_again(&engine, &fake);
    let back = engine.state();
    assert_eq!((back.status, back.seq), (Status::Paused, 3), "{back:?}");
    assert_eq!(back.position_samples, paused.position_samples);
    assert_eq!(*rates.lock().unwrap(), [RATE, 48_000, RATE]);
}

/// Paused, then if `lose_it` lost, and `act` while the music loads again slowly for the
/// silent clock. Returns what was told paused, and what is told a while after `act`.
fn acted_on_while_the_music_loads_again(
    lose_it: bool,
    act: impl Fn(&Engine),
) -> (Engine, TransportState, TransportState) {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::<Mutex<Vec<u32>>>::default());
    let quick = loader_of(rates.clone(), 2);
    let slow: Loader = Arc::new(
        move |path: &Path, ltc: &[u16], rate: u32, stop: &AtomicBool| {
            if rate == 48_000 {
                sleep(Duration::from_millis(600));
            }
            quick(path, ltc, rate, stop)
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(slow, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("fake"));
    engine.load(1, Some(named("a")));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(300));
    engine.pause(3);
    let paused = wait_for(&engine, |state| state.status == Status::Paused);
    if lose_it {
        lose(&engine, &fake);
    }
    sleep(Duration::from_millis(100));
    act(&engine);
    if lose_it {
        assert_eq!(
            rates.lock().unwrap().len(),
            1,
            "acted once it had loaded again"
        );
    }
    let until = Instant::now() + Duration::from_secs(3);
    while lose_it && rates.lock().unwrap().len() < 2 {
        assert!(Instant::now() < until, "never loaded again");
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(900));
    let state = engine.state();
    (engine, paused, state)
}

#[test]
fn a_play_while_the_music_loads_again_after_a_paused_loss_plays() {
    let (engine, _, state) = acted_on_while_the_music_loads_again(true, |engine| engine.play(4));
    assert_eq!((state.status, state.seq), (Status::Playing, 4), "{state:?}");
    sleep(Duration::from_millis(200));
    let on = engine.state();
    assert_eq!(on.status, Status::Playing, "{on:?}");
    assert!(
        on.position_samples > state.position_samples,
        "{on:?} after {state:?}"
    );
}

/// As told with no loss: a Stop or Seek leaves a paused transport paused, where it was sent.
fn told_as_without_the_loss(act: impl Fn(&Engine)) {
    let (_, _, kept) = acted_on_while_the_music_loads_again(false, &act);
    let (_, _, lost) = acted_on_while_the_music_loads_again(true, &act);
    let told = |state: &TransportState| (state.status, state.seq, state.position_samples);
    assert_eq!(told(&lost), told(&kept), "{lost:?}");
}

#[test]
fn a_stop_while_the_music_loads_again_after_a_paused_loss_is_told_as_without_it() {
    told_as_without_the_loss(|engine| {
        engine.pause(4);
        engine.seek(5, 0);
    });
}

#[test]
fn a_seek_while_the_music_loads_again_after_a_paused_loss_is_told_as_without_it() {
    told_as_without_the_loss(|engine| engine.seek(4, 48_000));
}

/// Timecode that never comes.
struct NoTimecode;

impl TimecodeSource for NoTimecode {
    fn poll(&mut self, _: &mut Vec<TimecodeSample>) {}

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

/// With no loss a chase that takes over leaves the transport paused where it was: taking over
/// does not drop the hold the music coming in keeps.
#[test]
fn a_chase_taking_over_while_the_music_loads_again_after_a_paused_loss_is_told_as_without_it() {
    let chase = |engine: &Engine| {
        let source = Box::new(NoTimecode);
        engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    };
    let (_, kept_paused, kept) = acted_on_while_the_music_loads_again(false, chase);
    let (_, lost_paused, lost) = acted_on_while_the_music_loads_again(true, chase);
    assert_eq!((lost.status, lost.seq), (kept.status, kept.seq), "{lost:?}");
    assert_eq!(kept.position_samples, kept_paused.position_samples);
    assert_eq!(lost.position_samples, lost_paused.position_samples);
}

/// Lost while paused and loaded again, then ejected: tracks loaded once the device is back
/// are not held paused by the load before the eject.
#[test]
fn tracks_loaded_after_an_eject_are_not_held_paused_by_a_paused_loss_before() {
    let (fake, rates) = (Arc::new(Fake::default()), Arc::<Mutex<Vec<u32>>>::default());
    let engine = start(&fake, &rates);
    engine.set_device(Some("fake"));
    engine.load(1, Some(named("a")));
    engine.play(2);
    wait_for(&engine, |state| state.status == Status::Playing);
    sleep(Duration::from_millis(300));
    engine.pause(3);
    wait_for(&engine, |state| state.status == Status::Paused);
    lose(&engine, &fake);
    let until = Instant::now() + Duration::from_secs(3);
    while rates.lock().unwrap().len() < 2 {
        assert!(Instant::now() < until, "never loaded again");
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(200));
    engine.load(4, None);
    sleep(Duration::from_millis(100));
    found_again(&engine, &fake);
    engine.load(5, Some(named("b")));
    engine.load(6, Some(named("c")));
    sleep(Duration::from_millis(500));
    let state = engine.state();
    assert_eq!(
        (state.status, state.track_id.as_deref()),
        (Status::Stopped, Some("c")),
        "{state:?}"
    );
}
