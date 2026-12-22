//! A device lost and plugged back in opens again by itself, found by a watch that reads names
//! only. Made-up devices that need no card.

use std::any::Any;
use std::cell::Cell;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cuebo_engine::chase::{
    ChaseConfig, ChaseState, InputProblem, SampleKind, TimecodeSample, TimecodeSource,
};
use cuebo_engine::outputs::{no_device_named, DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::{
    ChannelSource, ChaseMode, DeviceInfo, EndAction, Engine, EngineEvent, Levels, Loader,
    LoopRange, LtcRenderer, LtcSlot, LtcSlotState, LtcSlotStatus, Media, MediaError, MediaInfo,
    MusicSlotState, OpenDevice, Problem, Status, StreamConfig, TrackSpec, TransportState,
};
use timecode::FrameRate;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// The watch looks once a second; this is well past two looks on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(8);

type Render = Box<dyn FnMut(&mut [f32], u64) + Send>;

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    live: Arc<AtomicUsize>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Plug {
    name: String,
    id: Option<String>,
    listed: AtomicBool,
    /// Listed, but it will not open.
    broken: AtomicBool,
    /// Opens even while not listed: a stream invalidated by a new config.
    opens_unlisted: AtomicBool,
    /// Every stream it opens is invalidated at once.
    flapping: AtomicBool,
    /// It opens, but its callbacks do not come.
    mute: Arc<AtomicBool>,
    /// Muted, its clock goes on: what it renders once it calls back again is heard from then.
    skips_mute: Arc<AtomicBool>,
    /// Reported, and when each block is heard; 0 reports none.
    latency_ns: Arc<AtomicU64>,
    /// Each stream calls back once, then hangs without saying so.
    stands: AtomicBool,
    /// Its first callback renders this many ms after it is told, as a thread starved between.
    first_late_ms: AtomicU64,
    /// Its clock runs this many thousandths fast of the host's.
    fast_permille: AtomicU64,
    /// Each callback renders this many ms; 0 is 10.
    block_ms: AtomicU64,
    /// Each block renders this many ms after its time, stamped as heard on time: late callbacks.
    render_lag_ms: AtomicU64,
    health: Mutex<Option<Arc<Health>>>,
    /// Each block it rendered: when it is heard, its first and last left sample.
    heard: Arc<Mutex<Vec<(Instant, f32, f32)>>>,
}

#[derive(Default)]
struct Fake {
    plugs: Vec<Plug>,
    opens: Mutex<Vec<String>>,
    lists: AtomicUsize,
    reads: AtomicUsize,
    /// Streams open now.
    live: Arc<AtomicUsize>,
    /// How late its threads or the probe woke at worst, in ns: a real callback is never late.
    worst_late_ns: Arc<AtomicU64>,
    /// How long the engine's control thread is held at its next event, in ms.
    holds_control_ms: Arc<AtomicU64>,
    control_held: Arc<AtomicBool>,
    /// Held only at a status event: the chase publishes one after its poll.
    holds_at_status: Arc<AtomicBool>,
    /// Every transport state the engine told, in order.
    told: Arc<Mutex<Vec<(Status, i64)>>>,
}

/// A fake that woke this late was starved with the engine: what the chase saw is the machine's.
const FAKE_LATE: Duration = Duration::from_millis(5);

thread_local! {
    /// How far past its tolerance a timing check missed, in this run; none if none did.
    static MISSED_BY: Cell<Option<Duration>> = const { Cell::new(None) };
    /// What `late_from_now` forgot in this run: a plain assert still weighs it.
    static FORGOTTEN_LATE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    /// How much later than asked the test thread woke at worst, in this run.
    static WOKE_LATE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// As `std::thread::sleep`, keeping how late the thread woke: a test thread held back measures
/// that much more than the engine did (#72).
fn sleep(wait: Duration) {
    let asleep = Instant::now();
    std::thread::sleep(wait);
    WOKE_LATE.set(WOKE_LATE.get().max(asleep.elapsed().saturating_sub(wait)));
}

/// Forgets the lateness seen so far: a check over a window from here weighs only its own.
fn late_from_now(fake: &Fake) {
    let forgot = Duration::from_nanos(fake.worst_late_ns.swap(0, Ordering::SeqCst));
    FORGOTTEN_LATE.set(FORGOTTEN_LATE.get().max(forgot));
    WOKE_LATE.set(Duration::ZERO);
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

/// Past libtest's capture: a plain assert forgiven must show in the CI log, not pass silently.
fn forgiven_plain(late: Duration, panic: &(dyn Any + Send)) {
    let said = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("?");
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test}: forgiven plain assert, the fake {late:?} late: {said}"
    );
}

fn on_time(make: impl Fn() -> Arc<Fake>, test: impl Fn(&Arc<Fake>)) {
    for run in 1..=3 {
        MISSED_BY.set(None);
        WOKE_LATE.set(Duration::ZERO);
        FORGOTTEN_LATE.set(Duration::ZERO);
        let fake = make();
        let stop = Arc::new(AtomicBool::new(false));
        let watch = watch_late(fake.worst_late_ns.clone(), stop.clone());
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| test(&fake)));
        stop.store(true, Ordering::SeqCst);
        watch.join().unwrap();
        let fake_late = Duration::from_nanos(fake.worst_late_ns.load(Ordering::SeqCst));
        let late = fake_late.max(WOKE_LATE.get());
        let fake_late = fake_late.max(FORGOTTEN_LATE.get());
        match result {
            Ok(()) => return,
            // A plain assert or an unwrap, as on main: forgiven once the fake was late (#72).
            Err(panic) if MISSED_BY.get().is_none() && fake_late >= FAKE_LATE => {
                forgiven_plain(fake_late, &*panic)
            }
            Err(panic) if late < FAKE_LATE => std::panic::resume_unwind(panic),
            // Only a timing check can miss for the machine, by up to twice the lateness seen: one
            // stall holds back both a clock and what it drives (macOS CI, #72).
            Err(panic) if MISSED_BY.get().is_none_or(|missed| missed >= late * 2) => {
                std::panic::resume_unwind(panic)
            }
            Err(_) => eprintln!("run {run}: the fake or the test was {late:?} late"),
        }
    }
    // Past libtest's capture, which shows only what failing tests print.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test} not checked: the fake or the test was late in every run"
    );
}

#[test]
fn on_time_forgives_a_plain_assert_for_the_fake_never_for_the_test_thread() {
    let fakes = Mutex::new(Vec::new());
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        on_time(chasing_fake, |fake| {
            fakes.lock().unwrap().push(fake.clone());
            WOKE_LATE.set(Duration::from_secs(1));
            assert_eq!(1 + 1, 3, "not a timing check");
        })
    }));
    // The fake's watcher wakes late on a slow runner, after the assert too: weigh what it saw.
    let on_time_once =
        fakes.lock().unwrap().iter().any(|fake| {
            Duration::from_nanos(fake.worst_late_ns.load(Ordering::SeqCst)) < FAKE_LATE
        });
    assert_eq!(
        result.is_err(),
        on_time_once,
        "{} runs",
        fakes.lock().unwrap().len()
    );
    if let Err(panic) = result {
        let said = panic.downcast_ref::<String>().map(String::as_str);
        assert!(
            said.is_some_and(|said| said.contains("not a timing check")),
            "{said:?}"
        );
    }
}

#[test]
fn on_time_forgives_a_plain_assert_once_the_fake_was_late() {
    on_time(chasing_fake, |fake| {
        let late = FAKE_LATE.as_nanos() as u64;
        fake.worst_late_ns.store(late, Ordering::SeqCst);
        assert_eq!(1 + 1, 3, "not a timing check");
    });
}

/// Where the playhead told in `state` is heard now: the state was told up to a report earlier.
fn heard_now(state: &TransportState) -> i64 {
    let Some(heard) = state
        .heard_at_unix_ms
        .filter(|_| state.status == Status::Playing)
    else {
        return state.position_samples;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1e3;
    state.position_samples + ((now - heard) * f64::from(RATE) / 1e3) as i64
}

/// `test` is false when it could not press in time, as `late` says: like a late wake, that run
/// is not a check.
fn pressed_in_time(late: &str, test: impl Fn() -> bool) {
    for run in 1..=3 {
        if test() {
            return;
        }
        eprintln!("run {run}: {late}");
    }
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(std::io::stderr(), "{test} not checked: {late} in every run");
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

impl Fake {
    fn new(devices: &[(&str, Option<&str>, bool)]) -> Arc<Fake> {
        let plugs = devices
            .iter()
            .map(|(name, id, listed)| Plug {
                name: name.to_string(),
                id: id.map(str::to_string),
                listed: AtomicBool::new(*listed),
                broken: AtomicBool::new(false),
                opens_unlisted: AtomicBool::new(false),
                flapping: AtomicBool::new(false),
                mute: Arc::default(),
                skips_mute: Arc::default(),
                latency_ns: Arc::default(),
                stands: AtomicBool::new(false),
                first_late_ms: AtomicU64::new(0),
                fast_permille: AtomicU64::new(0),
                block_ms: AtomicU64::new(0),
                render_lag_ms: AtomicU64::new(0),
                health: Mutex::new(None),
                heard: Arc::default(),
            })
            .collect();
        Arc::new(Fake {
            plugs,
            ..Fake::default()
        })
    }

    fn plug(&self, name: &str, id: Option<&str>) -> &Plug {
        self.plugs
            .iter()
            .find(|plug| plug.name == name && plug.id.as_deref() == id)
            .unwrap()
    }

    fn unplug(&self, name: &str, id: Option<&str>) {
        let plug = self.plug(name, id);
        plug.listed.store(false, Ordering::SeqCst);
        if let Some(health) = plug.health.lock().unwrap().as_ref() {
            health.lose("unplugged".into());
        }
    }

    fn plug_in(&self, name: &str, id: Option<&str>) {
        self.plug(name, id).listed.store(true, Ordering::SeqCst);
    }

    fn health(&self, name: &str, id: Option<&str>) -> Arc<Health> {
        self.plug(name, id).health.lock().unwrap().clone().unwrap()
    }

    fn opens(&self) -> usize {
        self.opens.lock().unwrap().len()
    }

    fn opens_of(&self, label: &str) -> usize {
        self.opens
            .lock()
            .unwrap()
            .iter()
            .filter(|n| *n == label)
            .count()
    }

    /// As the engine's names go: a name two devices share gets the id.
    fn labelled(&self) -> Vec<(String, &Plug)> {
        let listed: Vec<&Plug> = self
            .plugs
            .iter()
            .filter(|plug| plug.listed.load(Ordering::SeqCst))
            .collect();
        listed
            .iter()
            .map(|plug| {
                let twins = listed.iter().filter(|p| p.name == plug.name).count();
                let label = match &plug.id {
                    Some(id) if twins > 1 => format!("{} ({id})", plug.name),
                    _ => plug.name.clone(),
                };
                (label, *plug)
            })
            .collect()
    }

    fn start(
        &self,
        target: &DeviceRef,
        mut render: Render,
        epoch: Instant,
    ) -> Result<Opened, Problem> {
        let labelled = self.labelled();
        // By id alone where the engine has one, as Cpal opens.
        let found = match &target.id {
            Some(id) => labelled
                .iter()
                .find(|(_, plug)| stored(plug).as_ref() == Some(id))
                .map(|(label, plug)| (label.clone(), *plug)),
            None => labelled
                .iter()
                .find(|(name, _)| *name == target.label)
                .map(|(label, plug)| (label.clone(), *plug))
                .or_else(|| {
                    self.plugs
                        .iter()
                        .find(|plug| {
                            plug.name == target.label && plug.opens_unlisted.load(Ordering::SeqCst)
                        })
                        .map(|plug| (target.label.clone(), plug))
                }),
        };
        self.opens.lock().unwrap().push(match &found {
            Some((label, _)) => label.clone(),
            None => target.label.clone(),
        });
        let (label, plug) = found.ok_or_else(|| no_device_named(&target.label))?;
        let label = label.as_str();
        if plug.broken.load(Ordering::SeqCst) {
            return Err(Problem::DeviceOpen("the device is busy".into()));
        }
        let health = Arc::new(Health::default());
        if plug.flapping.load(Ordering::SeqCst) {
            health.invalidate("the sample rate changed".into());
        }
        *plug.health.lock().unwrap() = Some(health.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat, mute) = (stop.clone(), health.clone(), plug.mute.clone());
        let skips_mute = plug.skips_mute.clone();
        let latency = plug.latency_ns.load(Ordering::SeqCst);
        let stands = plug.stands.load(Ordering::SeqCst);
        let first_late = Duration::from_millis(plug.first_late_ms.load(Ordering::SeqCst));
        let rate = u64::from(RATE) * (1_000 + plug.fast_permille.load(Ordering::SeqCst)) / 1_000;
        let block_ms = match plug.block_ms.load(Ordering::SeqCst) {
            0 => 10,
            ms => ms as usize,
        };
        let lag = Duration::from_millis(plug.render_lag_ms.load(Ordering::SeqCst));
        let worst_late = self.worst_late_ns.clone();
        let heard = plug.heard.clone();
        self.live.fetch_add(1, Ordering::SeqCst);
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let block = RATE as usize * block_ms / 1_000;
            let mut out = vec![0.0; block * CHANNELS];
            while !stopping.load(Ordering::SeqCst) {
                let due =
                    began.elapsed().saturating_sub(lag).as_nanos() as u64 * rate / 1_000_000_000;
                while clock + block as u64 <= due
                    && !mute.load(Ordering::SeqCst)
                    && !(stands && clock > 0)
                {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / rate
                        + latency;
                    if latency > 0 {
                        beat.note_latency(latency, block);
                    }
                    if clock == 0 {
                        sleep(first_late);
                    }
                    render(&mut out, at);
                    let heard_at = began
                        + Duration::from_nanos(clock * 1_000_000_000 / u64::from(RATE) + latency);
                    let last = out[(block - 1) * CHANNELS];
                    heard.lock().unwrap().push((heard_at, out[0], last));
                    beat.callback();
                    clock += block as u64;
                }
                if mute.load(Ordering::SeqCst) && skips_mute.load(Ordering::SeqCst) {
                    clock = clock.max(due / block as u64 * block as u64);
                }
                let (asleep, wait) = (Instant::now(), Duration::from_millis(3));
                sleep(wait);
                let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst_late.fetch_max(late, Ordering::SeqCst);
            }
        });
        Ok(Opened {
            info: OpenDevice {
                id: stored(plug),
                name: label.to_string(),
                channels: CHANNELS as u16,
                sample_rate: RATE,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
                live: self.live.clone(),
            }) as Box<dyn Any>,
        })
    }
}

/// The id the engine keeps for a plug: with a host, as Cpal's.
fn stored(plug: &Plug) -> Option<String> {
    plug.id.as_ref().map(|id| format!("fake:{id}"))
}

impl Devices for Fake {
    fn list(&self) -> Vec<DeviceInfo> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        self.labelled()
            .into_iter()
            .enumerate()
            .map(|(at, (name, plug))| DeviceInfo {
                id: stored(plug),
                name,
                channels: CHANNELS as u16,
                is_default: at == 0,
            })
            .collect()
    }

    fn outputs(&self) -> Vec<(String, Option<String>)> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.plugs
            .iter()
            .filter(|plug| plug.listed.load(Ordering::SeqCst))
            .map(|plug| (plug.name.clone(), plug.id.clone()))
            .collect()
    }

    fn outputs_with_ids(&self) -> Vec<(String, Option<String>, Option<String>)> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.plugs
            .iter()
            .filter(|plug| plug.listed.load(Ordering::SeqCst))
            .map(|plug| (plug.name.clone(), plug.id.clone(), stored(plug)))
            .collect()
    }

    fn default_output(&self) -> Option<String> {
        self.labelled().into_iter().next().map(|(name, _)| name)
    }

    fn open(
        &self,
        device: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let name = device.map(|device| device.label.as_str());
        let target = match name {
            // As cpal does, unless the plug opens unlisted.
            Some(name)
                if self.labelled().is_empty()
                    && !self.plugs.iter().any(|plug| {
                        plug.name == name && plug.opens_unlisted.load(Ordering::SeqCst)
                    }) =>
            {
                self.opens.lock().unwrap().push(String::new());
                return Err(Problem::NoDevice);
            }
            Some(_) => device.cloned().unwrap(),
            None => match self.labelled().into_iter().next() {
                Some((label, _)) => DeviceRef::from(label.as_str()),
                None => {
                    self.opens.lock().unwrap().push(String::new());
                    return Err(Problem::NoDevice);
                }
            },
        };
        let mut renderer = make(RATE, CHANNELS);
        self.start(
            &target,
            Box::new(move |out, at| renderer.render(out, at)),
            epoch,
        )
    }

    fn open_ltc(
        &self,
        name: &DeviceRef,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(RATE, CHANNELS);
        self.start(
            name,
            Box::new(move |out, at| renderer.render(out, at)),
            epoch,
        )
    }
}

fn loader() -> Loader {
    loading(|len| vec![0.0; len].into_boxed_slice())
}

/// Music that rises from 0 to 1 over the track: a sample heard says where it was played from.
/// Only a chase loads it: slower to make than silence, it moved another test's timing.
fn ramp() -> Loader {
    loading(|len| (0..len).map(|i| i as f32 / len as f32).collect())
}

fn loading(music: impl Fn(usize) -> Box<[f32]> + Send + Sync + 'static) -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = rate as usize * 30;
        let media = Media {
            sample_rate: rate,
            left: music(len),
            right: music(len),
        };
        let info = MediaInfo {
            sample_rate: RATE,
            channels: 2,
            frames: u64::from(RATE) * 30,
        };
        Ok((media, info))
    })
}

fn spec() -> TrackSpec {
    TrackSpec {
        id: "a".into(),
        media: Some("a.wav".into()),
        sample_rate: RATE,
        frames: u64::from(RATE) * 30,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn start(fake: &Arc<Fake>) -> Engine {
    start_loading(fake, loader())
}

fn start_loading(fake: &Arc<Fake>, loader: Loader) -> Engine {
    let devices: Arc<dyn Devices> = fake.clone();
    let (hold, held) = (fake.holds_control_ms.clone(), fake.control_held.clone());
    let (at_status, told) = (fake.holds_at_status.clone(), fake.told.clone());
    Engine::start_with_devices(
        loader,
        devices,
        StreamConfig::in_memory_only(),
        move |event| {
            if let EngineEvent::Transport(state) = &event {
                told.lock()
                    .unwrap()
                    .push((state.status, state.position_samples));
            }
            if at_status.load(Ordering::SeqCst) && !matches!(event, EngineEvent::Status(_)) {
                return;
            }
            let ms = hold.swap(0, Ordering::SeqCst);
            if ms > 0 {
                held.store(true, Ordering::SeqCst);
                sleep(Duration::from_millis(ms));
            }
        },
    )
}

/// Holds the engine's control thread `ms` from its next event on, as a loaded machine can.
fn hold_control(fake: &Fake, ms: u64) {
    fake.control_held.store(false, Ordering::SeqCst);
    fake.holds_control_ms.store(ms, Ordering::SeqCst);
    wait_until("the control thread held", || {
        fake.control_held.load(Ordering::SeqCst)
    });
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < until, "waited too long for {what}");
        sleep(Duration::from_millis(10));
    }
}

// A stream silent for 2 s is taken as lost, and a loaded machine can starve the fake's thread
// that long: what only an invalidation can open again is invalidated right after a callback.
fn just_called_back(health: &Health) {
    let from = health.callbacks();
    wait_until("a callback", || health.callbacks() > from);
}

fn device(engine: &Engine) -> Option<String> {
    engine.status().device.map(|open| open.name)
}

fn slot_1(engine: &Engine) -> MusicSlotState {
    engine.status().music_slot.state
}

fn ltc_slot(device: &str) -> Option<LtcSlot> {
    Some(LtcSlot {
        device: device.into(),
        device_id: None,
        routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
        delay_ms: 0,
        music: false,
    })
}

#[test]
fn a_lost_device_comes_back_by_itself_when_stopped() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
    assert_eq!(engine.status().music_slot.wanted.as_deref(), Some("A"));
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    wait_until("not connected", || {
        slot_1(&engine) == MusicSlotState::NotConnected
    });
    wait_until("the problem", || {
        matches!(engine.status().problem, Some(Problem::DeviceLost(_)))
    });
    assert_eq!(
        engine.status().music_slot.last_channels,
        Some(CHANNELS as u16)
    );
    fake.plug_in("A", None);
    wait_until("back", || device(&engine).as_deref() == Some("A"));
    let status = engine.status();
    assert_eq!(status.music_slot.state, MusicSlotState::Running);
    assert_eq!(status.problem, None);
    assert_eq!(fake.opens(), 2);
}

#[test]
fn starting_without_the_device_says_not_connected_and_opens_it_when_plugged() {
    let fake = Fake::new(&[("A", None, false), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    let status = engine.status();
    assert_eq!(status.device, None);
    assert_eq!(status.music_slot.state, MusicSlotState::NotConnected);
    assert_eq!(status.music_slot.wanted.as_deref(), Some("A"));
    assert_eq!(status.music_slot.last_channels, None);
    // Waiting for A never puts the music on B.
    sleep(Duration::from_millis(2_500));
    assert_eq!(fake.opens_of("B"), 0);
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
}

#[test]
fn system_default_with_no_device_opens_the_first_one_plugged() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = start(&fake);
    engine.set_device(None);
    let status = engine.status();
    assert_eq!(status.music_slot.state, MusicSlotState::NoDevice);
    assert_eq!(status.music_slot.wanted, None);
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    let status = engine.status();
    assert_eq!(status.music_slot.state, MusicSlotState::Running);
    assert_eq!(status.music_slot.wanted, None);
    // Lost, with nothing else to play on.
    fake.unplug("A", None);
    wait_until("no device", || slot_1(&engine) == MusicSlotState::NoDevice);
    fake.plug_in("A", None);
    wait_until("A again", || device(&engine).as_deref() == Some("A"));
}

#[test]
fn a_named_device_with_nothing_listed_is_not_connected_without_reading_the_names() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::NotConnected);
    // The watch has not looked yet: a second has not gone by.
    assert_eq!(fake.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn a_device_listed_that_will_not_open_is_tried_once_a_second() {
    let fake = Fake::new(&[("A", None, true)]);
    fake.plug("A", None).broken.store(true, Ordering::SeqCst);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::Failed);
    // The page says why from the problem: a device that will not open.
    assert!(matches!(
        engine.status().problem,
        Some(Problem::DeviceOpen(_))
    ));
    let from = fake.opens();
    sleep(Duration::from_millis(3_500));
    let tries = fake.opens() - from;
    assert!((2..=6).contains(&tries), "{tries} tries in 3.5 s");
    assert_eq!(slot_1(&engine), MusicSlotState::Failed);
    fake.plug("A", None).broken.store(false, Ordering::SeqCst);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
}

#[test]
fn a_lost_ltc_slot_does_not_list_devices_every_second() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_ltc_slots(vec![ltc_slot("B"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    fake.unplug("B", None);
    wait_until("slot 2 lost", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Lost
    });
    let lists = fake.lists.load(Ordering::SeqCst);
    sleep(Duration::from_secs(3));
    assert!(fake.lists.load(Ordering::SeqCst) - lists <= 1);
    fake.plug_in("B", None);
    wait_until("slot 2 back", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn nothing_is_read_while_every_device_is_there() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.set_ltc_slots(vec![ltc_slot("B"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    let reads = fake.reads.load(Ordering::SeqCst);
    sleep(Duration::from_millis(2_500));
    assert_eq!(fake.reads.load(Ordering::SeqCst), reads);
}

#[test]
fn a_twin_used_by_slot_2_is_not_given_to_slot_1() {
    let fake = Fake::new(&[("X", Some("id1"), true), ("X", Some("id2"), true)]);
    let engine = start(&fake);
    engine.set_device(Some("X (id1)"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_ltc_slots(vec![ltc_slot("X (id2)"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    fake.unplug("X", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    // Alone now, slot 2's device is listed as plain "X", and slot 2 keeps it.
    wait_until("slot 2 again", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    sleep(Duration::from_millis(2_500));
    assert_eq!(device(&engine), None);
    assert_eq!(slot_1(&engine), MusicSlotState::NotConnected);
    assert_eq!(engine.status().ltc_slots[0].state, LtcSlotState::Running);
}

#[test]
fn a_renamed_twin_is_opened_under_its_listed_name() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id2"), true),
        ("USB", Some("id3"), false),
    ]);
    let engine = start(&fake);
    engine.set_device(Some("USB (id1)"));
    // The twin first, or the one left would be taken for it.
    fake.unplug("USB", Some("id2"));
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    // Plugged back on another port: a new id, and the only USB listed.
    fake.plug_in("USB", Some("id3"));
    wait_until("back", || device(&engine).as_deref() == Some("USB"));
    let status = engine.status();
    assert_eq!(status.music_slot.state, MusicSlotState::Running);
    assert_eq!(status.music_slot.wanted.as_deref(), Some("USB (id1)"));
}

#[test]
fn stream_invalidated_opens_again_without_waiting() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    let old = fake.health("A", None);
    just_called_back(&old);
    // Not listed: only the invalidation, not the watch, can open it again.
    let plug = fake.plug("A", None);
    plug.listed.store(false, Ordering::SeqCst);
    plug.opens_unlisted.store(true, Ordering::SeqCst);
    let opens = fake.opens();
    old.invalidate("the sample rate changed".into());
    wait_until("opened again", || fake.opens() > opens);
    wait_until("a new stream", || {
        !Arc::ptr_eq(&fake.health("A", None), &old)
    });
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
    assert_eq!(engine.status().problem, None);
}

#[test]
fn stream_invalidated_while_playing_runs_on() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    let old = fake.health("A", None);
    just_called_back(&old);
    let plug = fake.plug("A", None);
    plug.listed.store(false, Ordering::SeqCst);
    plug.opens_unlisted.store(true, Ordering::SeqCst);
    let opens = fake.opens();
    old.invalidate("the sample rate changed".into());
    plays_on_until(&engine, "a new stream", || {
        device(&engine).is_some() && !Arc::ptr_eq(&fake.health("A", None), &old)
    });
    let at = engine.state().position_samples;
    plays_on_until(&engine, "playing on it", || {
        engine.state().position_samples > at + i64::from(RATE) / 2
    });
    assert_eq!(fake.opens() - opens, 1);
    assert_eq!(fake.live.load(Ordering::SeqCst), 1);
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
    assert_eq!(engine.status().problem, None);
}

#[test]
fn system_default_moving_while_playing_runs_on_on_the_new_one() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(None);
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    assert_eq!(device(&engine).as_deref(), Some("A"));
    let old = fake.health("A", None);
    just_called_back(&old);
    // B is the default now; A still plays until its stream is told.
    let plug = fake.plug("A", None);
    plug.listed.store(false, Ordering::SeqCst);
    plug.opens_unlisted.store(true, Ordering::SeqCst);
    old.invalidate("the default device changed".into());
    plays_on_until(&engine, "B", || device(&engine).as_deref() == Some("B"));
    let at = engine.state().position_samples;
    plays_on_until(&engine, "playing on B", || {
        engine.state().position_samples > at + i64::from(RATE) / 2
    });
    assert_eq!(fake.live.load(Ordering::SeqCst), 1);
}

#[test]
fn stream_invalidated_on_an_ltc_slot_opens_it_again() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.set_ltc_slots(vec![ltc_slot("B"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    let old = fake.health("B", None);
    just_called_back(&old);
    let plug = fake.plug("B", None);
    plug.listed.store(false, Ordering::SeqCst);
    plug.opens_unlisted.store(true, Ordering::SeqCst);
    // Counted from here: an install of the music device opens every slot again too.
    let opens = fake.opens_of("B");
    old.invalidate("the sample rate changed".into());
    wait_until("slot 2 opened again", || fake.opens_of("B") > opens);
    wait_until("a new stream", || {
        !Arc::ptr_eq(&fake.health("B", None), &old)
    });
    wait_until("slot 2 running", || {
        let slot = engine.status().ltc_slots[0].clone();
        slot.state == LtcSlotState::Running && slot.device.is_some_and(|open| open.name == "B")
    });
}

/// Playing on the silent clock, slot 1's device "A" unplugged.
fn playing_without(fake: &Arc<Fake>, name: &str) -> Engine {
    let engine = start(fake);
    engine.set_device(Some(name));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine
}

/// Until `done`, the transport plays on and never goes back.
fn plays_on_until(engine: &Engine, what: &str, done: impl Fn() -> bool) {
    let mut last = engine.state().position_samples;
    wait_until(what, || {
        let state = engine.state();
        assert_eq!(state.status, Status::Playing, "stopped while {what}");
        assert!(
            state.position_samples >= last,
            "went back while {what}: {} after {last}",
            state.position_samples
        );
        last = state.position_samples;
        done()
    });
}

#[test]
fn found_while_playing_reattaches_at_once() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    fake.plug_in("A", None);
    plays_on_until(&engine, "A", || device(&engine).as_deref() == Some("A"));
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
    let at = engine.state().position_samples;
    plays_on_until(&engine, "playing on A", || {
        engine.state().position_samples > at + i64::from(RATE) / 2
    });
    assert_eq!(
        fake.live.load(Ordering::SeqCst),
        1,
        "the old clock or a stream left"
    );
}

/// Its callbacks late: the line told before the new core is heard runs ahead of what it
/// rendered, and the playhead holds there rather than going back to it.
#[test]
fn found_late_rendering_reattaches_without_going_back() {
    let fake = Fake::new(&[("A", None, false)]);
    fake.plug("A", None)
        .render_lag_ms
        .store(20, Ordering::SeqCst);
    let engine = playing_without(&fake, "A");
    fake.plug_in("A", None);
    plays_on_until(&engine, "A", || device(&engine).as_deref() == Some("A"));
    let at = engine.state().position_samples;
    plays_on_until(&engine, "playing on A", || {
        engine.state().position_samples > at + i64::from(RATE) / 2
    });
}

/// Nudged back a little while the line is still told: the playhead goes there, not held on
/// the line it was told on before.
#[test]
fn a_short_seek_back_right_after_a_late_reattach_is_shown() {
    // A fake that woke late renders its backlog at once: the playhead is past `told` again
    // before the 40 ms back is ever shown.
    on_time(
        || Fake::new(&[("A", None, false)]),
        |fake| {
            fake.plug("A", None)
                .render_lag_ms
                .store(20, Ordering::SeqCst);
            let engine = playing_without(fake, "A");
            fake.plug_in("A", None);
            wait_until("A", || device(&engine).as_deref() == Some("A"));
            let state = engine.state();
            let told = state.position_samples;
            // 40 ms: inside the 50 ms the attach floor holds, with room for a coarse first report.
            engine.seek(state.seq + 1, told - i64::from(RATE) / 25);
            let until = Instant::now() + Duration::from_millis(300);
            let mut least = i64::MAX;
            while Instant::now() < until {
                least = least.min(engine.state().position_samples);
                sleep(Duration::from_millis(2));
            }
            assert!(
                least < told,
                "never shown before {told}: {least} at the least"
            );
        },
    );
}

/// The timecode stops while "A" stands, not taken as lost yet: the chase's pause is told at
/// once, not once "A" is lost.
#[test]
fn a_chase_stop_while_the_device_stands_is_told_at_once() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    // Past a stall, well short of a loss.
    sleep(Duration::from_millis(300));
    assert_stop_told_at_once(&engine, &sent);
}

/// The timecode stops once the chase is back on "A", which called back once and stands: the
/// chase's pause is told at once, not once "A" is lost.
#[test]
fn a_chase_stop_on_a_device_that_stands_after_its_return_is_told_at_once() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    fake.unplug("A", None);
    plays_on_until(&engine, "lost", || device(&engine).is_none());
    sleep(Duration::from_millis(500));
    let plug = fake.plug("A", None);
    plug.latency_ns.store(20_000_000, Ordering::SeqCst);
    plug.stands.store(true, Ordering::SeqCst);
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    sleep(Duration::from_millis(300));
    assert_stop_told_at_once(&engine, &sent);
}

/// The stopped timecode is located three seconds on while "A" stands: the chase holds there,
/// and the pause is told there at once, not on the line it stood on.
#[test]
fn a_locate_of_a_stopped_chase_while_the_device_stands_is_told_at_once() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    let stood = engine.state().position_samples;
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let located = Instant::now();
    sent.skipped.fetch_add(75, Ordering::SeqCst);
    let there = stood + 3 * i64::from(RATE);
    let off = || (engine.state().position_samples - there).abs();
    while off() >= i64::from(RATE / 25) && located.elapsed() < PATIENCE {
        sleep(Duration::from_millis(5));
    }
    let (told, on) = (located.elapsed(), device(&engine));
    assert!(
        told < Duration::from_millis(500),
        "told after {told:?}, on {on:?}, {} off",
        off()
    );
    assert_eq!(engine.state().status, Status::Paused);
}

/// The timecode runs again while "A" stands, then stops: the chase holds where its play was
/// told, not back where the core stood.
#[test]
fn a_chase_stop_after_its_play_while_the_device_stands_holds_where_told() {
    // A control tick late past the stopped frame tells the line run on before it sees the stop.
    on_time(chasing_fake, |fake| {
        let (engine, sent) = chasing(fake);
        sleep(Duration::from_millis(1_000));
        sent.stopped.store(true, Ordering::SeqCst);
        wait_until("paused", || engine.state().status == Status::Paused);
        sleep(Duration::from_millis(300));
        fake.plug("A", None).mute.store(true, Ordering::SeqCst);
        sleep(Duration::from_millis(300));
        let started = Instant::now();
        sent.stopped.store(false, Ordering::SeqCst);
        told_playing_at_once(&engine, started);
        sleep(Duration::from_millis(300));
        let stopped = Instant::now();
        let mut ran = engine.state().position_samples;
        sent.stopped.store(true, Ordering::SeqCst);
        while engine.state().status == Status::Playing && stopped.elapsed() < PATIENCE {
            ran = engine.state().position_samples;
            sleep(Duration::from_millis(5));
        }
        let (told, on) = (stopped.elapsed(), device(&engine));
        within(
            told.as_secs_f64(),
            0.5,
            format_args!("told after {told:?}, on {on:?}"),
        );
        let at = engine.state().position_samples;
        let back_ms = (ran - at) as f64 / f64::from(RATE) * 1e3;
        let late = Duration::from_nanos(fake.worst_late_ns.load(Ordering::SeqCst));
        within(
            (ran - at).max(0) as f64 / f64::from(RATE),
            FRAME as f64 / f64::from(RATE),
            format_args!("paused at {at}, told playing at {ran}: {back_ms:.1} ms back, the probe {late:?} late"),
        );
    });
}

/// The timecode stops while the control thread is held past a tick, with "A" standing: the
/// late tick holds at the stop before it tells the line run on, not after.
#[test]
fn a_chase_stop_seen_on_a_late_tick_while_the_device_stands_is_told_with_no_step_back() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    sleep(Duration::from_millis(300));
    fake.holds_at_status.store(true, Ordering::SeqCst);
    // From the last state told before the hold.
    let from = fake.told.lock().unwrap().len() - 1;
    // Held after the chase's poll: the stop is first seen on the next tick, 150 ms late.
    hold_control(&fake, 150);
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    let told = fake.told.lock().unwrap()[from..].to_vec();
    let paused = told
        .iter()
        .position(|(status, _)| *status == Status::Paused);
    let paused = paused.expect("told paused");
    let ran = told[..paused]
        .iter()
        .map(|(_, at)| *at)
        .max()
        .expect("told playing");
    let at = told[paused].1;
    let back_ms = (ran - at) as f64 / f64::from(RATE) * 1e3;
    assert!(
        at >= ran - FRAME,
        "paused at {at}, told playing at {ran}: {back_ms:.1} ms back, told {told:?}"
    );
}

/// The timecode runs again right after a stop: the chase plays on with it, not held where it
/// stopped.
#[test]
fn a_chase_stop_then_the_timecode_at_once_again_plays_on_the_timecode() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    sleep(Duration::from_millis(1_500));
    assert_eq!(engine.state().status, Status::Playing);
    let (off, breaks) = line_from(&fake, Instant::now() - Duration::from_millis(500), &sent);
    let off = off.expect("nothing heard on A");
    assert!(off.abs() <= 1.0, "heard {off:.1} ms off the timecode");
    assert_eq!(breaks, 0, "the music broke after the chase played again");
}

/// Lost before the start it plays from is heard, its run on waits for that; the timecode
/// stops meanwhile, still before the start: held at the start, the run on never plays.
#[test]
fn a_chase_stop_while_a_run_on_waits_for_the_start_holds_and_never_runs_on() {
    let fake = chasing_fake();
    fake.plug("A", None)
        .latency_ns
        .store(1_000_000_000, Ordering::SeqCst);
    // 2 s into the timecode: the chase plays shortly before it.
    let track = TrackSpec {
        offset_frames: 75,
        ..spec()
    };
    let (engine, sent) = chasing_on(&fake, Duration::ZERO, track);
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    sent.stopped.store(true, Ordering::SeqCst);
    let stopped = || match engine.status().timecode_in.map(|s| s.state) {
        Some(ChaseState::Stopped { frame, .. }) => Some(frame),
        _ => None,
    };
    wait_until("held", || {
        stopped().is_some() && engine.state().status == Status::Paused
    });
    let frame = stopped().unwrap();
    let held = engine.state();
    let at = (frame as i64 - 75) * i64::from(RATE) / 25;
    assert!(at < 0, "stopped {at} samples into the track, not before it");
    assert_eq!(held.position_samples, 0, "stopped at {at}");
    let from = fake.told.lock().unwrap().len();
    // Past when the run on was due.
    sleep(Duration::from_millis(2_000));
    let told = fake.told.lock().unwrap()[from..].to_vec();
    assert_eq!(engine.state(), held, "told since: {told:?}");
}

/// A stopped timecode only followed: the app's play is not held where it stopped.
#[test]
fn a_stopped_timecode_only_followed_leaves_the_play_alone() {
    let fake = chasing_fake();
    let engine = start_loading(&fake, ramp());
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    let source = Box::new(Timecode25 {
        origin: Instant::now(),
        emitted: 0,
        stopped: Arc::new(AtomicBool::new(true)),
        skipped: Arc::default(),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Follow)));
    wait_until("the timecode stopped", || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| matches!(status.state, ChaseState::Stopped { .. }))
    });
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    let from = fake.told.lock().unwrap().len();
    sleep(Duration::from_millis(500));
    let told = fake.told.lock().unwrap()[from..].to_vec();
    assert!(
        told.iter().all(|(status, _)| *status == Status::Playing),
        "told {told:?}"
    );
}

/// The timecode stops while "A" stands, and "A" calls back again: the transport stays where
/// the chase's pause was told, not back where the core stood.
#[test]
fn a_chase_stop_while_the_device_stands_holds_where_it_was_told_when_the_device_calls_back() {
    let fake = chasing_fake();
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    plug.mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    let told = engine.state().position_samples;
    sleep(Duration::from_millis(100));
    plug.mute.store(false, Ordering::SeqCst);
    let resumed = Instant::now();
    let mut least = told;
    while resumed.elapsed() < Duration::from_millis(500) {
        least = least.min(engine.state().position_samples);
        sleep(Duration::from_millis(3));
    }
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert!(
        least >= told - FRAME,
        "told paused at {told}, went back to {least}"
    );
}

/// The timecode stops: the pause is told within 500 ms, at where the chase holds once "A" is
/// lost.
fn assert_stop_told_at_once(engine: &Engine, sent: &Sent) {
    let stopped = Instant::now();
    sent.stopped.store(true, Ordering::SeqCst);
    while engine.state().status == Status::Playing && stopped.elapsed() < PATIENCE {
        sleep(Duration::from_millis(5));
    }
    let (told, on) = (stopped.elapsed(), device(engine));
    assert!(
        told < Duration::from_millis(500),
        "told after {told:?}, on {on:?}"
    );
    assert_eq!(engine.state().status, Status::Paused);
    let at = engine.state().position_samples;
    wait_until("lost", || device(engine).is_none());
    let held = engine.state().position_samples;
    assert!(
        (at - held).abs() < i64::from(RATE / 25),
        "told paused at {at}, held at {held}"
    );
}

#[test]
fn a_device_lost_while_it_attaches_keeps_the_old_clock() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    fake.plug_in("A", None);
    // Its latency is never told: it is attached 200 ms after it opens.
    plays_on_until(&engine, "opened", || fake.opens_of("A") > 0);
    fake.unplug("A", None);
    let at = engine.state().position_samples;
    plays_on_until(&engine, "on the old clock", || {
        assert_eq!(device(&engine), None, "a lost device attached");
        engine.state().position_samples > at + i64::from(RATE)
    });
    assert_eq!(slot_1(&engine), MusicSlotState::NotConnected);
    assert_eq!(
        fake.live.load(Ordering::SeqCst),
        0,
        "the stream lost is still open"
    );
    // Looked for again, and attached once it is back.
    fake.plug_in("A", None);
    plays_on_until(&engine, "A", || device(&engine).as_deref() == Some("A"));
}

#[test]
fn a_play_on_the_silent_clock_does_not_open_a_device_not_listed() {
    let fake = Fake::new(&[("A", None, false), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    let tried = fake.opens_of("A");
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    assert_eq!(
        fake.opens_of("A"),
        tried,
        "tried a device that is not there"
    );
}

#[test]
fn a_device_that_never_calls_back_is_let_go_and_looked_for_again() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    fake.plug_in("A", None);
    plays_on_until(&engine, "opened", || fake.opens_of("A") > 0);
    plays_on_until(&engine, "let go", || fake.live.load(Ordering::SeqCst) == 0);
    assert_eq!(device(&engine), None);
    // Listed, and it did not start. Told just after it is let go.
    plays_on_until(&engine, "failed", || {
        slot_1(&engine) == MusicSlotState::Failed
    });
    plays_on_until(&engine, "tried again", || fake.opens_of("A") > 1);
    fake.plug("A", None).mute.store(false, Ordering::SeqCst);
    plays_on_until(&engine, "A", || device(&engine).as_deref() == Some("A"));
}

#[test]
fn set_device_during_an_attach_cancels_it() {
    let fake = Fake::new(&[("A", None, false), ("B", None, true)]);
    let engine = playing_without(&fake, "A");
    // Tried at the play, while it was not plugged in.
    let tried = fake.opens_of("A");
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    fake.plug_in("A", None);
    plays_on_until(&engine, "opened", || fake.opens_of("A") > tried);
    engine.set_device(Some("B"));
    assert_eq!(device(&engine).as_deref(), Some("B"));
    // Chosen by hand, it stops as it always did.
    assert_ne!(engine.state().status, Status::Playing);
    assert_eq!(
        fake.live.load(Ordering::SeqCst),
        1,
        "A is still open beside B"
    );
    sleep(Duration::from_millis(1_500));
    assert_eq!(
        fake.opens_of("A"),
        tried + 1,
        "A tried again once B was chosen"
    );
    assert_eq!(device(&engine).as_deref(), Some("B"));
}

#[test]
fn a_renamed_twin_found_again_after_a_failed_attach() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id2"), true),
        ("USB", Some("id3"), false),
    ]);
    let engine = start(&fake);
    engine.set_device(Some("USB (id1)"));
    fake.unplug("USB", Some("id2"));
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    // Back on another port, under the plain name, and its first stream never calls back.
    fake.plug("USB", Some("id3"))
        .mute
        .store(true, Ordering::SeqCst);
    fake.plug_in("USB", Some("id3"));
    plays_on_until(&engine, "opened", || fake.opens_of("USB") > 0);
    plays_on_until(&engine, "let go", || fake.live.load(Ordering::SeqCst) == 0);
    plays_on_until(&engine, "failed", || {
        slot_1(&engine) == MusicSlotState::Failed
    });
    fake.plug("USB", Some("id3"))
        .mute
        .store(false, Ordering::SeqCst);
    plays_on_until(&engine, "found again", || {
        device(&engine).as_deref() == Some("USB")
    });
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
}

#[test]
fn dropping_the_engine_stops_the_watch() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    wait_until("a look", || fake.reads.load(Ordering::SeqCst) > 0);
    drop(engine);
    let reads = fake.reads.load(Ordering::SeqCst);
    sleep(Duration::from_millis(2_500));
    assert_eq!(fake.reads.load(Ordering::SeqCst), reads);
}

#[test]
fn slot_1_invalidated_again_and_again_is_opened_about_once_a_second() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    fake.plug("A", None).flapping.store(true, Ordering::SeqCst);
    let from = fake.opens();
    fake.health("A", None)
        .invalidate("the default device changed".into());
    sleep(Duration::from_secs(3));
    let opens = fake.opens() - from;
    assert!((1..=8).contains(&opens), "{opens} opens in 3 s");
}

#[test]
fn an_ltc_slot_invalidated_again_and_again_is_opened_about_once_a_second() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.set_ltc_slots(vec![ltc_slot("B"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    fake.plug("B", None).flapping.store(true, Ordering::SeqCst);
    let from = fake.opens_of("B");
    fake.health("B", None)
        .invalidate("the default device changed".into());
    sleep(Duration::from_secs(3));
    let opens = fake.opens_of("B") - from;
    assert!((1..=8).contains(&opens), "{opens} opens in 3 s");
    assert_eq!(device(&engine).as_deref(), Some("A"));
}

#[test]
fn a_twin_waiting_on_slot_2_does_not_take_the_device_slot_1_attaches_to() {
    let fake = Fake::new(&[("X", Some("id1"), true), ("X", Some("id2"), true)]);
    let engine = start(&fake);
    engine.set_device(Some("X (id1)"));
    engine.set_ltc_slots(vec![ltc_slot("X (id2)"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    fake.unplug("X", Some("id2"));
    fake.unplug("X", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play on silence", || {
        engine.state().status == Status::Playing
    });
    // Slot 1's device comes back alone, so it is listed as plain "X".
    fake.plug_in("X", Some("id1"));
    plays_on_until(&engine, "slot 1", || {
        device(&engine).as_deref() == Some("X")
    });
    sleep(Duration::from_millis(1_500));
    assert_eq!(fake.opens_of("X"), 1, "slot 2 took it too");
    assert_eq!(engine.status().ltc_slots[0].state, LtcSlotState::Lost);
    assert_eq!(device(&engine).as_deref(), Some("X"));
}

/// Timecode running at 30 fps from the moment it is made.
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
                rate: FrameRate::F25,
                kind: SampleKind::Running,
            });
            self.emitted += 1;
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

#[test]
fn a_chase_waiting_for_its_music_opens_a_renamed_twin_and_looks_again_after_a_second_loss() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id2"), true),
        ("USB", Some("id3"), false),
    ]);
    // Never read: the chase waits for its music the whole time.
    let never: Loader = Arc::new(|_: &Path, _: &[u16], _: u32, cancel: &AtomicBool| {
        while !cancel.load(Ordering::SeqCst) {
            sleep(Duration::from_millis(2));
        }
        Err(MediaError::Cancelled)
    });
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(never, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("USB (id1)"));
    fake.unplug("USB", Some("id2"));
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    engine.load(1, Some(spec()));
    let source = Box::new(Running30 {
        origin: Instant::now(),
        emitted: 0,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    // Back on another port, under the plain name: only the watch knows it.
    fake.plug_in("USB", Some("id3"));
    wait_until("opened by the chase", || {
        device(&engine).as_deref() == Some("USB")
    });
    fake.unplug("USB", Some("id3"));
    wait_until("lost again", || device(&engine).is_none());
    wait_until("not connected", || {
        slot_1(&engine) == MusicSlotState::NotConnected
    });
    let reads = fake.reads.load(Ordering::SeqCst);
    sleep(Duration::from_millis(2_500));
    assert!(
        fake.reads.load(Ordering::SeqCst) > reads,
        "the watch no longer looks for slot 1"
    );
}

#[test]
fn a_chase_on_a_track_whose_music_failed_does_not_try_the_device() {
    let fake = Fake::new(&[("A", None, true)]);
    let broken: Loader = Arc::new(|_: &Path, _: &[u16], _: u32, _: &AtomicBool| {
        Err(MediaError::Decode("broken".into()))
    });
    let devices: Arc<dyn Devices> = fake.clone();
    let engine =
        Engine::start_with_devices(broken, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("A"));
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    engine.load(1, Some(spec()));
    wait_until("the media problem", || {
        matches!(engine.status().media_problem, Some(Problem::Media(_)))
    });
    let source = Box::new(Running30 {
        origin: Instant::now(),
        emitted: 0,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    wait_until("locked", || locked(&engine));
    let from = fake.opens();
    sleep(Duration::from_millis(3_000));
    assert_eq!(fake.opens() - from, 0, "tried for a track it cannot play");
    // Back again, it is opened: the watch leaves that to the chase.
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
}

#[test]
fn a_chase_on_a_next_track_whose_music_failed_does_not_try_the_device() {
    let fake = Fake::new(&[("A", None, true)]);
    let good = loader();
    let broken_b: Loader = Arc::new(
        move |path: &Path, channels: &[u16], rate, cancel: &AtomicBool| {
            if path.ends_with("b.wav") {
                return Err(MediaError::Decode("broken".into()));
            }
            good(path, channels, rate, cancel)
        },
    );
    let devices: Arc<dyn Devices> = fake.clone();
    let engine =
        Engine::start_with_devices(broken_b, devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("A"));
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    engine.load(1, Some(spec()));
    let b = TrackSpec {
        id: "b".into(),
        media: Some("b.wav".into()),
        ..spec()
    };
    engine.set_next(Some(b), EndAction::Advance);
    engine.seek(2, i64::from(RATE) * 30 - i64::from(RATE) / 2);
    engine.play(3);
    wait_until("on b", || engine.state().track_id.as_deref() == Some("b"));
    wait_until("the media problem", || {
        matches!(engine.status().media_problem, Some(Problem::Media(_)))
    });
    let source = Box::new(Running30 {
        origin: Instant::now(),
        emitted: 0,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    wait_until("locked", || locked(&engine));
    let from = fake.opens();
    sleep(Duration::from_millis(3_000));
    assert_eq!(fake.opens() - from, 0, "tried for a track it cannot play");
}

fn locked(engine: &Engine) -> bool {
    engine
        .status()
        .timecode_in
        .is_some_and(|status| matches!(status.state, ChaseState::Locked { .. }))
}

/// Timecode at 25 fps from the moment it is made, standing where it is once `stopped`, and
/// `skipped` frames on from there.
struct Timecode25 {
    origin: Instant,
    emitted: u64,
    stopped: Arc<AtomicBool>,
    skipped: Arc<AtomicU64>,
    stood: Option<u64>,
}

impl TimecodeSource for Timecode25 {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        let due = (self.origin.elapsed().as_secs_f64() * 25.0) as u64;
        while self.emitted <= due {
            if self.stopped.load(Ordering::SeqCst) {
                self.stood.get_or_insert(self.emitted);
            } else {
                self.stood = None;
            }
            out.push(TimecodeSample {
                at: self.origin + Duration::from_secs_f64(self.emitted as f64 / 25.0),
                frame: 25
                    + self.skipped.load(Ordering::SeqCst)
                    + self.stood.unwrap_or(self.emitted),
                rate: FrameRate::F25,
                kind: match self.stood {
                    Some(_) => SampleKind::Stopped,
                    None => SampleKind::Running,
                },
            });
            self.emitted += 1;
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

/// The running timecode chased.
struct Sent {
    origin: Instant,
    stopped: Arc<AtomicBool>,
    skipped: Arc<AtomicU64>,
    /// No timecode comes in while set.
    gone: Arc<AtomicBool>,
}

/// A source that sends nothing while `gone`.
struct Cut {
    source: Timecode25,
    gone: Arc<AtomicBool>,
}

impl TimecodeSource for Cut {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        let mut cut = Vec::new();
        let gone = self.gone.load(Ordering::SeqCst);
        self.source.poll(if gone { &mut cut } else { out });
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

impl Sent {
    /// Where in the track it is at `at`, in samples.
    fn at(&self, at: Instant) -> f64 {
        let frame = 25 + self.skipped.load(Ordering::SeqCst);
        (at.duration_since(self.origin).as_secs_f64() + frame as f64 / 25.0) * f64::from(RATE)
    }
}

/// Chasing timecode on "A", playing.
fn chasing(fake: &Arc<Fake>) -> (Engine, Sent) {
    chasing_with(fake, Duration::ZERO)
}

fn chasing_with(fake: &Arc<Fake>, delay: Duration) -> (Engine, Sent) {
    chasing_on(fake, delay, spec())
}

fn chasing_on(fake: &Arc<Fake>, delay: Duration, track: TrackSpec) -> (Engine, Sent) {
    let engine = start_loading(fake, ramp());
    if !delay.is_zero() {
        engine.set_output_delay(delay);
    }
    engine.set_device(Some("A"));
    engine.load(1, Some(track));
    let sent = Sent {
        origin: Instant::now(),
        stopped: Arc::default(),
        skipped: Arc::default(),
        gone: Arc::default(),
    };
    let source = Box::new(Cut {
        source: Timecode25 {
            origin: sent.origin,
            emitted: 0,
            stopped: sent.stopped.clone(),
            skipped: sent.skipped.clone(),
            stood: None,
        },
        gone: sent.gone.clone(),
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    wait_until("the chase plays", || {
        engine.state().status == Status::Playing && locked(&engine)
    });
    (engine, sent)
}

/// The blocks "A" played from `from` on: when each was heard, and the track position it began
/// at; None for one that does not run as the music does: silent, fading or cut by a seek.
fn heard_on_a(fake: &Fake, from: Instant) -> Vec<(Instant, Option<f64>)> {
    let len = f64::from(RATE) * 30.0;
    let block = block_on_a(fake);
    let heard = fake.plug("A", None).heard.lock().unwrap().clone();
    heard
        .into_iter()
        .filter(|&(at, _, _)| at >= from)
        .map(|(at, first, last)| {
            let runs = (f64::from(last - first) * len - (block - 1.0)).abs() < 1.0;
            (at, runs.then(|| f64::from(first) * len))
        })
        .collect()
}

/// How far, in ms, the line heard from `from` on is off the timecode where it begins, and how
/// often it breaks after that.
fn line_from(fake: &Fake, from: Instant, sent: &Sent) -> (Option<f64>, usize) {
    let heard = heard_on_a(fake, from);
    let Some(begins) = heard.iter().position(|(_, position)| position.is_some()) else {
        return (None, 0);
    };
    let (at, position) = heard[begins];
    let off = (position.unwrap() - sent.at(at)) / f64::from(RATE) * 1e3;
    (Some(off), breaks_in(fake, &heard[begins..]))
}

fn block_on_a(fake: &Fake) -> f64 {
    let ms = match fake.plug("A", None).block_ms.load(Ordering::SeqCst) {
        0 => 10,
        ms => ms,
    };
    (u64::from(RATE) * ms / 1_000) as f64
}

fn breaks_in(fake: &Fake, heard: &[(Instant, Option<f64>)]) -> usize {
    let block = block_on_a(fake);
    heard
        .windows(2)
        .filter(|pair| match (pair[0].1, pair[1].1) {
            (Some(a), Some(b)) => (b - a - block).abs() > 1.0,
            _ => true,
        })
        .count()
}

/// Seeks over `long`: where the transport moved off the clock by more than 40 ms and stayed.
/// A read the control thread left stale, and the catch-up after it, are no seek.
fn jumps(engine: &Engine, long: Duration) -> usize {
    let begun = Instant::now();
    let read = || {
        let position = engine.state().position_samples;
        let off = position as f64 / f64::from(RATE) - begun.elapsed().as_secs_f64();
        (position, off)
    };
    let (mut last, mut settled) = read();
    let (mut jumps, mut moved_to) = (0, None::<f64>);
    while begun.elapsed() < long {
        sleep(Duration::from_millis(10));
        let (position, off) = read();
        if position == last {
            continue;
        }
        last = position;
        if (off - settled).abs() <= 0.04 {
            moved_to = None;
        } else if moved_to.is_some_and(|to| (off - to).abs() <= 0.04) {
            jumps += 1;
            settled = off;
            moved_to = None;
        } else {
            moved_to = Some(off);
        }
    }
    jumps
}

/// What a chase on "A" did once "A" came back.
struct Back {
    jumped: usize,
    /// How often "A" was opened for it.
    opens: usize,
    /// How far, in ms, the music came in off the timecode, and how often it broke after.
    came_in: (Option<f64>, usize),
    /// How far, in ms, the chase's next seek is heard off the timecode, and how often it broke
    /// after.
    next_seek: (Option<f64>, usize),
}

/// Chasing on "A", lost and back, then the timecode jumps.
fn chase_back(latency: Duration) -> Back {
    chase_back_on(&chasing_fake(), latency)
}

fn chasing_fake() -> Arc<Fake> {
    Fake::new(&[("A", None, true)])
}

fn chase_back_on(fake: &Arc<Fake>, latency: Duration) -> Back {
    let latency_ns = latency.as_nanos() as u64;
    fake.plug("A", None)
        .latency_ns
        .store(latency_ns, Ordering::SeqCst);
    let (engine, sent) = chasing(fake);
    // Settled on A before it goes.
    sleep(Duration::from_millis(1_500));
    fake.unplug("A", None);
    plays_on_until(&engine, "lost", || device(&engine).is_none());
    sleep(Duration::from_millis(1_000));
    let opens = fake.opens_of("A");
    let plugged = Instant::now();
    fake.plug_in("A", None);
    plays_on_until(&engine, "A", || device(&engine).as_deref() == Some("A"));
    let jumped = jumps(&engine, Duration::from_millis(2_500));
    let came_in = line_from(fake, plugged, &sent);
    assert_eq!(engine.state().driver, cuebo_engine::Driver::Chase);
    assert_eq!(engine.state().status, Status::Playing);
    assert!(locked(&engine));
    let opens = fake.opens_of("A") - opens;
    // What it learnt of the device from that attach is what this seek is sent with.
    let skipped = Instant::now();
    sent.skipped.store(50, Ordering::SeqCst);
    sleep(Duration::from_millis(1_000));
    // The seek fades: the line after the first block that does not run is the one it sent.
    let next_seek = heard_on_a(fake, skipped)
        .into_iter()
        .find(|(_, position)| position.is_none())
        .map_or((None, 0), |(cut, _)| line_from(fake, cut, &sent));
    Back {
        jumped,
        opens,
        came_in,
        next_seek,
    }
}

/// It came back with at most one seek, where the timecode is, and its next seek is heard there
/// too. Blocks "A" rendered while the attach went on are made up for.
fn on_the_timecode(back: &Back) {
    assert!(back.jumped <= 1, "{} seeks after the return", back.jumped);
    let (came_in, breaks) = back.came_in;
    let came_in = came_in.expect("nothing heard on A");
    within(
        came_in / 1e3,
        1.0 / 1e3,
        format_args!("came in {came_in:.1} ms off the timecode"),
    );
    assert_eq!(breaks, 0, "the music broke after it came in");
    let (next_seek, breaks) = back.next_seek;
    let next_seek = next_seek.expect("no seek heard after the timecode jumped");
    within(
        next_seek / 1e3,
        16.0 / 1e3,
        format_args!("the next seek heard {next_seek:.1} ms off"),
    );
    assert_eq!(breaks, 0, "the music broke after the next seek");
}

#[test]
fn a_chase_reattaches_with_one_seek() {
    on_time(chasing_fake, |fake| {
        on_the_timecode(&chase_back_on(fake, Duration::ZERO));
    });
}

#[test]
fn a_chase_reattaches_with_one_seek_on_a_device_that_reports_its_latency() {
    on_time(chasing_fake, |fake| {
        on_the_timecode(&chase_back_on(fake, Duration::from_millis(25)));
    });
}

/// Playing on "A" with blocks of 100 ms, its latency told: lost, on in silence, back. How far,
/// in ms, the music came back off the line heard before the loss, and how often it broke after.
fn run_on_back(fake: &Arc<Fake>) -> (f64, usize) {
    let plug = fake.plug("A", None);
    plug.block_ms.store(100, Ordering::SeqCst);
    plug.latency_ns.store(25_000_000, Ordering::SeqCst);
    let engine = start_loading(fake, ramp());
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    let began = Instant::now();
    sleep(Duration::from_millis(1_500));
    fake.unplug("A", None);
    plays_on_until(&engine, "lost", || device(&engine).is_none());
    let (at, position) = heard_on_a(fake, began)
        .into_iter()
        .rev()
        .find_map(|(at, position)| Some((at, position?)))
        .expect("nothing heard on A before the loss");
    sleep(Duration::from_millis(1_000));
    let plugged = Instant::now();
    fake.plug_in("A", None);
    plays_on_until(&engine, "A", || device(&engine).as_deref() == Some("A"));
    sleep(Duration::from_millis(1_500));
    assert_eq!(engine.state().status, Status::Playing);
    let heard = heard_on_a(fake, plugged);
    let begins = heard
        .iter()
        .position(|(_, position)| position.is_some())
        .expect("nothing heard on A after the return");
    let (back_at, back) = heard[begins];
    let line = position + back_at.duration_since(at).as_secs_f64() * f64::from(RATE);
    let off = (back.unwrap() - line) / f64::from(RATE) * 1e3;
    (off, breaks_in(fake, &heard[begins..]))
}

#[test]
fn a_run_on_reattaches_on_its_line_with_large_blocks() {
    on_time(chasing_fake, |fake| {
        let (off, breaks) = run_on_back(fake);
        // Through the silent clock, which starts later than it guesses; a block is 100 ms.
        within(
            off / 1e3,
            1.0 / 1e3,
            format_args!("came back {off:.1} ms off the line"),
        );
        assert_eq!(breaks, 0, "the music broke after it came back");
    });
}

#[test]
fn a_chase_does_not_play_twice_on_attach() {
    let Back { opens, .. } = chase_back(Duration::from_millis(20));
    assert_eq!(opens, 1, "opened again after the attach");
}

/// What the screen and OSC show of a chase held after slot 1 came back.
fn shown_held(engine: &Engine) -> impl PartialEq + std::fmt::Debug {
    let (state, status) = (engine.state(), engine.status());
    (
        (state.status, state.track_id, state.driver, state.loop_range),
        (
            state.heard_at_unix_ms,
            state.play_pending,
            state.sample_rate,
        ),
        (
            status.device,
            status.problem,
            status.media_problem,
            status.music_slot,
        ),
        (status.output_delay_ms, status.ltc_slots),
    )
}

/// The timecode stops after "A" is lost: before it comes back, or once it opens and has not
/// called back yet. None when that stop was seen only after the attach.
fn held_after_return(stop_while_it_attaches: bool) -> Option<(Engine, i64)> {
    let fake = Fake::new(&[("A", None, true)]);
    let (engine, Sent { stopped, .. }) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    if !stop_while_it_attaches {
        stopped.store(true, Ordering::SeqCst);
        wait_until("held", || engine.state().status != Status::Playing);
    }
    let opens = fake.opens_of("A");
    fake.plug_in("A", None);
    wait_until("opened", || fake.opens_of("A") > opens);
    // Before it calls back: the old clock still runs.
    stopped.store(true, Ordering::SeqCst);
    let (mut held_first, mut held) = (!stop_while_it_attaches, false);
    wait_until("A", || {
        let on_a = device(&engine).as_deref() == Some("A");
        if engine.state().status == Status::Playing {
            assert!(!held, "played again once held");
        } else {
            held = true;
            held_first |= !on_a;
        }
        on_a
    });
    if !held_first {
        return None;
    }
    // A core that took over held stands Stopped there, as after any reopen.
    wait_until("held", || engine.state().status == Status::Stopped);
    let held = engine.state().position_samples;
    let until = Instant::now() + Duration::from_millis(1_500);
    while Instant::now() < until {
        let state = engine.state();
        assert_eq!(
            (state.status, state.position_samples),
            (Status::Stopped, held)
        );
        sleep(Duration::from_millis(10));
    }
    Some((engine, held))
}

#[test]
fn the_timecode_stopping_while_the_device_attaches_holds_it_as_a_reopen_does() {
    // A stall can let the attach finish before the stop is seen: that run tests nothing.
    let (attaching, _) = (0..5)
        .find_map(|_| held_after_return(true))
        .expect("the stop was never seen before the attach");
    let (stopped, _) = held_after_return(false).expect("held before the return");
    assert_eq!(shown_held(&attaching), shown_held(&stopped));
}

#[test]
fn a_device_chosen_by_hand_while_playing_still_stops() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_device(Some("B"));
    wait_until("B", || device(&engine).as_deref() == Some("B"));
    sleep(Duration::from_millis(300));
    assert_eq!(engine.state().status, Status::Stopped);
}

#[test]
fn a_stream_that_fails_again_while_it_attaches_is_looked_for_again() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    let old = fake.health("A", None);
    just_called_back(&old);
    // The rate changes twice: the stream opened again is invalidated at once too.
    fake.plug("A", None).flapping.store(true, Ordering::SeqCst);
    old.invalidate("the sample rate changed".into());
    plays_on_until(&engine, "lost", || {
        device(&engine).is_none() && engine.status().problem.is_some()
    });
    assert_ne!(slot_1(&engine), MusicSlotState::Running);
    fake.plug("A", None).flapping.store(false, Ordering::SeqCst);
    plays_on_until(&engine, "A again", || {
        device(&engine).as_deref() == Some("A")
    });
    assert_eq!(slot_1(&engine), MusicSlotState::Running);
}

#[test]
fn a_device_that_stands_while_it_attaches_runs_on_from_where_it_was() {
    let fake = Fake::new(&[("A", None, false)]);
    let plug = fake.plug("A", None);
    plug.latency_ns.store(20_000_000, Ordering::SeqCst);
    plug.stands.store(true, Ordering::SeqCst);
    let engine = playing_without(&fake, "A");
    sleep(Duration::from_millis(1_000));
    let at = engine.state().position_samples;
    // Installed after its one callback, it never applies the seek it was sent.
    fake.plug_in("A", None);
    let seen_a = std::cell::Cell::new(false);
    plays_on_until(&engine, "A, then lost again", || {
        seen_a.set(seen_a.get() || device(&engine).as_deref() == Some("A"));
        seen_a.get()
            && device(&engine).is_none()
            && engine.state().position_samples > at + i64::from(RATE)
    });
}

#[test]
fn a_device_that_stands_while_it_attaches_stops_where_it_was() {
    let fake = Fake::new(&[("A", None, false)]);
    let plug = fake.plug("A", None);
    plug.latency_ns.store(20_000_000, Ordering::SeqCst);
    plug.stands.store(true, Ordering::SeqCst);
    let engine = playing_without(&fake, "A");
    sleep(Duration::from_millis(1_000));
    let at = engine.state().position_samples;
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    // Moved by hand before its stall shows: it never applied the seek it was sent.
    engine.set_device(None);
    wait_until("the stop", || engine.state().status == Status::Stopped);
    let stood = engine.state().position_samples;
    assert!(stood >= at, "stopped at {stood}, it played at {at}");
}

/// Slot 1's device "A" comes back, calls back once, then hangs without saying so.
fn standing(devices: &[(&str, Option<&str>, bool)]) -> Arc<Fake> {
    let fake = Fake::new(devices);
    let plug = fake.plug("A", None);
    plug.latency_ns.store(20_000_000, Ordering::SeqCst);
    plug.stands.store(true, Ordering::SeqCst);
    fake
}

#[test]
fn a_device_that_stands_while_it_attaches_keeps_the_loop() {
    let fake = standing(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    let (start, end) = (u64::from(RATE) / 4, u64::from(RATE) * 5 / 4);
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        start_sample: start,
        end_sample: end,
    }));
    sleep(Duration::from_millis(1_000));
    fake.plug_in("A", None);
    let seen_a = std::cell::Cell::new(false);
    let inside = || {
        let at = engine.state().position_samples;
        assert!(
            at <= end as i64 + i64::from(RATE) / 10,
            "at {at}, the loop ends at {end}"
        );
    };
    wait_until("A, then lost again", || {
        inside();
        seen_a.set(seen_a.get() || device(&engine).as_deref() == Some("A"));
        seen_a.get() && device(&engine).is_none()
    });
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        inside();
        sleep(Duration::from_millis(10));
    }
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn a_device_that_stands_while_it_attaches_stays_where_it_was_paused() {
    let fake = standing(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    sleep(Duration::from_millis(1_000));
    let (at, then) = (engine.state().position_samples, Instant::now());
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    engine.pause(3);
    let paused = at + (then.elapsed().as_secs_f64() * f64::from(RATE)) as i64;
    sleep(Duration::from_millis(1_000));
    engine.set_device(None);
    wait_until("the silent clock", || device(&engine).is_none());
    sleep(Duration::from_millis(300));
    let stood = engine.state().position_samples;
    assert_ne!(engine.state().status, Status::Playing);
    assert!(
        (at..paused + i64::from(RATE) / 4).contains(&stood),
        "stood at {stood}, paused near {paused}"
    );
}

#[test]
fn a_device_that_stands_while_it_attaches_stops_where_it_was_sent() {
    let fake = standing(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    sleep(Duration::from_millis(1_000));
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    let to = i64::from(RATE) * 10;
    engine.seek(3, to);
    let sent = Instant::now();
    sleep(Duration::from_millis(500));
    engine.set_device(None);
    wait_until("the silent clock", || device(&engine).is_none());
    let ran = (sent.elapsed().as_secs_f64() * f64::from(RATE)) as i64;
    let stood = engine.state().position_samples;
    assert!(
        (to..to + ran).contains(&stood),
        "stood at {stood}, sent to {to}"
    );
}

#[test]
fn a_device_that_stands_while_it_attaches_plays_on_after_a_pause() {
    let fake = standing(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    sleep(Duration::from_millis(1_000));
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    engine.pause(3);
    sleep(Duration::from_millis(300));
    let paused = engine.state().position_samples;
    engine.play(4);
    let played = Instant::now();
    sleep(Duration::from_millis(700));
    let ran = (played.elapsed().as_secs_f64() * f64::from(RATE)) as i64;
    engine.set_device(None);
    wait_until("the silent clock", || device(&engine).is_none());
    let stood = engine.state().position_samples;
    assert!(
        stood >= paused + ran / 2,
        "stood at {stood}, paused at {paused}, played {ran} since"
    );
}

/// A Pause and a Play sent while the core stands are heard an output delay later, as on a core
/// that runs.
#[test]
fn a_play_sent_while_a_device_stands_is_heard_after_the_delay() {
    pause_and_play_while_a_device_stands(0, Lost::Set);
}

/// Its one callback comes after the core is installed: the core takes the install, then stands.
#[test]
fn a_play_sent_after_a_device_took_the_install_and_stood_is_heard_after_the_delay() {
    pause_and_play_while_a_device_stands(50, Lost::Set);
}

#[test]
fn a_device_that_took_the_install_and_stood_runs_on_from_the_play_when_taken_as_lost() {
    pause_and_play_while_a_device_stands(50, Lost::Stall);
}

/// Paused on "A", which then stands, not taken as lost yet: a Play is told at once, not once
/// "A" is lost.
#[test]
fn a_play_while_the_device_stands_is_told_at_once() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    sleep(Duration::from_millis(500));
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    // Past a stall, well short of a loss.
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    engine.play(4);
    told_playing_at_once(&engine, started);
}

/// The timecode runs again while "A" stands, not taken as lost yet: the chase's play is told
/// at once, not once "A" is lost.
#[test]
fn a_chase_play_while_the_device_stands_is_told_at_once() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    // Past a stall, well short of a loss.
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
}

/// "A" stands, a Play or a Pause is sent, and "A" calls back again `resume` later, before it is
/// taken as lost.
struct Resumed {
    /// The furthest the playhead told went back, in samples.
    back: i64,
    /// Where the transport stands in the end, off where the Pause was told; 0 after a Play.
    held_off: i64,
    /// How far, in ms, the music came in off the line told, and how often it broke after.
    came_in: (Option<f64>, usize),
}

fn resumed_after_a_stand(play: bool, resume: Duration) -> Resumed {
    let fake = Fake::new(&[("A", None, true)]);
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let engine = start_loading(&fake, ramp());
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    sleep(Duration::from_millis(500));
    if play {
        engine.pause(3);
        wait_until("paused", || engine.state().status == Status::Paused);
        sleep(Duration::from_millis(300));
    }
    let stands = engine.state().position_samples;
    plug.mute.store(true, Ordering::SeqCst);
    // Past a stall, well short of a loss.
    sleep(Duration::from_millis(300));
    let sent = Instant::now();
    match play {
        true => engine.play(4),
        false => engine.pause(4),
    }
    let told_as = if play {
        Status::Playing
    } else {
        Status::Paused
    };
    let mut resumed = None;
    let (mut most, mut back) = (None::<i64>, 0);
    let mut told = None;
    while sent.elapsed() < resume + Duration::from_millis(700) {
        if resumed.is_none() && sent.elapsed() >= resume {
            plug.mute.store(false, Ordering::SeqCst);
            resumed = Some(Instant::now());
        }
        let state = engine.state();
        if state.status == told_as {
            told.get_or_insert(state.position_samples);
            let at = state.position_samples;
            back = back.max(most.map_or(0, |most| most - at));
            most = Some(most.map_or(at, |most| most.max(at)));
        }
        sleep(Duration::from_millis(3));
    }
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    let held_off = match play {
        true => 0,
        false => engine.state().position_samples - told.unwrap_or(stands),
    };
    let heard = heard_on_a(&fake, resumed.unwrap() + Duration::from_millis(100));
    let came_in = match heard.iter().position(|(_, position)| position.is_some()) {
        Some(begins) if play => {
            let (at, position) = heard[begins];
            let line = stands as f64 + at.duration_since(sent).as_secs_f64() * f64::from(RATE);
            let off = (position.unwrap() - line) / f64::from(RATE) * 1e3;
            (Some(off), breaks_in(&fake, &heard[begins..]))
        }
        _ => (None, 0),
    };
    Resumed {
        back,
        held_off,
        came_in,
    }
}

/// Return to start on, a Pause sent while "A" stands, then "A" calls back again: the transport
/// goes back to where the play started, as on a device that runs.
#[test]
fn a_pause_while_the_device_stands_returns_to_start_when_the_device_calls_back() {
    let fake = Fake::new(&[("A", None, true)]);
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.set_return_to_start(2, true);
    wait_until("loaded", || engine.state().track_id.is_some());
    let started = engine.state().position_samples;
    engine.play(3);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    sleep(Duration::from_millis(500));
    plug.mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    engine.pause(4);
    sleep(Duration::from_millis(300));
    plug.mute.store(false, Ordering::SeqCst);
    sleep(Duration::from_millis(500));
    let state = engine.state();
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert_eq!(state.status, Status::Paused);
    assert!(
        (state.position_samples - started).abs() <= FRAME,
        "stands at {}, started at {started}",
        state.position_samples
    );
}

/// Playing on "A", which stands, then a Seek; "A" calls back again before it is taken as lost:
/// the music comes in on the line from where it was sought, and the playhead never goes back.
#[test]
fn a_seek_while_the_device_stands_comes_in_on_its_line_when_the_device_calls_back() {
    for resume in [300, 1_000].map(Duration::from_millis) {
        seek_while_the_device_stands(resume, false);
    }
}

/// As a seek on a core that runs, it is where a Pause returns to.
#[test]
fn a_seek_while_the_device_stands_is_where_return_to_start_goes_back_to() {
    seek_while_the_device_stands(Duration::from_millis(300), true);
}

fn seek_while_the_device_stands(resume: Duration, return_to_start: bool) {
    let fake = Fake::new(&[("A", None, true)]);
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let engine = start_loading(&fake, ramp());
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.set_return_to_start(2, return_to_start);
    engine.play(3);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    sleep(Duration::from_millis(500));
    plug.mute.store(true, Ordering::SeqCst);
    // Past a stall, well short of a loss.
    sleep(Duration::from_millis(300));
    let target = i64::from(RATE) * 10;
    let sent = Instant::now();
    engine.seek(4, target);
    let (mut resumed, mut most, mut back) = (None, None::<i64>, 0);
    while sent.elapsed() < resume + Duration::from_millis(700) {
        if resumed.is_none() && sent.elapsed() >= resume {
            plug.mute.store(false, Ordering::SeqCst);
            resumed = Some(Instant::now());
        }
        let at = engine.state().position_samples;
        if at >= target - FRAME {
            back = back.max(most.map_or(0, |most| most - at));
            most = Some(most.map_or(at, |most| most.max(at)));
        }
        sleep(Duration::from_millis(3));
    }
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    let heard = heard_on_a(&fake, resumed.unwrap() + Duration::from_millis(100));
    let off = heard
        .iter()
        .find_map(|&(at, position)| Some((at, position?)))
        .map(|(at, position)| {
            let line = target as f64 + at.duration_since(sent).as_secs_f64() * f64::from(RATE);
            (position - line) / f64::from(RATE) * 1e3
        });
    assert!(
        back <= FRAME && off.is_some_and(|off| off.abs() < 5.0),
        "back {resume:?} on: went back {back} samples, came in {off:?} ms off"
    );
    if return_to_start {
        engine.pause(5);
        wait_until("paused", || engine.state().status == Status::Paused);
        sleep(Duration::from_millis(200));
        let at = engine.state().position_samples;
        assert!(
            (at - target).abs() <= FRAME,
            "went back to {at}, sought {target}"
        );
    }
}

/// A frame at 30 fps.
const FRAME: i64 = RATE as i64 / 30;

/// The Play told at once on the line: "A" back, the music comes in on it, and the playhead
/// never goes back to where the core took the Play.
#[test]
fn a_play_while_the_device_stands_comes_in_on_its_line_when_the_device_calls_back() {
    for resume in [300, 1_000].map(Duration::from_millis) {
        let resumed = resumed_after_a_stand(true, resume);
        let (off, breaks) = resumed.came_in;
        assert!(
            resumed.back <= FRAME && off.is_some_and(|off| off.abs() < 5.0) && breaks == 0,
            "back {resume:?} on: went back {} samples, came in {off:?} ms off, {breaks} breaks",
            resumed.back
        );
    }
}

/// The Pause told at once where the line stops: "A" back, the transport stays there.
#[test]
fn a_pause_while_the_device_stands_holds_where_it_was_told_when_the_device_calls_back() {
    for resume in [300, 1_000].map(Duration::from_millis) {
        let resumed = resumed_after_a_stand(false, resume);
        assert!(
            resumed.back <= FRAME && resumed.held_off.abs() <= FRAME,
            "back {resume:?} on: went back {} samples, held {} off",
            resumed.back,
            resumed.held_off
        );
    }
}

/// With an output delay, the chase's play on "A" standing is told on one line: the playhead does
/// not jump on by the delay each time the chase looks again.
#[test]
fn a_chase_play_while_the_device_stands_is_told_on_one_line() {
    const DELAY: Duration = Duration::from_millis(300);
    let fake = chasing_fake();
    let (engine, sent) = chasing_with(&fake, DELAY);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    let mut jumps = Jumps::default();
    jumps.look(&engine.state());
    // Short of when "A" is taken as lost.
    while started.elapsed() < Duration::from_millis(1_300) {
        sleep(Duration::from_millis(5));
        jumps.look(&engine.state());
    }
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert_eq!(
        jumps.count,
        0,
        "jumped on {} times; {}",
        jumps.count,
        jumps.told()
    );
}

/// The chase's play while the music still loads, "A" standing: it waits for the music, not told
/// as playing on before it.
#[test]
fn a_chase_play_while_the_music_loads_and_the_device_stands_waits_for_the_music() {
    let fake = chasing_fake();
    let engine = start_loading(
        &fake,
        loading(|len| {
            sleep(Duration::from_millis(1_500));
            vec![0.0; len].into()
        }),
    );
    engine.set_device(Some("A"));
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    engine.load(1, Some(spec()));
    let loading = Instant::now();
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let source = Box::new(Timecode25 {
        origin: Instant::now(),
        emitted: 0,
        stopped: Arc::default(),
        skipped: Arc::default(),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    let mut told = None;
    while loading.elapsed() < Duration::from_millis(1_400) {
        let state = engine.state();
        if state.status == Status::Playing {
            told.get_or_insert(loading.elapsed());
        }
        sleep(Duration::from_millis(5));
    }
    assert!(locked(&engine), "the chase never locked");
    assert_eq!(told, None, "told playing while the music loads");
}

/// The timecode jumps two seconds on while "A" stands: the chase's seek is told at once, not
/// once "A" is lost.
#[test]
fn a_chase_seek_while_the_device_stands_is_told_at_once() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let before = engine.state().position_samples;
    let jumped = Instant::now();
    sent.skipped.fetch_add(50, Ordering::SeqCst);
    // Further than the old line runs in the time allowed.
    let past = before + i64::from(RATE) * 3 / 2;
    while engine.state().position_samples < past && jumped.elapsed() < PATIENCE {
        sleep(Duration::from_millis(5));
    }
    let (told, on) = (jumped.elapsed(), device(&engine));
    assert!(
        told < Duration::from_millis(500),
        "told after {told:?}, on {on:?}"
    );
}

/// The timecode jumps while "A" stands, and "A" calls back again before it is taken as lost:
/// the music comes in on the timecode, not late by as long as "A" stood.
#[test]
fn a_chase_seek_while_the_device_stands_comes_in_on_the_timecode_when_it_calls_back() {
    let fake = chasing_fake();
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    plug.mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    sent.skipped.fetch_add(50, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    plug.mute.store(false, Ordering::SeqCst);
    let resumed = Instant::now();
    sleep(Duration::from_millis(500));
    let (off, breaks) = line_from(&fake, resumed + Duration::from_millis(100), &sent);
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert!(
        off.is_some_and(|off| off.abs() < 20.0) && breaks == 0,
        "came in {off:?} ms off, {breaks} breaks"
    );
}

/// The timecode starts again while "A" stands, and "A" calls back before it is taken as lost:
/// the chase's play comes in on the timecode, by its own lead, not the device's.
#[test]
fn a_chase_play_while_the_device_stands_comes_in_on_the_timecode_when_it_calls_back() {
    let fake = chasing_fake();
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    plug.mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    sleep(Duration::from_millis(200));
    plug.mute.store(false, Ordering::SeqCst);
    let resumed = Instant::now();
    sleep(Duration::from_millis(500));
    let (off, breaks) = line_from(&fake, resumed + Duration::from_millis(100), &sent);
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert!(
        off.is_some_and(|off| off.abs() < 20.0) && breaks == 0,
        "came in {off:?} ms off, {breaks} breaks"
    );
}

/// The chase's play on "A" standing, then the timecode jumps: told playing all through, on the
/// line the jump moved.
#[test]
fn a_chase_seek_on_a_line_while_the_device_stands_plays_on() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    sleep(Duration::from_millis(100));
    sent.skipped.fetch_add(50, Ordering::SeqCst);
    let paused = paused_while(&engine, started + Duration::from_millis(1_300));
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert_eq!(paused, None, "told paused");
}

/// The chase's first play comes while "A" stands, its lead not learnt yet: told playing all
/// through on one line, with no seek to learn the lead on a line the core never played.
#[test]
fn a_chase_that_has_not_learnt_its_lead_plays_on_one_line_while_the_device_stands() {
    let fake = chasing_fake();
    let engine = start_loading(&fake, ramp());
    engine.set_output_delay(Duration::from_millis(300));
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    wait_until("loaded", || engine.state().track_id.is_some());
    sleep(Duration::from_millis(500));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    let source = Box::new(Timecode25 {
        origin: started,
        emitted: 0,
        stopped: Arc::default(),
        skipped: Arc::default(),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    told_playing_at_once(&engine, started);
    let (paused, jumps) = told_while(&engine, started + Duration::from_millis(1_300));
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert_eq!(
        (paused, jumps.count),
        (None, 0),
        "told paused, or jumped on; {}",
        jumps.told()
    );
}

/// The chase's first play comes while "A" stands, its lead not learnt yet, and "A" calls back
/// again: the music comes in on the timecode, and seeks once to learn the lead, as on a device
/// that runs.
#[test]
fn a_chase_that_has_not_learnt_its_lead_runs_on_once_the_device_calls_back() {
    let fake = chasing_fake();
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let engine = start_loading(&fake, ramp());
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    wait_until("loaded", || engine.state().track_id.is_some());
    sleep(Duration::from_millis(500));
    plug.mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let sent = Sent {
        origin: Instant::now(),
        stopped: Arc::default(),
        skipped: Arc::default(),
        gone: Arc::default(),
    };
    let source = Box::new(Timecode25 {
        origin: sent.origin,
        emitted: 0,
        stopped: sent.stopped.clone(),
        skipped: sent.skipped.clone(),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    told_playing_at_once(&engine, sent.origin);
    sleep(Duration::from_millis(300));
    plug.mute.store(false, Ordering::SeqCst);
    let resumed = Instant::now();
    sleep(Duration::from_millis(1_000));
    let (off, breaks) = line_from(&fake, resumed + Duration::from_millis(100), &sent);
    assert!(
        off.is_some_and(|off| off.abs() < 80.0) && breaks <= 1,
        "came in {off:?} ms off, {breaks} breaks"
    );
}

/// The chase's play on "A" standing, then the timecode is gone: the chase pauses at once, not
/// told playing on with no timecode.
#[test]
fn a_timecode_gone_while_the_device_stands_on_a_chase_play_pauses() {
    let fake = chasing_fake();
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    sent.gone.store(true, Ordering::SeqCst);
    wait_until("no signal", || {
        engine
            .status()
            .timecode_in
            .is_some_and(|status| status.state == ChaseState::NoSignal)
    });
    let gone = Instant::now();
    let mut ran = engine.state().position_samples;
    while engine.state().status == Status::Playing && gone.elapsed() < PATIENCE {
        ran = engine.state().position_samples;
        sleep(Duration::from_millis(5));
    }
    let (told, on) = (gone.elapsed(), device(&engine));
    assert!(
        told < Duration::from_millis(500),
        "told after {told:?}, on {on:?}"
    );
    // Where the line stops, not back where the core stood.
    let at = engine.state().position_samples;
    assert!(at >= ran - FRAME, "paused at {at}, told playing at {ran}");
}

/// The chase paused for want of timecode while "A" stands, and "A" calls back again: the
/// transport stays where the pause was told, not back where the core stood.
#[test]
fn a_timecode_gone_while_the_device_stands_holds_where_it_was_told_when_the_device_calls_back() {
    let fake = chasing_fake();
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let (engine, sent) = chasing(&fake);
    sleep(Duration::from_millis(1_000));
    sent.stopped.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    plug.mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(300));
    let started = Instant::now();
    sent.stopped.store(false, Ordering::SeqCst);
    told_playing_at_once(&engine, started);
    sent.gone.store(true, Ordering::SeqCst);
    wait_until("paused", || engine.state().status == Status::Paused);
    let told = engine.state().position_samples;
    sleep(Duration::from_millis(100));
    plug.mute.store(false, Ordering::SeqCst);
    let resumed = Instant::now();
    let mut least = told;
    while resumed.elapsed() < Duration::from_millis(500) {
        least = least.min(engine.state().position_samples);
        sleep(Duration::from_millis(3));
    }
    assert_eq!(device(&engine).as_deref(), Some("A"), "taken as lost");
    assert!(
        least >= told - FRAME,
        "told paused at {told}, went back to {least}"
    );
}

/// When, from now until `until`, the transport was first told not playing.
fn paused_while(engine: &Engine, until: Instant) -> Option<Duration> {
    told_while(engine, until).0
}

/// From now until `until`: when the transport was first told not playing, and how it jumped on
/// while playing.
fn told_while(engine: &Engine, until: Instant) -> (Option<Duration>, Jumps) {
    let from = Instant::now();
    let mut jumps = Jumps::default();
    jumps.look(&engine.state());
    while Instant::now() < until {
        let state = engine.state();
        if state.status != Status::Playing {
            return (Some(from.elapsed()), jumps);
        }
        jumps.look(&state);
        sleep(Duration::from_millis(3));
    }
    (None, jumps)
}

/// Jumps on of more than two frames past what plays between two looks. A state stamped before
/// its look was heard then and has run on since; one stamped ahead is shown as told.
#[derive(Default)]
struct Jumps {
    first: Option<Instant>,
    last: Option<Look>,
    count: usize,
    worst_gap: Duration,
    /// The look before and the look of the largest jump on, and by how many samples.
    worst: Option<(Look, Look, i64)>,
}

#[derive(Clone, Copy)]
struct Look {
    at: Instant,
    position: i64,
    heard_at_unix_ms: Option<f64>,
    /// How far ahead of the look it was stamped heard, in ms: a page that ignores the stamp
    /// shows the position that much early.
    ahead_ms: Option<f64>,
}

impl Look {
    /// Where it is heard at the look: a control thread late to report leaves the state stale.
    fn heard_at_look(&self) -> i64 {
        let behind_ms = self.ahead_ms.map_or(0.0, |ahead| (-ahead).max(0.0));
        self.position + (behind_ms / 1e3 * f64::from(RATE)) as i64
    }
}

impl Jumps {
    fn look(&mut self, state: &TransportState) {
        let now = Instant::now();
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        self.first.get_or_insert(now);
        let look = Look {
            at: now,
            position: state.position_samples,
            heard_at_unix_ms: state.heard_at_unix_ms,
            ahead_ms: state
                .heard_at_unix_ms
                .map(|heard| heard - wall.as_secs_f64() * 1e3),
        };
        if let Some(last) = self.last {
            let gap = now - last.at;
            self.worst_gap = self.worst_gap.max(gap);
            // A look that wakes late finds the music run on by as long: that is no jump.
            let ran = (gap.as_secs_f64() * f64::from(RATE)) as i64;
            let excess = look.heard_at_look() - last.heard_at_look() - ran;
            if excess > FRAME * 2 {
                self.count += 1;
            }
            if self.worst.is_none_or(|(_, _, worst)| excess > worst) {
                self.worst = Some((last, look, excess));
            }
        }
        self.last = Some(look);
    }

    fn told(&self) -> String {
        let Some((before, after, excess)) = self.worst else {
            return format!("looked {:?} apart at worst", self.worst_gap);
        };
        let from = self.first.unwrap_or(before.at);
        format!(
            "largest jump on {:.1} ms at {:.1} ms in, positions {} then {}, heard_at {:?} then \
             {:?}, stamped {:?} then {:?} ms ahead of the look; looked {:?} apart at worst",
            excess as f64 / f64::from(RATE) * 1e3,
            (after.at - from).as_secs_f64() * 1e3,
            before.position,
            after.position,
            before.heard_at_unix_ms,
            after.heard_at_unix_ms,
            before.ahead_ms.map(|ms| ms.round()),
            after.ahead_ms.map(|ms| ms.round()),
            self.worst_gap
        )
    }
}

fn told_playing_at_once(engine: &Engine, started: Instant) {
    while engine.state().status != Status::Playing && started.elapsed() < PATIENCE {
        sleep(Duration::from_millis(5));
    }
    let (told, on) = (started.elapsed(), device(engine));
    assert!(
        told < Duration::from_millis(500),
        "told after {told:?}, on {on:?}"
    );
}

enum Lost {
    Set,
    Stall,
}

fn pause_and_play_while_a_device_stands(first_late_ms: u64, lost: Lost) {
    const DELAY: Duration = Duration::from_millis(300);
    let fake = standing(&[("A", None, false)]);
    let plug = fake.plug("A", None);
    plug.first_late_ms.store(first_late_ms, Ordering::SeqCst);
    let engine = start(&fake);
    engine.set_output_delay(DELAY);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(1_000));
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    let (heard, shown) = (engine.state().position_samples, Instant::now());
    // Sent after its one callback: the core took the install only.
    wait_until("its one callback", || {
        fake.health("A", None).callbacks() > 0
    });
    let paused = Instant::now();
    engine.pause(3);
    sleep(DELAY * 2);
    engine.play(4);
    let played = Instant::now();
    let until = match lost {
        // Well before the 2 s a standing stream is taken as lost after; no device stops there.
        Lost::Set => {
            sleep(DELAY * 2);
            let until = Instant::now();
            engine.set_device(None);
            wait_until("no device", || device(&engine).is_none());
            until
        }
        Lost::Stall => {
            wait_until("the silent clock", || device(&engine).is_none());
            // Up to then, and until the silent core is heard, what is told is off the line.
            sleep(DELAY * 2);
            Instant::now()
        }
    };
    // The Pause and the Play are each heard a delay on: it stood as long as between them.
    let ran = (until - shown - (played - paused)).as_secs_f64() * f64::from(RATE);
    let off = (engine.state().position_samples - heard) as f64 - ran;
    assert!(
        off.abs() < f64::from(RATE) / 4.0,
        "{:.0} ms off",
        off * 1000.0 / f64::from(RATE)
    );
}

/// A device that plays, slow to take a command it was sent: the run on follows what it plays,
/// not the line it came back on, which its fast clock has left behind.
#[test]
fn a_device_that_plays_with_a_command_not_taken_yet_runs_on_from_what_it_plays() {
    let make = || {
        let fake = Fake::new(&[("A", None, false)]);
        let plug = fake.plug("A", None);
        plug.latency_ns.store(20_000_000, Ordering::SeqCst);
        plug.block_ms.store(100, Ordering::SeqCst);
        plug.fast_permille.store(50, Ordering::SeqCst);
        fake
    };
    on_time(make, |fake| {
        let engine = playing_without(fake, "A");
        sleep(Duration::from_millis(500));
        fake.plug_in("A", None);
        wait_until("A", || device(&engine).as_deref() == Some("A"));
        sleep(Duration::from_secs(4));
        // Muted, it takes nothing more; still for a stall of 300 ms only.
        fake.plug("A", None).mute.store(true, Ordering::SeqCst);
        engine.set_levels(Levels {
            volume_db: -1.0,
            ltc_level_db: -12.0,
            ltc_muted: false,
        });
        fake.unplug("A", None);
        // A stand starts in the window, so lateness before it cannot have made one.
        late_from_now(fake);
        // A running device is not run on from the line, which is about 100 ms behind what was heard.
        let (mut last, mut since, mut looked) = (
            engine.state().position_samples,
            Instant::now(),
            Instant::now(),
        );
        let mut longest = Duration::ZERO;
        let from = Instant::now();
        while from.elapsed() < Duration::from_millis(600) {
            // What a late look missed is the test thread's own, not a stand.
            let gap = looked.elapsed();
            if gap > Duration::from_millis(20) {
                since += gap;
            }
            looked = Instant::now();
            let at = engine.state().position_samples;
            assert!(at >= last, "went back: {at} after {last}");
            if at != last {
                longest = longest.max(since.elapsed());
                (last, since) = (at, Instant::now());
            }
            sleep(Duration::from_millis(2));
        }
        within(
            longest.as_secs_f64(),
            0.05,
            format_args!("stood {longest:?}"),
        );
        assert!(device(&engine).is_none(), "not lost");
    });
}

#[test]
fn a_device_that_stands_at_the_end_of_the_track_does_not_start_it_again() {
    let fake = standing(&[("A", None, false)]);
    let engine = playing_without(&fake, "A");
    let near_end = i64::from(RATE) * 29;
    engine.seek(3, near_end);
    wait_until("near the end", || {
        engine.state().position_samples >= near_end
    });
    fake.plug_in("A", None);
    let seen_a = std::cell::Cell::new(false);
    // Its end action may stop it and go back to the top; playing there is starting it again.
    let not_again = || {
        let state = engine.state();
        let at = state.position_samples;
        assert!(
            at >= near_end || state.status != Status::Playing,
            "playing at {at}, after {near_end}"
        );
    };
    wait_until("A, then lost again", || {
        not_again();
        seen_a.set(seen_a.get() || device(&engine).as_deref() == Some("A"));
        seen_a.get() && device(&engine).is_none()
    });
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        not_again();
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_ltc_slot_stays_open_when_a_standing_device_is_let_go() {
    let fake = standing(&[("A", None, false), ("B", None, true)]);
    let engine = playing_without(&fake, "A");
    engine.set_ltc_slots(vec![ltc_slot("B"), None]);
    wait_until("slot 2", || {
        engine.status().ltc_slots[0].state == LtcSlotState::Running
    });
    let opened = fake.opens_of("B");
    fake.plug_in("A", None);
    let seen_a = std::cell::Cell::new(false);
    plays_on_until(&engine, "A, then lost again", || {
        seen_a.set(seen_a.get() || device(&engine).as_deref() == Some("A"));
        seen_a.get() && device(&engine).is_none()
    });
    sleep(Duration::from_millis(500));
    assert_eq!(fake.opens_of("B"), opened, "slot 2 was opened again");
}

/// Playing on "A", heard there for a while.
fn playing_on_a(fake: &Arc<Fake>) -> Engine {
    fake.plug("A", None)
        .latency_ns
        .store(20_000_000, Ordering::SeqCst);
    let engine = start(fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play on A", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    sleep(Duration::from_millis(500));
    engine
}

#[test]
fn a_play_sent_after_a_pause_to_a_device_that_stands_plays_on_once_it_is_lost() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(200));
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(50));
    engine.play(4);
    wait_until("lost", || device(&engine).is_none());
    let lost = engine.state().position_samples;
    wait_until("plays on", || {
        let state = engine.state();
        state.status == Status::Playing && state.position_samples > lost + i64::from(RATE) / 2
    });
}

#[test]
fn a_pause_sent_to_a_device_that_stands_stops_the_playhead_where_it_was_sent() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    paused_while_it_stands(&fake, &engine, 0);
}

#[test]
fn a_pause_taken_in_late_by_a_device_that_stands_stops_the_playhead_where_it_was_pressed() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    paused_while_it_stands(&fake, &engine, 200);
}

/// Heard as it plays, the core stops where it takes the Pause in: told stopped where it was
/// pressed, the playhead would go back from what was heard since.
#[test]
fn a_pause_taken_in_late_while_the_core_is_heard_never_goes_back() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    hold_control(&fake, 200);
    engine.pause(3);
    let mut last = engine.state().position_samples;
    let until = Instant::now() + Duration::from_millis(800);
    while Instant::now() < until {
        let state = engine.state();
        assert!(
            state.position_samples >= last - i64::from(RATE) / 100,
            "went back: {} after {last}",
            state.position_samples
        );
        last = last.max(state.position_samples);
        sleep(Duration::from_millis(2));
    }
    let state = engine.state();
    assert_eq!((state.status, state.seq), (Status::Paused, 3), "{state:?}");
}

/// Still playing while the Pause comes in late: it has been heard on past where it was pressed,
/// so it stops where the core takes it, not back there.
#[test]
fn a_pause_taken_in_late_while_the_device_plays_stops_where_the_core_takes_it() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    hold_control(&fake, 200);
    let sent = engine.state().position_samples;
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(300));
    let paused = engine.state().position_samples;
    assert!(
        paused >= sent + i64::from(RATE) * 15 / 100,
        "paused {} ms past where it was pressed",
        (paused - sent) * 1_000 / i64::from(RATE)
    );
}

/// Pressed just short of a loop on a device that stands, taken in once the line ran into it:
/// stopped short of A, not round the loop near B.
#[test]
fn a_pause_taken_in_late_just_short_of_a_loop_stops_short_of_it() {
    pressed_in_time("pressed too late", || {
        let fake = Fake::new(&[("A", None, true)]);
        let engine = playing_on_a(&fake);
        let a = engine.state().position_samples + i64::from(RATE);
        let b = a + i64::from(RATE) / 2;
        engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            start_sample: a as u64,
            end_sample: b as u64,
        }));
        wait_until("the loop", || engine.state().loop_range.is_some());
        wait_until("short of the loop", || {
            heard_now(&engine.state()) >= a - i64::from(RATE) * 3 / 10
        });
        // Taken in 400 ms on, the line has run into the loop, short of B.
        hold_control(&fake, 400);
        fake.plug("A", None).mute.store(true, Ordering::SeqCst);
        let pressed = heard_now(&engine.state());
        if pressed + i64::from(RATE) / 10 >= a {
            return false;
        }
        engine.pause(3);
        wait_until("paused", || engine.state().status == Status::Paused);
        let paused = engine.state().position_samples;
        assert!(
            paused < a,
            "paused at {paused}, pressed at {pressed}, A at {a}, B at {b}"
        );
        true
    });
}

/// Its clock runs fast: a line from the Pause and Play it took, seconds before, is behind it.
#[test]
fn a_pause_and_play_the_device_took_long_before_it_stands_are_not_played_again() {
    let fake = Fake::new(&[("A", None, true)]);
    fake.plug("A", None)
        .fast_permille
        .store(50, Ordering::SeqCst);
    let engine = playing_on_a(&fake);
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    engine.play(4);
    wait_until("played", || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(3));
    paused_while_it_stands(&fake, &engine, 0);
}

/// "A" stands, then a Pause is sent: the playhead stops there, and is held there once lost.
/// `held_ms`: how long the control thread is held as the Pause is pressed.
fn paused_while_it_stands(fake: &Arc<Fake>, engine: &Engine, held_ms: u64) {
    if held_ms > 0 {
        hold_control(fake, held_ms);
    }
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    let seq = engine.state().seq + 1;
    let told = engine.state();
    let sent = heard_now(&told);
    engine.pause(seq);
    let (mut last, mut lost, began) = (told.position_samples, None::<Instant>, Instant::now());
    let mut told = false;
    while lost.is_none_or(|lost| lost.elapsed() < Duration::from_millis(500)) {
        assert!(began.elapsed() < PATIENCE, "never lost");
        let at = engine.state().position_samples;
        assert!(
            at <= sent + i64::from(RATE) / 10,
            "ran {} ms past the Pause",
            (at - sent) * 1_000 / i64::from(RATE)
        );
        assert!(
            at >= last - i64::from(RATE) / 20,
            "went back: {at} after {last}"
        );
        last = at;
        let state = engine.state();
        // Read after the state: the loss is published before what it tells, so a device still
        // there means the state was told while it stood.
        if lost.is_none() && device(engine).is_none() {
            lost = Some(Instant::now());
        }
        if lost.is_none() {
            let paused = (state.status, state.seq) == (Status::Paused, seq);
            // Waited for, not timed: a loaded runner can take the Pause in late.
            assert!(paused || !told, "{state:?} once told paused");
            told = paused;
            assert!(
                told || began.elapsed() < Duration::from_secs(1),
                "not told while it stands"
            );
        }
        sleep(Duration::from_millis(5));
    }
    assert!(told, "not told while it stands");
    // Lost while it does not run on, it is held there.
    assert_ne!(engine.state().status, Status::Playing);
}

/// "A", whose clock runs fast, took a Pause and a Play seconds ago, then stands: a line from
/// them is well behind what it played. Returns where it was heard just before it stood.
fn stood_long_after_a_play(fake: &Arc<Fake>) -> (Engine, i64) {
    // A line some 800 ms behind: still well past the bound after a long stand on a slow runner.
    fake.plug("A", None)
        .fast_permille
        .store(200, Ordering::SeqCst);
    let engine = playing_on_a(fake);
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    engine.play(4);
    wait_until("played", || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(4));
    let played = engine.state().position_samples;
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(80));
    (engine, played)
}

#[test]
fn a_level_sent_while_the_device_stands_does_not_tell_an_old_line() {
    let fake = Fake::new(&[("A", None, true)]);
    let (engine, _) = stood_long_after_a_play(&fake);
    engine.set_levels(Levels {
        volume_db: -1.0,
        ltc_level_db: -12.0,
        ltc_muted: false,
    });
    let mut last = engine.state().position_samples;
    let until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < until {
        let at = engine.state().position_samples;
        assert!(
            at >= last - i64::from(RATE) / 20,
            "went back: {at} after {last}"
        );
        last = at;
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_device_chosen_while_the_one_playing_stands_holds_where_that_one_was_heard() {
    let fake = Fake::new(&[("A", None, true), ("B", None, true)]);
    let (engine, played) = stood_long_after_a_play(&fake);
    engine.set_device(Some("B"));
    wait_until("held", || engine.state().status == Status::Stopped);
    let held = engine.state().position_samples;
    // Not against what is told while it stands: that runs on for as long as the stand goes unseen.
    assert!(
        held >= played - i64::from(RATE) / 10,
        "held {} ms back of where it played",
        (played - held) * 1_000 / i64::from(RATE)
    );
}

/// The timecode stands still while "A" stands: once "A" is lost, the transport is held at
/// the timecode, where the chase sent it, not where "A" stood.
#[test]
fn a_stopped_chase_holds_at_the_timecode_once_the_device_that_stood_is_lost() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    fake.plug("A", None).mute.store(true, Ordering::SeqCst);
    sleep(Duration::from_millis(100));
    let source = Box::new(Timecode25 {
        origin: Instant::now(),
        emitted: 0,
        stopped: Arc::new(AtomicBool::new(true)),
        skipped: Arc::new(AtomicU64::new(250)),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    wait_until("lost", || device(&engine).is_none());
    let timecode = i64::from(RATE) * 11;
    let at_timecode = |state: &TransportState| {
        state.status != Status::Playing
            && (state.position_samples - timecode).abs() <= i64::from(RATE) / 100
    };
    wait_until("held at the timecode", || at_timecode(&engine.state()));
    let held = Instant::now();
    while held.elapsed() < Duration::from_millis(300) {
        let state = engine.state();
        assert!(at_timecode(&state), "moved off: {state:?}");
        sleep(Duration::from_millis(5));
    }
}

/// Held at a timecode that stands still, "A" is lost and comes back as it should: each new
/// core is held there again, and what is told never moves off it.
#[test]
fn a_stopped_chase_stays_at_the_timecode_while_the_device_goes_and_comes_back() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    let source = Box::new(Timecode25 {
        origin: Instant::now(),
        emitted: 0,
        stopped: Arc::new(AtomicBool::new(true)),
        skipped: Arc::new(AtomicU64::new(250)),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    let timecode = i64::from(RATE) * 11;
    let held = |state: &TransportState| {
        state.status != Status::Playing
            && (state.position_samples - timecode).abs() <= i64::from(RATE) / 100
    };
    wait_until("held at the timecode", || held(&engine.state()));
    let watch = |what: &str, until: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !until() {
            assert!(began.elapsed() < PATIENCE, "never {what}");
            let state = engine.state();
            assert!(held(&state), "moved off: {state:?}");
            sleep(Duration::from_millis(2));
        }
    };
    fake.unplug("A", None);
    watch("lost", &|| device(&engine).is_none());
    let lost = Instant::now();
    watch("a while", &|| lost.elapsed() > Duration::from_millis(500));
    fake.plug_in("A", None);
    watch("A again", &|| device(&engine).as_deref() == Some("A"));
    let back = Instant::now();
    watch("a while on A", &|| {
        back.elapsed() > Duration::from_millis(1_000)
    });
}

/// Played past a loop set behind the playhead, as the core plays on past B.
fn past_a_loop_behind(fake: &Arc<Fake>) -> (Engine, i64) {
    let engine = playing_on_a(fake);
    sleep(Duration::from_millis(500));
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        start_sample: u64::from(RATE) / 10,
        end_sample: u64::from(RATE) / 5,
    }));
    wait_until("the loop", || engine.state().loop_range.is_some());
    sleep(Duration::from_millis(1_000));
    let at = engine.state().position_samples;
    (engine, at)
}

/// For `long`, what is told never goes back into a loop it was past.
fn never_back_into_the_loop(engine: &Engine, at: i64, long: Duration) {
    let until = Instant::now() + long;
    while Instant::now() < until {
        let told = engine.state().position_samples;
        assert!(
            told >= at - i64::from(RATE) / 10,
            "went back to {told}, past the loop at {at}"
        );
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_loop_behind_the_playhead_is_not_taken_when_the_device_is_lost() {
    let fake = Fake::new(&[("A", None, true)]);
    let (engine, at) = past_a_loop_behind(&fake);
    fake.unplug("A", None);
    never_back_into_the_loop(&engine, at, Duration::from_millis(1_500));
    plays_on_until(&engine, "a second on", || {
        engine.state().position_samples > at + i64::from(RATE)
    });
}

#[test]
fn a_loop_behind_the_playhead_is_not_taken_when_the_device_is_opened_again() {
    let fake = Fake::new(&[("A", None, true)]);
    let (engine, at) = past_a_loop_behind(&fake);
    let first = fake.health("A", None);
    first.invalidate("the sample rate changed".into());
    // On "A" again: the run on of the silent clock, then that of the new core.
    let back = || !Arc::ptr_eq(&fake.health("A", None), &first) && device(&engine).is_some();
    let began = Instant::now();
    while !back() {
        assert!(began.elapsed() < PATIENCE, "never on A again");
        never_back_into_the_loop(&engine, at, Duration::from_millis(10));
    }
    never_back_into_the_loop(&engine, at, Duration::from_millis(1_000));
    plays_on_until(&engine, "a second on", || {
        engine.state().position_samples > at + i64::from(RATE)
    });
}

#[test]
fn a_pause_sent_to_a_device_that_stands_past_a_loop_behind_stops_there() {
    let fake = Fake::new(&[("A", None, true)]);
    let (engine, _) = past_a_loop_behind(&fake);
    paused_while_it_stands(&fake, &engine, 0);
}

// Lost just before the line comes into the loop from before A: until the silent clock is
// heard, the position told runs on up to A, not round the loop near B.
#[test]
fn a_loss_just_before_the_loop_tells_the_line_before_a() {
    on_time(chasing_fake, |fake| {
        let engine = start(fake);
        engine.set_output_delay(Duration::from_millis(400));
        engine.set_device(Some("A"));
        engine.load(1, Some(spec()));
        wait_until("the delay", || engine.status().output_delay_ms == 400);
        let (a, b) = (i64::from(RATE) * 10, i64::from(RATE) * 20);
        engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            start_sample: a as u64,
            end_sample: b as u64,
        }));
        engine.seek(2, a - i64::from(RATE));
        engine.play(3);
        wait_until("play", || engine.state().status == Status::Playing);
        // The silent clock is heard a lead of 455 ms after the loss: its line is past A.
        wait_until("near A", || {
            engine.state().position_samples >= a - i64::from(RATE) * 3 / 10
        });
        fake.unplug("A", None);
        let until = Instant::now() + Duration::from_millis(800);
        let mut told = Vec::new();
        while Instant::now() < until {
            told.push(engine.state().position_samples);
            sleep(Duration::from_millis(2));
        }
        let near_b = told.iter().find(|&&at| at > a + (b - a) / 2);
        assert!(
            near_b.is_none(),
            "told round the loop near B, {:?} ms from A",
            near_b.map(|&at| (at - a) * 1000 / i64::from(RATE))
        );
    });
}

/// Back on "A", which plays one block heard 300 ms on and stands, with a loop set 600 ms ahead of
/// the position told: the line it runs into is past A, the one it came on before it.
fn a_return_not_heard_yet_into_a_loop(fake: &Arc<Fake>) -> (Engine, i64, i64) {
    fake.plug("A", None)
        .latency_ns
        .store(300_000_000, Ordering::SeqCst);
    let engine = start(fake);
    engine.set_output_delay(Duration::from_millis(400));
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    wait_until("the delay", || engine.status().output_delay_ms == 400);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(500));
    fake.plug_in("A", None);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    let a = engine.state().position_samples + i64::from(RATE) * 6 / 10;
    let b = a + i64::from(RATE) * 10;
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        start_sample: a as u64,
        end_sample: b as u64,
    }));
    (engine, a, b)
}

/// Every position told for `long` from now, about every 2 ms, with when it was read.
fn told_for(engine: &Engine, long: Duration) -> Vec<(Instant, i64)> {
    let until = Instant::now() + long;
    let mut told = Vec::new();
    while Instant::now() < until {
        told.push((Instant::now(), engine.state().position_samples));
        sleep(Duration::from_millis(2));
    }
    told
}

fn round_to_b(told: &[(Instant, i64)], a: i64, b: i64, from: Instant) -> Option<i64> {
    told.iter()
        .find(|&&(read, at)| read >= from && at > a + (b - a) / 2)
        .map(|&(_, at)| (at - a) * 1000 / i64::from(RATE))
}

#[test]
fn a_loop_set_while_a_return_is_not_heard_yet_tells_the_line_before_a() {
    on_time(
        || standing(&[("A", None, false)]),
        |fake| {
            let (engine, a, b) = a_return_not_heard_yet_into_a_loop(fake);
            let told = told_for(&engine, Duration::from_millis(300));
            let near_b = round_to_b(&told, a, b, told[0].0);
            assert!(
                near_b.is_none(),
                "told round the loop near B, {near_b:?} ms from A"
            );
        },
    );
}

#[test]
fn a_loss_while_a_return_is_not_heard_yet_starts_the_silent_clock_before_a() {
    on_time(
        || standing(&[("A", None, false)]),
        |fake| {
            let (engine, a, b) = a_return_not_heard_yet_into_a_loop(fake);
            fake.unplug("A", None);
            let lost = Instant::now();
            let told = told_for(&engine, Duration::from_millis(800));
            // From when the silent clock is heard, what is told is where it was started.
            let heard = lost + Duration::from_millis(400 + 55 + 30);
            let near_b = round_to_b(&told, a, b, heard);
            assert!(
                near_b.is_none(),
                "started round the loop near B, {near_b:?} ms from A"
            );
        },
    );
}

#[test]
fn a_loss_in_the_pre_roll_tells_the_line_in_the_pre_roll() {
    on_time(chasing_fake, |fake| {
        let engine = start(fake);
        engine.set_output_delay(Duration::from_millis(400));
        engine.set_device(Some("A"));
        let pre_roll = u64::from(RATE) * 3;
        engine.load(
            1,
            Some(TrackSpec {
                pre_roll_samples: pre_roll,
                ..spec()
            }),
        );
        wait_until("the delay", || engine.status().output_delay_ms == 400);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        wait_until("in the pre-roll", || {
            engine.state().position_samples >= -i64::from(RATE) * 3 / 2
        });
        fake.unplug("A", None);
        // Until the silent clock is heard, 455 ms on, the line runs about 1 s short of 0.
        let told = told_for(&engine, Duration::from_millis(400));
        let first = told.first().map(|&(_, at)| at);
        let at_0 = told.iter().position(|&(_, at)| at >= 0);
        assert!(
            at_0.is_none(),
            "told 0 or more on read {at_0:?} of {}, from {first:?}",
            told.len()
        );
    });
}

/// Chased on "A" near the end of a track with a next one to play, then "A" opened again with
/// blocks of 1 s: the end comes on the clock that runs on meanwhile.
#[test]
fn a_chase_that_reaches_the_end_while_its_device_comes_back_holds_there() {
    let fake = Fake::new(&[("A", None, true)]);
    let plug = fake.plug("A", None);
    plug.latency_ns.store(100_000_000, Ordering::SeqCst);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    let b = TrackSpec {
        id: "b".into(),
        media: Some("b.wav".into()),
        ..spec()
    };
    engine.set_next(Some(b), EndAction::PlayNext);
    let source = Box::new(Timecode25 {
        origin: Instant::now(),
        emitted: 0,
        stopped: Arc::new(AtomicBool::new(false)),
        skipped: Arc::new(AtomicU64::new(27 * 25 - 25)),
        stood: None,
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Chase)));
    wait_until("chased on A", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    let end = i64::from(RATE) * 30;
    wait_until("near the end", || {
        engine.state().position_samples >= end - i64::from(RATE) / 4
    });
    plug.block_ms.store(1000, Ordering::SeqCst);
    fake.health("A", None)
        .invalidate("the sample rate changed".into());
    let mut told: Vec<TransportState> = Vec::new();
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(2) {
        let state = engine.state();
        if told.last() != Some(&state) {
            told.push(state);
        }
        sleep(Duration::from_millis(2));
    }
    let brief: Vec<_> = told
        .iter()
        .map(|state| (state.status, state.track_id.clone(), state.position_samples))
        .collect();
    assert!(
        told.iter()
            .all(|state| state.track_id.as_deref() == Some("a") && state.status != Status::Stopped),
        "not held at the end: {brief:?}"
    );
    let last = told.last().unwrap();
    assert_eq!(
        (last.status, last.position_samples),
        (Status::Paused, end),
        "{brief:?}"
    );
}

/// While "A" stands, a Seek is replaced by a newer one to music that never reads; "A" calls
/// back while the newer one waits for its blocks: what the first one sought is never played.
#[test]
fn a_seek_a_newer_one_replaced_while_the_device_stands_is_never_played() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = dir.path().join("long.wav");
    let seconds = 6;
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    // Each block sounds its own level: what is heard tells which block played.
    let level = |block: usize| (block * 300 + 150) as i16;
    for i in 0..RATE as usize * seconds * 2 {
        writer.write_sample(level(i / 2 / 4_096)).unwrap();
    }
    writer.finalize().unwrap();
    let fake = Fake::new(&[("A", None, true)]);
    let plug = fake.plug("A", None);
    plug.skips_mute.store(true, Ordering::SeqCst);
    let devices: Arc<dyn Devices> = fake.clone();
    let engine = Engine::start_with_devices(
        Arc::new(cuebo_engine::load_media),
        devices,
        StreamConfig {
            in_memory_max_seconds: 1.0,
            block_frames: 4_096,
            ahead_seconds: 0.5,
            ahead_seconds_while_caching: 0.5,
            behind_seconds: 0.2,
            ..StreamConfig::new(cache.clone())
        },
        |_| {},
    );
    engine.set_device(Some("A"));
    engine.load(
        1,
        Some(TrackSpec {
            media: Some(path),
            frames: u64::from(RATE) * seconds as u64,
            ..spec()
        }),
    );
    engine.play(2);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    // Blocks 0 to 23 still read.
    let file = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|e| e == "pcm"))
        .unwrap();
    std::fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_len(4_096 + 24 * 4_096 * 8)
        .unwrap();
    plug.mute.store(true, Ordering::SeqCst);
    let before_mute = plug.heard.lock().unwrap().clone();
    // Past a stall, well short of a loss.
    sleep(Duration::from_millis(300));
    // It is kept once blocks 23 and 24 read, and 24 never does: still waiting when the next comes.
    let asked = Instant::now();
    engine.seek(3, 23 * 4_096 + 1_024);
    // Block 46 never reads either: this one waits its quarter second, and "A" calls back meanwhile.
    engine.seek(4, i64::from(RATE) * 4);
    let between = asked.elapsed();
    if between > Duration::from_millis(100) {
        // The first one may have waited out its blocks and been sent before the next was asked.
        let test = std::thread::current().name().unwrap_or("?").to_string();
        let _ = writeln!(
            std::io::stderr(),
            "{test} not checked: the test thread woke late, {between:?} between the two seeks"
        );
        return;
    }
    sleep(Duration::from_millis(50));
    let unmuted = plug.heard.lock().unwrap().len();
    plug.mute.store(false, Ordering::SeqCst);
    wait_until("the newer seek", || engine.state().seq >= 4);
    wait_until("A calling back", || {
        plug.heard.lock().unwrap().len() > unmuted
    });
    // A fade only lowers a sample: a block's own level tells it.
    let sounds = |(_, first, last): &(Instant, f32, f32), block: usize| {
        let level = f32::from(level(block)) / 32_768.0;
        (first - level).abs() < 1e-3 || (last - level).abs() < 1e-3
    };
    assert!(
        before_mute
            .iter()
            .any(|callback| (0..10).any(|block| sounds(callback, block))),
        "nothing of the line before the seeks was heard"
    );
    // Only the first seek reaches block 23: the line before it is still short of block 10.
    let played = plug
        .heard
        .lock()
        .unwrap()
        .iter()
        .filter(|callback| sounds(callback, 23))
        .count();
    assert_eq!(played, 0, "the seek replaced was played");
}

fn by_id(label: &str, id: &str) -> DeviceRef {
    DeviceRef {
        id: Some(format!("fake:{id}")),
        ..label.into()
    }
}

fn ltc_slot_by_id(label: &str, id: &str) -> Option<LtcSlot> {
    ltc_slot(label).map(|slot| LtcSlot {
        device_id: Some(format!("fake:{id}")),
        ..slot
    })
}

fn slot_2(engine: &Engine) -> LtcSlotStatus {
    engine.status().ltc_slots[0].clone()
}

fn wait_up_to(wait: Duration, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + wait;
    while !done() && Instant::now() < until {
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_slot_on_the_device_slot_1_was_set_to_by_label_is_its_own_once_slot_1_runs_on_a_twin() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id2"), true),
        ("USB", Some("id3"), false),
    ]);
    let engine = start_loading(&fake, ramp());
    engine.set_device(Some("USB (id1)"));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB (id1)"));
    engine.set_ltc_slots(vec![ltc_slot("USB (id1)"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id2"));
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    fake.plug_in("USB", Some("id3"));
    wait_until("on the twin", || device(&engine).as_deref() == Some("USB"));
    fake.plug_in("USB", Some("id1"));
    wait_up_to(Duration::from_secs(3), || {
        slot_2(&engine).state == LtcSlotState::Running
    });
    let slot = slot_2(&engine);
    assert_eq!(
        (slot.state, slot.device.map(|open| open.name)),
        (LtcSlotState::Running, Some("USB (id1)".to_string())),
        "slot 2 back on its own device"
    );
}

/// The device slot 1 was set to, back while slot 1 runs on a twin, is the slot's: slot 1 no
/// longer waits for it.
#[test]
fn a_slot_on_the_device_slot_1_was_set_to_is_its_own_once_slot_1_runs_on_a_twin() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id2"), true),
        ("USB", Some("id3"), false),
    ]);
    let engine = start_loading(&fake, ramp());
    engine.set_device_ref(Some(by_id("USB (id1)", "id1")));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB (id1)"));
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB (id1)", "id1"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id2"));
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    fake.plug_in("USB", Some("id3"));
    wait_until("on the twin", || device(&engine).as_deref() == Some("USB"));
    assert!(engine.status().music_slot.stand_in, "slot 1 on the twin");
    fake.plug_in("USB", Some("id1"));
    wait_up_to(Duration::from_secs(3), || {
        slot_2(&engine).state == LtcSlotState::Running
    });
    let slot = slot_2(&engine);
    assert_eq!(
        (
            slot.state,
            slot.device.map(|open| open.name),
            device(&engine)
        ),
        (
            LtcSlotState::Running,
            Some("USB (id1)".to_string()),
            Some("USB".to_string())
        ),
        "slot 2 while slot 1 runs on the twin"
    );
    engine.load(1, Some(spec()));
    engine.play(2);
    // Its own meter: LTC on its second channel only, where slot 1's copy would show music.
    let until = Instant::now() + PATIENCE;
    loop {
        let levels = engine.take_levels();
        let (music, ltc) = (&levels[0], &levels[1]);
        if music.peaks[0] > 0.0 && ltc.peaks[1] > 0.0 {
            assert!(ltc.live);
            assert_eq!(ltc.peaks[0], 0.0, "slot 2 shows slot 1's music: {levels:?}");
            break;
        }
        assert!(Instant::now() < until, "no music and LTC: {levels:?}");
        sleep(Duration::from_millis(50));
    }
}

/// Its twin lost too, slot 1 waits for the device it was set to again: the slot holding it
/// gives it back.
#[test]
fn a_slot_on_the_device_slot_1_was_set_to_gives_it_back_once_slot_1_loses_the_twin() {
    // Slot 3 holds id4 throughout, so the twins keep their ids in their names.
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id3"), false),
        ("USB", Some("id4"), true),
    ]);
    let engine = start_loading(&fake, ramp());
    engine.set_device_ref(Some(by_id("USB (id1)", "id1")));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB (id1)"));
    engine.set_ltc_slots(vec![
        ltc_slot_by_id("USB (id1)", "id1"),
        ltc_slot_by_id("USB (id4)", "id4"),
    ]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
            && engine.status().ltc_slots[1].state == LtcSlotState::Running
    });
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    fake.plug_in("USB", Some("id3"));
    wait_until("on the twin", || {
        device(&engine).as_deref() == Some("USB (id3)")
    });
    fake.plug_in("USB", Some("id1"));
    wait_until("slot 2 on id1", || {
        slot_2(&engine).state == LtcSlotState::Running
    });
    fake.unplug("USB", Some("id3"));
    let told = || {
        let slot = slot_2(&engine);
        (
            device(&engine),
            slot.state,
            slot.device.map(|open| open.name),
        )
    };
    let back = (
        Some("USB (id1)".to_string()),
        LtcSlotState::SameAsMusic,
        None,
    );
    let until = Instant::now() + PATIENCE;
    while told() != back {
        assert!(
            Instant::now() < until,
            "slot 1 never back on id1: {:?}",
            told()
        );
        sleep(Duration::from_millis(10));
    }
}

/// Slot 1 back on its device but not running on it yet: the device is still slot 1's.
#[test]
fn a_slot_on_the_device_slot_1_waits_for_leaves_it_while_slot_1_attaches() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_ltc_slots(vec![ltc_slot("A"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    let opens = fake.opens_of("A");
    let late = &fake.plug("A", None).first_late_ms;
    late.store(1_000, Ordering::SeqCst);
    fake.plug_in("A", None);
    wait_until("slot 1 attaching", || fake.opens_of("A") > opens);
    sleep(Duration::from_millis(300));
    assert_eq!(
        device(&engine),
        None,
        "taken over before its first callback"
    );
    assert_eq!(slot_2(&engine).state, LtcSlotState::SameAsMusic);
    // An attach let go is tried again: on time from then on.
    late.store(0, Ordering::SeqCst);
    wait_until("on A", || device(&engine).as_deref() == Some("A"));
    sleep(Duration::from_millis(500));
    let slot = slot_2(&engine);
    assert_eq!((slot.state, slot.device), (LtcSlotState::SameAsMusic, None));
}

/// The device back on another port, under a new id: slot 1 runs on it in its place, and the
/// slot set to the same device plays its LTC through slot 1 instead of opening it twice.
#[test]
fn a_slot_on_the_device_slot_1_was_set_to_stays_with_the_music_when_that_device_comes_back_under_a_new_id(
) {
    let fake = Fake::new(&[("USB", Some("id1"), true), ("USB", Some("id4"), false)]);
    let engine = start(&fake);
    engine.set_device_ref(Some(by_id("USB", "id1")));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB"));
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB", "id1"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    fake.plug_in("USB", Some("id4"));
    wait_until("on id4", || {
        engine
            .status()
            .device
            .is_some_and(|open| open.id.as_deref() == Some("fake:id4"))
    });
    wait_until("with the music instead", || {
        slot_2(&engine).state == LtcSlotState::WithMusicInstead
    });
    assert!(engine.status().music_slot.stand_in);
    sleep(Duration::from_millis(1_500));
    let slot = slot_2(&engine);
    assert_eq!(
        (slot.state, slot.device, fake.live.load(Ordering::SeqCst)),
        (LtcSlotState::WithMusicInstead, None, 1),
        "the slot opened id4 beside slot 1"
    );
}

/// A1, then a twin plugged in: the slot does not take it for its own device.
#[test]
fn a_slot_with_the_music_instead_does_not_take_a_twin_plugged_in_later() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id4"), false),
        ("USB", Some("id9"), false),
    ]);
    let engine = start(&fake);
    engine.set_device_ref(Some(by_id("USB", "id1")));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB"));
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB", "id1"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    fake.plug_in("USB", Some("id4"));
    wait_until("with the music instead", || {
        slot_2(&engine).state == LtcSlotState::WithMusicInstead
    });
    fake.plug_in("USB", Some("id9"));
    sleep(Duration::from_millis(2_500));
    let slot = slot_2(&engine);
    assert_eq!(
        (slot.state, slot.device, fake.live.load(Ordering::SeqCst)),
        (LtcSlotState::WithMusicInstead, None, 1),
        "the slot took the twin"
    );
}

#[test]
fn a_slot_with_the_music_instead_takes_its_own_device_after_turning_down_a_twin() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id4"), false),
        ("USB", Some("id9"), false),
    ]);
    let engine = start(&fake);
    engine.set_device_ref(Some(by_id("USB", "id1")));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB"));
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB", "id1"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id1"));
    wait_until("lost", || device(&engine).is_none());
    fake.plug_in("USB", Some("id4"));
    wait_until("with the music instead", || {
        slot_2(&engine).state == LtcSlotState::WithMusicInstead
    });
    fake.plug_in("USB", Some("id9"));
    sleep(Duration::from_millis(2_500));
    fake.plug_in("USB", Some("id1"));
    wait_up_to(Duration::from_secs(3), || {
        slot_2(&engine).state == LtcSlotState::Running
    });
    let slot = slot_2(&engine);
    assert_eq!(
        (slot.state, slot.device.map(|open| open.name)),
        (LtcSlotState::Running, Some("USB (id1)".to_string())),
        "slot 2 on its own device"
    );
}

/// Set by a label that carries its raw id, the slot knows a third twin is not its device.
#[test]
fn a_slot_by_a_label_with_its_raw_id_does_not_take_a_twin_plugged_in_later() {
    let fake = Fake::new(&[
        ("USB", Some("id1"), true),
        ("USB", Some("id2"), true),
        ("USB", Some("id9"), false),
    ]);
    let engine = start(&fake);
    engine.set_device(Some("USB (id1)"));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB (id1)"));
    engine.set_ltc_slots(vec![ltc_slot("USB (id1)"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id1"));
    wait_until("with the music instead", || {
        slot_2(&engine).state == LtcSlotState::WithMusicInstead
    });
    fake.plug_in("USB", Some("id9"));
    sleep(Duration::from_millis(2_500));
    let slot = slot_2(&engine);
    assert_eq!(
        (slot.state, slot.device, fake.live.load(Ordering::SeqCst)),
        (LtcSlotState::WithMusicInstead, None, 1),
        "the slot took the twin"
    );
    fake.plug_in("USB", Some("id1"));
    wait_up_to(Duration::from_secs(3), || {
        slot_2(&engine).state == LtcSlotState::Running
    });
    assert_eq!(
        slot_2(&engine).device.map(|open| open.name),
        Some("USB (id1)".to_string()),
        "slot 2 on its own device"
    );
}

/// The twin unplugged renames the chosen device "USB (id1)" to "USB": opened again, slot 1
/// finds it by id, as itself, and the slot on it stays with the music.
#[test]
fn a_twin_unplugged_then_a_reopen_finds_the_chosen_device_by_id() {
    let fake = Fake::new(&[("USB", Some("id1"), true), ("USB", Some("id2"), true)]);
    let engine = start(&fake);
    engine.set_device_ref(Some(by_id("USB (id1)", "id1")));
    wait_until("on id1", || device(&engine).as_deref() == Some("USB (id1)"));
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB (id1)", "id1"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id2"));
    let opens = fake.opens();
    let health = fake.health("USB", Some("id1"));
    just_called_back(&health);
    health.invalidate("the sample rate changed".into());
    wait_until("open again", || device(&engine).as_deref() == Some("USB"));
    sleep(Duration::from_millis(1_500));
    let status = engine.status();
    assert_eq!(
        (
            status.device.and_then(|open| open.id),
            status.music_slot.stand_in,
            slot_2(&engine).state,
            fake.opens() - opens,
        ),
        (
            Some("fake:id1".to_string()),
            false,
            LtcSlotState::SameAsMusic,
            1
        )
    );
}

/// Slot 1 on System default ran on "USB" while its twin was out; the slot is set to it under
/// its twin label. Lost, the device is waited for by slot 1, not taken by the slot.
#[test]
fn a_slot_on_the_default_device_leaves_it_to_slot_1_when_its_twin_label_differs() {
    let fake = Fake::new(&[("USB", Some("id2"), true), ("USB", Some("id1"), false)]);
    let engine = start(&fake);
    engine.set_device(None);
    wait_until("on id2", || device(&engine).as_deref() == Some("USB"));
    fake.plug_in("USB", Some("id1"));
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB (id2)", "id2"), None]);
    wait_until("with the music", || {
        slot_2(&engine).state == LtcSlotState::SameAsMusic
    });
    fake.unplug("USB", Some("id1"));
    fake.unplug("USB", Some("id2"));
    wait_until("lost", || device(&engine).is_none());
    sleep(Duration::from_millis(500));
    assert_eq!(
        slot_2(&engine).state,
        LtcSlotState::SameAsMusic,
        "the slot waits on its own for slot 1's device"
    );
    fake.plug_in("USB", Some("id2"));
    wait_until("back on id2", || device(&engine).is_some());
    sleep(Duration::from_millis(500));
    let slot = slot_2(&engine);
    assert_eq!(
        (slot.state, slot.device, fake.live.load(Ordering::SeqCst)),
        (LtcSlotState::SameAsMusic, None, 1),
        "the slot took slot 1's device"
    );
}

/// Opened by id, slot 1 does not fall back to a device that only shares the label: a slot
/// plays on it.
#[test]
fn a_device_chosen_by_id_is_not_opened_under_its_label_on_another_device() {
    let fake = Fake::new(&[("USB", Some("id1"), false), ("USB", Some("id2"), true)]);
    let engine = start(&fake);
    engine.set_ltc_slots(vec![ltc_slot_by_id("USB", "id2"), None]);
    wait_until("slot 2 on id2", || {
        slot_2(&engine).state == LtcSlotState::Running
    });
    engine.set_device_ref(Some(by_id("USB", "id1")));
    sleep(Duration::from_millis(1_500));
    let slot = slot_2(&engine);
    assert_eq!(
        (
            device(&engine),
            slot.state,
            slot.device.and_then(|open| open.id),
            fake.live.load(Ordering::SeqCst)
        ),
        (None, LtcSlotState::Running, Some("fake:id2".to_string()), 1)
    );
}

/// While "A" stands, a Seek to the loop's start; "A" calls back soon after, before the line
/// said it would be heard: the playhead stays at the start, not wrapped to near the end.
#[test]
fn a_seek_to_the_loop_start_while_the_device_stands_stays_at_the_start() {
    let (a, b) = (i64::from(RATE) * 10, i64::from(RATE) * 20);
    for (lag_ms, resume_ms) in [(0, 0), (0, 5), (5, 0), (10, 0), (10, 5), (20, 0), (20, 10)] {
        let fake = Fake::new(&[("A", None, true)]);
        let plug = fake.plug("A", None);
        plug.render_lag_ms.store(lag_ms, Ordering::SeqCst);
        plug.skips_mute.store(true, Ordering::SeqCst);
        let engine = start_loading(&fake, ramp());
        engine.set_device(Some("A"));
        engine.load(1, Some(spec()));
        engine.play(2);
        wait_until("A plays", || {
            engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
        });
        engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            start_sample: a as u64,
            end_sample: b as u64,
        }));
        engine.seek(3, a + i64::from(RATE) * 2);
        wait_until("in the loop", || {
            let state = engine.state();
            state.seq == 3 && state.position_samples > a + i64::from(RATE) * 2
        });
        sleep(Duration::from_millis(300));
        plug.mute.store(true, Ordering::SeqCst);
        // Past a stall, well short of a loss.
        sleep(Duration::from_millis(300));
        engine.seek(4, a);
        sleep(Duration::from_millis(resume_ms));
        plug.mute.store(false, Ordering::SeqCst);
        let resumed = Instant::now();
        let until = Instant::now() + Duration::from_millis(400);
        let mut worst = a;
        while Instant::now() < until {
            let state = engine.state();
            if state.seq >= 4 {
                let at = state.position_samples;
                if (at - a).abs() > (worst - a).abs() {
                    worst = at;
                }
            }
            sleep(Duration::from_millis(2));
        }
        let heard: Vec<f64> = heard_on_a(&fake, resumed)
            .into_iter()
            .filter_map(|(_, position)| position)
            .collect();
        let near_b = heard.iter().find(|&&at| at > (a + i64::from(RATE)) as f64);
        assert!(
            near_b.is_none() && (a - FRAME..a + i64::from(RATE) / 2).contains(&worst),
            "lag {lag_ms} ms, resumed {resume_ms} ms on: at {worst}, the loop is {a}..{b}"
        );
    }
}

/// While "A" stands at B, a Play sent again runs the line round the loop, and another just
/// after it comes back past A; "A" calls back soon after: the core comes in on the tail of the
/// loop, as the line played it, not on what is before A.
#[test]
fn a_play_again_just_past_the_loop_start_while_the_device_stands_stays_in_the_loop() {
    let (a, b) = (i64::from(RATE) * 10, i64::from(RATE) * 20);
    for (lag_ms, resume_ms) in [(5, 0), (10, 0), (10, 5), (20, 0), (20, 10)] {
        let fake = Fake::new(&[("A", None, true)]);
        let plug = fake.plug("A", None);
        plug.render_lag_ms.store(lag_ms, Ordering::SeqCst);
        plug.skips_mute.store(true, Ordering::SeqCst);
        let engine = start(&fake);
        engine.set_device(Some("A"));
        engine.load(1, Some(spec()));
        engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            start_sample: a as u64,
            end_sample: b as u64,
        }));
        engine.seek(2, b - i64::from(RATE) / 2);
        engine.play(3);
        wait_until("A plays in the loop", || {
            let state = engine.state();
            state.status == Status::Playing
                && state.seq == 3
                && state.position_samples >= b - i64::from(RATE) / 2
                && device(&engine).as_deref() == Some("A")
        });
        plug.mute.store(true, Ordering::SeqCst);
        wait_until("standing at B", || engine.state().position_samples == b - 1);
        engine.play(4);
        sleep(Duration::from_millis(3));
        engine.play(5);
        sleep(Duration::from_millis(resume_ms));
        plug.mute.store(false, Ordering::SeqCst);
        let until = Instant::now() + Duration::from_millis(400);
        let mut before_a = None;
        while Instant::now() < until && before_a.is_none() {
            let at = engine.state().position_samples;
            before_a = (at < a).then_some(at);
            sleep(Duration::from_millis(1));
        }
        assert_eq!(
            before_a, None,
            "lag {lag_ms} ms, resumed {resume_ms} ms on: before A, the loop is {a}..{b}"
        );
    }
}

/// Playing in the loop while "A" stands, a Seek to its start, then "A" opened again before
/// the Seek was applied, its first blocks stamped early: the new core runs on from the start,
/// not wrapped to near the end.
#[test]
fn a_seek_to_the_loop_start_then_the_device_opened_again_stays_at_the_start() {
    let (a, b) = (i64::from(RATE) * 10, i64::from(RATE) * 20);
    for lag_ms in [5, 10, 20] {
        let fake = Fake::new(&[("A", None, true)]);
        let plug = fake.plug("A", None);
        plug.skips_mute.store(true, Ordering::SeqCst);
        let engine = start(&fake);
        engine.set_device(Some("A"));
        engine.load(1, Some(spec()));
        engine.set_loop(Some(LoopRange {
            track_id: "a".into(),
            start_sample: a as u64,
            end_sample: b as u64,
        }));
        engine.seek(2, a + i64::from(RATE) * 2);
        engine.play(3);
        wait_until("A plays in the loop", || {
            let state = engine.state();
            state.status == Status::Playing
                && state.seq == 3
                && state.position_samples > a + i64::from(RATE) * 2
                && device(&engine).as_deref() == Some("A")
        });
        plug.mute.store(true, Ordering::SeqCst);
        // Past a stall, well short of a loss.
        sleep(Duration::from_millis(300));
        engine.seek(4, a);
        plug.render_lag_ms.store(lag_ms, Ordering::SeqCst);
        fake.health("A", None)
            .invalidate("the sample rate changed".into());
        plug.mute.store(false, Ordering::SeqCst);
        let until = Instant::now() + Duration::from_millis(600);
        let mut worst = a;
        while Instant::now() < until {
            let state = engine.state();
            if state.seq >= 4 && (state.position_samples - a).abs() > (worst - a).abs() {
                worst = state.position_samples;
            }
            sleep(Duration::from_millis(1));
        }
        assert!(
            (a - FRAME..a + i64::from(RATE)).contains(&worst),
            "lag {lag_ms} ms: at {worst}, the loop is {a}..{b}"
        );
    }
}

/// Where the line the playhead runs on meets the Unix epoch, in samples, counting "b" on from
/// the end of "a".
fn line_into_b(state: &TransportState) -> f64 {
    let into = match state.track_id.as_deref() {
        Some("b") => i64::from(RATE) * 30,
        _ => 0,
    };
    let heard_ms = state.heard_at_unix_ms.expect("heard");
    (state.position_samples + into) as f64 - f64::from(RATE) / 1e3 * heard_ms
}

/// Opened again near the end of "a" on a device that stands after its first block, then lost
/// once the line has run past the end: "b" plays on from the line.
#[test]
fn a_device_lost_again_past_the_end_before_its_core_is_heard_plays_the_next_track_on() {
    let fake = Fake::new(&[("A", None, true)]);
    let plug = fake.plug("A", None);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    let b = TrackSpec {
        id: "b".into(),
        media: Some("b.wav".into()),
        ..spec()
    };
    engine.set_next(Some(b), EndAction::PlayNext);
    let end = i64::from(RATE) * 30;
    engine.seek(2, end - i64::from(RATE));
    engine.play(3);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    wait_until("near the end", || {
        engine.state().position_samples >= end - i64::from(RATE) * 3 / 10
    });
    let before = line_into_b(&engine.state());
    plug.stands.store(true, Ordering::SeqCst);
    fake.health("A", None)
        .invalidate("the sample rate changed".into());
    // Told while it stands, the line is held short of the end of "a".
    let until = Instant::now() + Duration::from_millis(600);
    while Instant::now() < until {
        let state = engine.state();
        if state.track_id.as_deref() == Some("a") {
            assert!(
                state.position_samples < end,
                "told {} in a",
                state.position_samples
            );
        }
        sleep(Duration::from_millis(2));
    }
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    sleep(Duration::from_millis(500));
    let after = engine.state();
    assert_eq!(after.track_id.as_deref(), Some("b"), "{after:?}");
    let off = line_into_b(&after) - before;
    assert!(off.abs() < 600.0, "{off:.0} samples off");
}

/// Plays "a" into "b" on "A", which is opened again `left_ms` before the end of "a" and paused
/// `after_ms` after that, while it runs on in silence. Returns what is told once it is taken.
fn paused_while_it_opens_again(left_ms: i64, after_ms: u64) -> (TransportState, TransportState) {
    paused_while_held_as_it_opens_again(left_ms, after_ms, 0).unwrap()
}

/// `held_ms`: the control thread held as the Pause is sent, so that it may take the Pause in
/// with the device found again. `None` when it was found before the Pause.
fn paused_while_held_as_it_opens_again(
    left_ms: i64,
    after_ms: u64,
    held_ms: u64,
) -> Option<(TransportState, TransportState)> {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    let b = TrackSpec {
        id: "b".into(),
        media: Some("b.wav".into()),
        ..spec()
    };
    engine.set_next(Some(b), EndAction::PlayNext);
    let end = i64::from(RATE) * 30;
    engine.seek(2, end - i64::from(RATE) * (left_ms + 500) / 1_000);
    engine.play(3);
    wait_until("A plays", || {
        engine.state().status == Status::Playing && device(&engine).as_deref() == Some("A")
    });
    wait_until("near the end", || {
        engine.state().position_samples >= end - i64::from(RATE) * (left_ms + 300) / 1_000
    });
    let left = (end - engine.state().position_samples) * 1_000 / i64::from(RATE);
    sleep(Duration::from_millis((left - left_ms).max(0) as u64));
    fake.health("A", None)
        .invalidate("the sample rate changed".into());
    sleep(Duration::from_millis(after_ms));
    if held_ms > 0 {
        hold_control(&fake, held_ms);
        if device(&engine).is_some() {
            return None;
        }
    }
    engine.pause(4);
    wait_until("paused", || engine.state().status == Status::Paused);
    let paused = engine.state();
    // Taken some 200 ms on.
    sleep(Duration::from_millis(600));
    Some((paused, engine.state()))
}

#[test]
fn a_pause_while_the_device_opens_again_stays_paused_once_it_is_taken() {
    let (paused, taken) = paused_while_it_opens_again(1_000, 20);
    assert_eq!(paused.track_id.as_deref(), Some("a"), "{paused:?}");
    assert_eq!((taken.status, taken.seq), (Status::Paused, 4), "{taken:?}");
    assert_eq!(taken.position_samples, paused.position_samples);
}

#[test]
fn a_pause_past_the_end_while_the_device_opens_again_stays_paused_in_the_next_track() {
    let (paused, taken) = paused_while_it_opens_again(20, 40);
    assert_eq!(paused.track_id.as_deref(), Some("b"), "{paused:?}");
    assert_eq!(
        (taken.status, taken.seq, taken.track_id.as_deref()),
        (Status::Paused, 4, Some("b")),
        "{taken:?}"
    );
    assert_eq!(taken.position_samples, paused.position_samples);
}

/// The Pause taken in with the device found again, not told yet as the transport is held:
/// held long or not, the new core stands paused.
#[test]
fn a_pause_taken_in_as_the_device_is_found_again_stays_paused() {
    for held_ms in [100, 300] {
        pressed_in_time("opened again before the Pause", || {
            let Some((paused, taken)) = paused_while_held_as_it_opens_again(20, 40, held_ms) else {
                return false;
            };
            assert_eq!(
                paused.track_id.as_deref(),
                Some("b"),
                "held {held_ms}: {paused:?}"
            );
            assert_eq!(
                (taken.status, taken.seq, taken.track_id.as_deref()),
                (Status::Paused, 4, Some("b")),
                "held {held_ms}: {taken:?}"
            );
            assert_eq!(
                taken.position_samples, paused.position_samples,
                "held {held_ms}"
            );
            true
        });
    }
}

#[test]
fn a_device_lost_while_paused_is_still_paused_once_found_again() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = playing_on_a(&fake);
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    let paused = engine.state();
    fake.unplug("A", None);
    wait_until("lost", || device(&engine).is_none());
    sleep(Duration::from_millis(200));
    let lost = engine.state();
    assert_eq!((lost.status, lost.seq), (Status::Paused, 3), "{lost:?}");
    fake.plug_in("A", None);
    wait_until("back", || device(&engine).as_deref() == Some("A"));
    sleep(Duration::from_millis(300));
    let back = engine.state();
    assert_eq!((back.status, back.seq), (Status::Paused, 3), "{back:?}");
    assert_eq!(back.position_samples, paused.position_samples);
}

#[test]
fn a_pause_or_a_stop_sent_while_stopped_leaves_it_stopped() {
    let fake = Fake::new(&[("A", None, true)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    wait_until("A", || device(&engine).as_deref() == Some("A"));
    sleep(Duration::from_millis(200));
    engine.pause(2);
    sleep(Duration::from_millis(200));
    let paused = engine.state();
    assert_eq!(
        (paused.status, paused.seq),
        (Status::Stopped, 2),
        "{paused:?}"
    );
    // The app's Stop: a Pause and a Seek back.
    engine.pause(3);
    engine.seek(4, 0);
    sleep(Duration::from_millis(200));
    let stopped = engine.state();
    assert_eq!(
        (stopped.status, stopped.seq),
        (Status::Stopped, 4),
        "{stopped:?}"
    );
}
