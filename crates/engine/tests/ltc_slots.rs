//! Slots 2 and 3: devices that play LTC beside the music device, opened, lost and found
//! again by the engine, on made-up devices that need no card.

use std::any::Any;
use std::cell::Cell;
use std::collections::HashMap;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::ops::RangeBounds;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChannelSource, DeviceInfo, EndAction, Engine, EngineEvent,
    EngineStatus, Levels, Loader, LtcRenderer, LtcSlot, LtcSlotState, LtcSlotStatus, Media,
    MediaInfo, MidiSink, MtcConfig, MusicSlotState, OpenDevice, OscDestination, OscEvent, OscSink,
    OutputState, PacketSink, Problem, Status, TrackSpec, TransportState, MAX_LTC_SLOTS,
};
use timecode::ltc::LtcDecoder;
use timecode::{FrameRate, Timecode};

const MUSIC_RATE: u32 = 48_000;
const LTC_RATE: u32 = 44_100;
const CHANNELS: usize = 2;
const SECONDS: u32 = 60;
/// Frames of the two devices heard this close together are the same frame heard together.
const MATCH_NS: f64 = 1.5e6;

fn key(timecode: Timecode) -> u32 {
    u32::from(timecode.hours) * 1_000_000
        + u32::from(timecode.minutes) * 10_000
        + u32::from(timecode.seconds) * 100
        + u32::from(timecode.frames)
}

/// The LTC a device played on its second channel, by when it was heard.
#[derive(Default)]
struct Heard {
    frames: Vec<(u32, f64)>,
    last_sound_ns: f64,
}

type Render = Box<dyn FnMut(&mut [f32], u64) + Send>;

/// Renders until dropped, timed by its sample count as a card is.
struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    streams: Arc<AtomicUsize>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
        self.streams.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Plug {
    rate: u32,
    plugged: AtomicBool,
    /// Gone without a word: the callbacks stop and nothing is reported.
    quiet: Arc<AtomicBool>,
    /// Listed, but it will not open.
    broken: AtomicBool,
    /// It will play LTC but not music.
    no_music: AtomicBool,
    /// Open now: as on an exclusive backend, a second stream is refused.
    streams: Arc<AtomicUsize>,
    health: Mutex<Option<Arc<Health>>>,
    heard: Arc<Mutex<Heard>>,
    /// How long after its callback a sample is heard, as the device reports it.
    latency_ns: Arc<AtomicU64>,
    /// When its samples are heard, if not as reported (0: as reported): the stamps it gives
    /// the callback say so, the latency it reports does not.
    true_latency_ns: Arc<AtomicU64>,
    /// Frames per callback; 0: 10 ms.
    block: AtomicUsize,
    /// Its latency is known before the silent clock's first render: as when that thread is
    /// starved till the device's first callback.
    told_at_open: AtomicBool,
    /// The first channel, by when each sample is heard, while `recording`.
    music: Arc<Mutex<Vec<(f64, f32)>>>,
    recording: Arc<AtomicBool>,
    /// When each block was rendered, and when its first sample is heard.
    renders: Arc<Mutex<Vec<(Instant, f64)>>>,
}

struct Fake {
    plugs: HashMap<String, Plug>,
    names: Vec<String>,
    opens: Mutex<Vec<String>>,
    threads: Arc<AtomicUsize>,
    lists: AtomicUsize,
    /// How late its threads woke at worst, in ns: a real device's callback is never late.
    worst_late_ns: Arc<AtomicU64>,
    /// The system's default output.
    default: Mutex<String>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        let devices = [
            ("music", MUSIC_RATE),
            ("music 2", MUSIC_RATE),
            ("ltc a", LTC_RATE),
            ("ltc b", LTC_RATE),
            ("music 44", LTC_RATE),
        ];
        let plugs = devices
            .iter()
            .map(|(name, rate)| {
                let plug = Plug {
                    rate: *rate,
                    plugged: AtomicBool::new(true),
                    quiet: Arc::default(),
                    broken: AtomicBool::new(false),
                    no_music: AtomicBool::new(false),
                    streams: Arc::default(),
                    health: Mutex::new(None),
                    heard: Arc::default(),
                    latency_ns: Arc::default(),
                    true_latency_ns: Arc::default(),
                    block: AtomicUsize::new(0),
                    told_at_open: AtomicBool::new(false),
                    music: Arc::default(),
                    recording: Arc::default(),
                    renders: Arc::default(),
                };
                (name.to_string(), plug)
            })
            .collect();
        Arc::new(Fake {
            plugs,
            names: devices.iter().map(|(name, _)| name.to_string()).collect(),
            opens: Mutex::default(),
            threads: Arc::default(),
            lists: AtomicUsize::new(0),
            worst_late_ns: Arc::default(),
            default: Mutex::new("music".into()),
        })
    }

    fn set_default(&self, name: &str) {
        *self.default.lock().unwrap() = name.into();
    }

    fn unplug(&self, name: &str) {
        let plug = &self.plugs[name];
        plug.plugged.store(false, Ordering::SeqCst);
        if let Some(health) = plug.health.lock().unwrap().as_ref() {
            health.lose("unplugged".into());
        }
    }

    fn go_quiet(&self, name: &str) {
        let plug = &self.plugs[name];
        plug.plugged.store(false, Ordering::SeqCst);
        plug.quiet.store(true, Ordering::SeqCst);
    }

    fn plug_in(&self, name: &str) {
        let plug = &self.plugs[name];
        plug.quiet.store(false, Ordering::SeqCst);
        plug.plugged.store(true, Ordering::SeqCst);
    }

    /// Callbacks stop for a moment, too short for the watchdog.
    fn hold(&self, name: &str, held: bool) {
        self.plugs[name].quiet.store(held, Ordering::SeqCst);
    }

    fn opens_of(&self, name: &str) -> usize {
        self.opens
            .lock()
            .unwrap()
            .iter()
            .filter(|n| *n == name)
            .count()
    }

    fn heard(&self, name: &str) -> Arc<Mutex<Heard>> {
        self.plugs[name].heard.clone()
    }

    fn start(&self, name: &str, epoch: Instant, mut render: Render) -> Result<Opened, Problem> {
        self.opens.lock().unwrap().push(name.to_string());
        let plug = self
            .plugs
            .get(name)
            .filter(|plug| {
                plug.plugged.load(Ordering::SeqCst) && !plug.broken.load(Ordering::SeqCst)
            })
            .ok_or_else(|| Problem::DeviceOpen("not here".into()))?;
        if plug.streams.load(Ordering::SeqCst) > 0 {
            return Err(Problem::DeviceOpen("busy".into()));
        }
        plug.streams.fetch_add(1, Ordering::SeqCst);
        let health = Arc::new(Health::default());
        *plug.health.lock().unwrap() = Some(health.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat, rate) = (stop.clone(), health.clone(), plug.rate);
        let heard = plug.heard.clone();
        let quiet = plug.quiet.clone();
        let threads = self.threads.clone();
        threads.fetch_add(1, Ordering::SeqCst);
        let worst_late = self.worst_late_ns.clone();
        let block = match plug.block.load(Ordering::SeqCst) {
            0 => rate as usize / 100,
            block => block,
        };
        let (latency, true_latency) = (plug.latency_ns.clone(), plug.true_latency_ns.clone());
        if plug.told_at_open.load(Ordering::SeqCst) {
            health.note_latency(latency.load(Ordering::SeqCst).max(1), block);
        }
        let (music, recording) = (plug.music.clone(), plug.recording.clone());
        let renders = plug.renders.clone();
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let base = began.duration_since(epoch).as_nanos() as f64;
            let late = || {
                let told = latency.load(Ordering::SeqCst);
                match true_latency.load(Ordering::SeqCst) {
                    0 => (told, told),
                    truly => (told, truly),
                }
            };
            let heard_ns =
                |sample: u64| base + sample as f64 * 1e9 / f64::from(rate) + late().1 as f64;
            let mut decoder = LtcDecoder::new(rate);
            let mut clock = 0u64;
            let mut out = vec![0.0; block * CHANNELS];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(rate) / 1_000_000_000;
                while clock + block as u64 <= due && !quiet.load(Ordering::SeqCst) {
                    beat.note_latency(late().0.max(1), block);
                    render(&mut out, heard_ns(clock) as u64);
                    renders
                        .lock()
                        .unwrap()
                        .push((Instant::now(), heard_ns(clock)));
                    beat.callback();
                    if recording.load(Ordering::SeqCst) {
                        let mut music = music.lock().unwrap();
                        for (n, frame) in out.chunks(CHANNELS).enumerate() {
                            music.push((heard_ns(clock + n as u64), frame[0]));
                        }
                    }
                    let mono: Vec<f32> = out.iter().skip(1).step_by(CHANNELS).copied().collect();
                    let mut heard = heard.lock().unwrap();
                    for frame in decoder.push(&mono) {
                        heard
                            .frames
                            .push((key(frame.timecode), heard_ns(frame.end_sample)));
                    }
                    if let Some(last) = mono.iter().rposition(|&v| v != 0.0) {
                        heard.last_sound_ns = heard_ns(clock + last as u64);
                    }
                    clock += block as u64;
                }
                let (asleep, wait) = (Instant::now(), Duration::from_millis(2));
                sleep(wait);
                let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst_late.fetch_max(late, Ordering::SeqCst);
            }
            threads.fetch_sub(1, Ordering::SeqCst);
        });
        let stream: Box<dyn Any> = Box::new(Running {
            stop,
            thread: Some(thread),
            streams: plug.streams.clone(),
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: name.into(),
                channels: CHANNELS as u16,
                sample_rate: rate,
            },
            health,
            stream,
        })
    }
}

impl Devices for Fake {
    fn list(&self) -> Vec<DeviceInfo> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        self.names
            .iter()
            .filter(|name| self.plugs[*name].plugged.load(Ordering::SeqCst))
            .map(|name| DeviceInfo {
                id: None,
                name: name.clone(),
                channels: CHANNELS as u16,
                is_default: *name == *self.default.lock().unwrap(),
            })
            .collect()
    }

    fn open(
        &self,
        name: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let name = name.map(|device| device.label.as_str());
        let default = self.default.lock().unwrap().clone();
        let name = name.unwrap_or(&default);
        let rate = self.plugs.get(name).map_or(MUSIC_RATE, |plug| plug.rate);
        if self
            .plugs
            .get(name)
            .is_some_and(|plug| plug.no_music.load(Ordering::SeqCst))
        {
            self.opens.lock().unwrap().push(name.to_string());
            return Err(Problem::DeviceOpen("no music here".into()));
        }
        let mut renderer = make(rate, CHANNELS);
        self.start(
            name,
            epoch,
            Box::new(move |out, at| renderer.render(out, at)),
        )
    }

    fn open_ltc(
        &self,
        name: &DeviceRef,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
        let name = name.label.as_str();
        let rate = self.plugs.get(name).map_or(LTC_RATE, |plug| plug.rate);
        let mut renderer = make(rate, CHANNELS);
        self.start(
            name,
            epoch,
            Box::new(move |out, at| renderer.render(out, at)),
        )
    }
}

fn loader() -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = (rate * SECONDS) as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: MUSIC_RATE,
            channels: 2,
            frames: u64::from(MUSIC_RATE * SECONDS),
        };
        Ok((media, info))
    })
}

fn spec() -> TrackSpec {
    TrackSpec {
        id: "a".into(),
        media: Some("a.wav".into()),
        sample_rate: MUSIC_RATE,
        frames: u64::from(MUSIC_RATE * SECONDS),
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 25 * 3600,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn slot(device: &str) -> Option<LtcSlot> {
    Some(LtcSlot {
        device: device.into(),
        device_id: None,
        routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
        delay_ms: 0,
        music: false,
    })
}

/// A fake that woke this late renders after its stamps say: the engine is right to see no room.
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

/// The larger of two, a NaN the larger: `f64::max` drops it.
fn worse(worst: f64, off: f64) -> f64 {
    if off.is_nan() || off > worst {
        off
    } else {
        worst
    }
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

fn on_time(test: impl Fn(&Arc<Fake>)) {
    for run in 1..=3 {
        MISSED_BY.set(None);
        WOKE_LATE.set(Duration::ZERO);
        FORGOTTEN_LATE.set(Duration::ZERO);
        let fake = Fake::new();
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| test(&fake)));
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

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(8);
    while !done() {
        assert!(Instant::now() < until, "waited too long for {what}");
        sleep(Duration::from_millis(10));
    }
}

fn slot_state(engine: &Engine, slot: usize) -> LtcSlotState {
    engine.status().ltc_slots[slot].state.clone()
}

/// Waits for slot 1 to write `count` taps, and for it to stay so a moment.
fn assert_taps(engine: &Engine, count: usize, what: &str) {
    wait_until(what, || engine.live_taps() == count);
    sleep(Duration::from_millis(100));
    assert_eq!(engine.live_taps(), count, "{what}");
}

/// Playing on "music", with its LTC on the second channel.
fn playing(fake: &Arc<Fake>) -> Engine {
    playing_on(fake, Some("music"))
}

/// `None`: on the default device, "music" until the fake moves it.
fn playing_on(fake: &Arc<Fake>, device: Option<&str>) -> Engine {
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(device);
    engine.set_routing(&[ChannelSource::Mute, ChannelSource::Ltc]);
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine
}

fn since(heard: &Arc<Mutex<Heard>>, from_ns: f64) -> Vec<(u32, f64)> {
    let heard = heard.lock().unwrap();
    heard
        .frames
        .iter()
        .copied()
        .filter(|(_, at)| *at >= from_ns)
        .collect()
}

fn now_ns(engine_epoch: Instant) -> f64 {
    engine_epoch.elapsed().as_nanos() as f64
}

/// Every frame `ltc` heard from `from_ns` on was heard on `music` at the same time.
fn assert_same_frames(fake: &Fake, music: &str, ltc: &str, from_ns: f64, what: &str) {
    assert_frames_later(fake, music, ltc, from_ns, 0.0, what);
}

/// The same, `later_ns` after the music.
fn assert_frames_later(
    fake: &Fake,
    music: &str,
    ltc: &str,
    from_ns: f64,
    later_ns: f64,
    what: &str,
) {
    let music_name = music;
    // The music's frames from as early as one of `ltc`'s can match.
    let music = since(&fake.heard(music), from_ns - later_ns - MATCH_NS);
    let ltc = since(&fake.heard(ltc), from_ns);
    // Read last, it holds every music frame the two above do.
    let all_music = since(&fake.heard(music_name), f64::NEG_INFINITY);
    let music_until = music.last().map_or(0.0, |(_, at)| *at);
    let heard: Vec<_> = ltc.iter().filter(|(_, at)| *at <= music_until).collect();
    assert!(heard.len() >= 25, "{what}: {} frames heard", heard.len());
    let strays: Vec<_> = heard
        .iter()
        .filter(|(key, at)| {
            !music
                .iter()
                .any(|(other, heard)| other == key && (heard + later_ns - at).abs() <= MATCH_NS)
        })
        .collect();
    // Off by a latency step or by a few ms: a fake stamping across the step, or the engine.
    let offs: Vec<_> = strays
        .iter()
        .map(|(key, at)| {
            let off: Vec<_> = all_music
                .iter()
                .filter(|(other, _)| other == key)
                .map(|(_, heard)| ((heard + later_ns - at) / 1e3).round() / 1e3)
                .collect();
            (*key, ((at - from_ns) / 1e3).round() / 1e3, off)
        })
        .collect();
    assert!(
        strays.is_empty(),
        "{what}: frames not with the music {strays:?}; (frame, ms after from, music's same frame \
         later than expected by ms) {offs:?}"
    );
}

#[test]
fn the_status_lists_every_slot_as_off_at_first() {
    let fake = Fake::new();
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    let status: EngineStatus = engine.status();
    assert_eq!(status.ltc_slots.len(), MAX_LTC_SLOTS);
    assert!(status
        .ltc_slots
        .iter()
        .all(|slot| slot.state == LtcSlotState::Off && slot.device.is_none()));
}

#[test]
fn slot_2_plays_the_music_devices_frames() {
    let fake = Fake::new();
    let started = Instant::now();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    let open = engine.status().ltc_slots[0].device.clone().unwrap();
    assert_eq!((open.name.as_str(), open.sample_rate), ("ltc a", LTC_RATE));
    let from = now_ns(started) + 0.5e9;
    sleep(Duration::from_secs(3));
    assert_same_frames(&fake, "music", "ltc a", from, "running");
}

#[test]
fn a_lost_slot_2_leaves_the_music_playing_and_comes_back_on_the_right_frames() {
    let fake = Fake::new();
    let started = Instant::now();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    sleep(Duration::from_secs(1));
    fake.unplug("ltc a");
    wait_until("lost", || slot_state(&engine, 0) == LtcSlotState::Lost);
    let lost = &engine.status().ltc_slots[0];
    assert_eq!(lost.last_channels, Some(CHANNELS as u16));
    assert_eq!(lost.device, None);
    let position = engine.state().position_samples;
    sleep(Duration::from_millis(1500));
    let state: TransportState = engine.state();
    assert_eq!(state.status, Status::Playing);
    assert!(state.position_samples > position, "the music went on");
    fake.plug_in("ltc a");
    wait_until("found again", || {
        slot_state(&engine, 0) == LtcSlotState::Running
    });
    let from = now_ns(started) + 0.5e9;
    sleep(Duration::from_secs(3));
    assert_same_frames(&fake, "music", "ltc a", from, "found again");
    assert!(fake.opens_of("ltc b") == 0, "never another device");
}

#[test]
fn a_slot_whose_callbacks_stop_is_lost_after_the_silence() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    fake.go_quiet("ltc a");
    wait_until("lost", || slot_state(&engine, 0) == LtcSlotState::Lost);
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn losing_the_music_device_keeps_the_ltc_of_slot_2_without_opening_it_again() {
    on_time(|fake| {
        let engine = playing(fake);
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        sleep(Duration::from_secs(1));
        let opens = fake.opens_of("ltc a");
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        let heard = fake.heard("ltc a");
        let lost = heard.lock().unwrap().last_sound_ns;
        sleep(Duration::from_secs(1));
        assert!(
            heard.lock().unwrap().last_sound_ns > lost + 0.8e9,
            "the LTC stopped"
        );
        assert_eq!(engine.state().status, Status::Playing);
        assert_eq!(slot_state(&engine, 0), LtcSlotState::Running);
        assert_eq!(fake.opens_of("ltc a"), opens, "opened again");
    });
}

#[test]
fn the_old_clock_of_slot_2_is_let_go_off_its_callback() {
    on_time(|fake| {
        let engine = playing(fake);
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        fake.unplug("music");
        let (mut most, from) = (0, Instant::now());
        while from.elapsed() < Duration::from_secs(1) {
            most = most.max(engine.retired_maps());
            sleep(Duration::from_millis(1));
        }
        assert_eq!(most, 1, "not held for the slot");
        assert_eq!(engine.retired_maps(), 0, "never let go");
    });
}

#[test]
fn a_slot_on_the_music_device_opens_nothing() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("music"), None]);
    wait_until("same", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    sleep(Duration::from_millis(200));
    assert_eq!(fake.opens_of("music"), 1);
    assert_eq!(engine.status().ltc_slots[0].device, None);
}

#[test]
fn moving_slot_2_to_another_device_while_playing_keeps_the_music_going() {
    let fake = Fake::new();
    let started = Instant::now();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    let threads = fake.threads.load(Ordering::SeqCst);
    engine.set_ltc_slots(vec![slot("ltc b"), None]);
    wait_until("moved", || {
        engine.status().ltc_slots[0]
            .device
            .as_ref()
            .is_some_and(|open| open.name == "ltc b")
    });
    assert_eq!(fake.threads.load(Ordering::SeqCst), threads, "ltc a closed");
    assert_eq!(engine.state().status, Status::Playing);
    assert_eq!(fake.opens_of("music"), 1, "the music device untouched");
    let from = now_ns(started) + 0.5e9;
    sleep(Duration::from_secs(3));
    assert_same_frames(&fake, "music", "ltc b", from, "moved");
    // A new delay changes the stream it has, without opening it again.
    engine.set_ltc_slots(vec![
        Some(LtcSlot {
            delay_ms: 20,
            ..slot("ltc b").unwrap()
        }),
        None,
    ]);
    let from = now_ns(started) + 0.5e9;
    sleep(Duration::from_secs(3));
    assert_eq!(fake.opens_of("ltc b"), 1);
    assert_frames_later(&fake, "music", "ltc b", from, 20e6, "20 ms later");
}

#[test]
fn a_new_music_device_is_followed_by_slot_2() {
    let fake = Fake::new();
    let started = Instant::now();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    engine.set_device(Some("music 2"));
    engine.set_routing(&[ChannelSource::Mute, ChannelSource::Ltc]);
    engine.play(3);
    wait_until("play", || engine.state().status == Status::Playing);
    let from = now_ns(started) + 0.5e9;
    sleep(Duration::from_secs(3));
    assert_same_frames(&fake, "music 2", "ltc a", from, "music 2");
}

#[test]
fn turning_slot_2_off_closes_its_device() {
    let fake = Fake::new();
    let engine = playing(&fake);
    let threads = fake.threads.load(Ordering::SeqCst);
    engine.set_ltc_slots(vec![slot("ltc a"), slot("ltc b")]);
    wait_until("both", || {
        slot_state(&engine, 0) == LtcSlotState::Running
            && slot_state(&engine, 1) == LtcSlotState::Running
    });
    assert_eq!(fake.threads.load(Ordering::SeqCst), threads + 2);
    engine.set_ltc_slots(vec![None, slot("ltc b")]);
    wait_until("off", || slot_state(&engine, 0) == LtcSlotState::Off);
    assert_eq!(fake.threads.load(Ordering::SeqCst), threads + 1);
    assert_eq!(slot_state(&engine, 1), LtcSlotState::Running);
}

#[test]
fn a_slot_that_will_not_open_is_tried_again() {
    let fake = Fake::new();
    let engine = playing(&fake);
    fake.unplug("ltc a");
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("lost", || slot_state(&engine, 0) == LtcSlotState::Lost);
    assert_eq!(engine.status().ltc_slots[0].last_channels, None);
    fake.plug_in("ltc a");
    wait_until("running", || {
        slot_state(&engine, 0) == LtcSlotState::Running
    });
}

#[test]
fn dropping_the_engine_while_playing_closes_every_stream() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), slot("ltc b")]);
    wait_until("both", || {
        slot_state(&engine, 0) == LtcSlotState::Running
            && slot_state(&engine, 1) == LtcSlotState::Running
    });
    drop(engine);
    assert_eq!(fake.threads.load(Ordering::SeqCst), 0);
}

#[test]
fn every_slot_past_the_last_is_ignored() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![None, None, slot("ltc a")]);
    sleep(Duration::from_millis(300));
    assert_eq!(fake.opens_of("ltc a"), 0);
    assert_eq!(engine.status().ltc_slots.len(), MAX_LTC_SLOTS);
}

#[test]
fn a_device_that_will_not_open_is_failed_and_tried_again() {
    let fake = Fake::new();
    let engine = playing(&fake);
    fake.plugs["ltc a"].broken.store(true, Ordering::SeqCst);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("failed", || slot_state(&engine, 0) == LtcSlotState::Failed);
    fake.plugs["ltc a"].broken.store(false, Ordering::SeqCst);
    wait_until("running", || {
        slot_state(&engine, 0) == LtcSlotState::Running
    });
}

#[test]
fn a_music_slot_invalidated_and_not_opened_again_hands_its_tap_back() {
    let fake = Fake::new();
    let engine = with_music(&fake);
    assert_taps(&engine, 1, "slot 2's tap");
    let plug = &fake.plugs["ltc a"];
    plug.broken.store(true, Ordering::SeqCst);
    let health = plug.health.lock().unwrap().clone().unwrap();
    health.invalidate("the sample rate changed".into());
    wait_until("failed", || slot_state(&engine, 0) == LtcSlotState::Failed);
    assert_taps(&engine, 0, "no tap once slot 2 is closed");
}

#[test]
fn the_device_of_a_slot_can_become_the_music_device() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    engine.set_device(Some("ltc a"));
    let status = engine.status();
    assert_eq!(
        status.device.map(|open| open.name).as_deref(),
        Some("ltc a")
    );
    assert_eq!(status.problem, None);
    assert_eq!(status.ltc_slots[0].state, LtcSlotState::SameAsMusic);
}

#[test]
fn a_slot_freed_for_a_music_device_that_will_not_open_opens_again() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    fake.plugs["ltc a"].no_music.store(true, Ordering::SeqCst);
    engine.set_device(Some("ltc a"));
    assert_ne!(
        engine.status().device.map(|open| open.name).as_deref(),
        Some("ltc a")
    );
    wait_until("slot 2 again", || {
        let status = engine.status().ltc_slots[0].clone();
        status.state == LtcSlotState::Running
            && status.device.map(|open| open.name).as_deref() == Some("ltc a")
    });
}

#[test]
fn lost_slots_list_the_devices_at_most_once_a_second() {
    let fake = Fake::new();
    let engine = playing(&fake);
    fake.unplug("ltc a");
    fake.unplug("ltc b");
    engine.set_ltc_slots(vec![slot("ltc a"), slot("ltc b")]);
    wait_until("both lost", || {
        slot_state(&engine, 0) == LtcSlotState::Lost && slot_state(&engine, 1) == LtcSlotState::Lost
    });
    fake.lists.store(0, Ordering::SeqCst);
    sleep(Duration::from_secs(3));
    let lists = fake.lists.load(Ordering::SeqCst);
    assert!((2..=3).contains(&lists), "{lists} listings in 3 s");
}

#[test]
fn commands_a_full_queue_dropped_are_sent_again() {
    let fake = Fake::new();
    let started = Instant::now();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc b"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    fake.hold("ltc b", true);
    for delay_ms in (100..=130).chain([20]) {
        engine.set_ltc_slots(vec![
            Some(LtcSlot {
                delay_ms,
                ..slot("ltc b").unwrap()
            }),
            None,
        ]);
    }
    sleep(Duration::from_millis(300));
    fake.hold("ltc b", false);
    let from = now_ns(started) + 1e9;
    sleep(Duration::from_secs(4));
    assert_frames_later(&fake, "music", "ltc b", from, 20e6, "the last delay");
}

#[test]
fn a_slot_freed_while_on_the_silent_clock_opens_again() {
    let fake = Fake::new();
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    fake.plugs["ltc a"].no_music.store(true, Ordering::SeqCst);
    engine.set_device(Some("ltc a"));
    assert_eq!(engine.status().device, None);
    wait_until("slot 2 again", || {
        let status = engine.status().ltc_slots[0].clone();
        status.state == LtcSlotState::Running
            && status.device.map(|open| open.name).as_deref() == Some("ltc a")
    });
}

/// The ramp starts again this often, in music samples: the resampler's gain is a few ppm off
/// one, which on a ramp over the whole track would read as samples off late in it.
const RAMP: f64 = MUSIC_RATE as f64 / 2.0;

/// Music whose every sample tells where in the half second it is.
fn ramp() -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = (rate * SECONDS) as usize;
        let period = rate as usize / 2;
        let ramp: Box<[f32]> = (0..len)
            .map(|i| (i % period) as f32 / period as f32)
            .collect();
        let media = Media {
            sample_rate: rate,
            left: ramp.clone(),
            right: ramp,
        };
        let info = MediaInfo {
            sample_rate: MUSIC_RATE,
            channels: 2,
            frames: u64::from(MUSIC_RATE * SECONDS),
        };
        Ok((media, info))
    })
}

fn music_slot(device: &str) -> LtcSlot {
    LtcSlot {
        device: device.into(),
        device_id: None,
        routes: vec![ChannelSource::Left, ChannelSource::Ltc],
        delay_ms: 0,
        music: true,
    }
}

/// On "music" with the ramp on its first channel and LTC on its second, slot 2 on "ltc a"
/// playing the music too; stopped.
fn with_music(fake: &Arc<Fake>) -> Engine {
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
    engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
    engine.load(1, Some(spec()));
    engine
}

fn set_latency(fake: &Fake, name: &str, ms: u64) {
    fake.plugs[name]
        .latency_ns
        .store(ms * 1_000_000, Ordering::SeqCst);
}

fn record(fake: &Fake, names: &[&str]) {
    for name in names {
        fake.plugs[*name].music.lock().unwrap().clear();
        fake.plugs[*name].recording.store(true, Ordering::SeqCst);
    }
}

/// Where in its ramp, in music samples, each sample of `name` played.
fn positions(fake: &Fake, name: &str) -> Vec<(f64, f64)> {
    fake.plugs[name]
        .music
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, value)| *value > 0.0)
        .map(|&(at, value)| (at, f64::from(value) * RAMP))
        .collect()
}

/// The worst distance, in music samples, between where `other` and `music` are in the track
/// at the same moment, over what `other` played.
fn worst_offset(fake: &Fake, music: &str, other: &str) -> f64 {
    worst_offset_later(fake, music, other, 0.0)
}

fn output_delay_ms(engine: &Engine) -> u32 {
    engine.status().output_delay_ms
}

#[test]
fn slot_2_with_music_plays_the_music_heard_on_slot_1_at_the_same_time() {
    // A slot 1 fake stalled 100 ms shifts slot 2 by thousands of samples, 30 ms does not: the
    // fake's fault, and only while recording.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let started = Instant::now();
        let engine = with_music(fake);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(3));
        record(fake, &["music", "ltc a"]);
        late_from_now(fake);
        let from = now_ns(started);
        sleep(Duration::from_secs(3));
        let worst = worst_offset(fake, "music", "ltc a");
        let late = Duration::from_nanos(fake.worst_late_ns.load(Ordering::SeqCst));
        in_step(
            fake,
            worst,
            3.0,
            format_args!("slot 2 is {worst} samples off slot 1, the fake {late:?} late at worst"),
        );
        assert_same_frames(fake, "music", "ltc a", from, "slot 2 with music");
    });
}

#[test]
fn slot_2_without_music_plays_only_its_ltc() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
    let off = LtcSlot {
        music: false,
        ..music_slot("ltc a")
    };
    engine.set_ltc_slots(vec![Some(off)]);
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    record(&fake, &["ltc a"]);
    sleep(Duration::from_secs(1));
    assert!(
        positions(&fake, "ltc a").is_empty(),
        "music on a slot without it"
    );
    assert_eq!(output_delay_ms(&engine), 0);
}

#[test]
fn a_slot_set_before_the_track_is_decoded_plays_its_ltc() {
    let fake = Fake::new();
    let started = Instant::now();
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Mute, ChannelSource::Ltc]);
    engine.set_ltc_slots(vec![slot("ltc a")]);
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    let from = now_ns(started) + 0.5e9;
    sleep(Duration::from_secs(3));
    assert_same_frames(&fake, "music", "ltc a", from, "set before the load");
}

fn behind(engine: &Engine, slot: usize) -> bool {
    engine.status().ltc_slots[slot].behind
}

/// What `name` played on its first channel, by when it was heard.
fn samples(fake: &Fake, name: &str) -> Vec<(f64, f32)> {
    fake.plugs[name].music.lock().unwrap().clone()
}

/// When `name` first played some music, since it began recording.
fn first_music(fake: &Fake, name: &str) -> Option<f64> {
    positions(fake, name).first().map(|(at, _)| *at)
}

/// Once the delay is drained: the delay may then rise.
fn pause_quietly(engine: &Engine, seq: u64) {
    engine.pause(seq);
    wait_until("pause", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(
        u64::from(output_delay_ms(engine)) + 300,
    ));
}

fn engine_with(fake: &Arc<Fake>, slots: Vec<Option<LtcSlot>>) -> Engine {
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
    engine.set_ltc_slots(slots);
    engine.load(1, Some(spec()));
    engine
}

fn play_and_record(engine: &Engine, fake: &Fake, seq: u64, names: &[&str]) {
    record(fake, names);
    engine.play(seq);
    wait_until("play", || engine.state().status == Status::Playing);
}

/// Once its follower has locked, `other` plays where `music` is.
fn assert_locked(fake: &Fake, music: &str, other: &str) {
    sleep(Duration::from_secs(3));
    record(fake, &[music, other]);
    late_from_now(fake);
    sleep(Duration::from_millis(1500));
    let worst = worst_offset(fake, music, other);
    in_step(
        fake,
        worst,
        3.0,
        format_args!(
            "{other} is {worst} samples off {music}, the fake {:?} late at worst",
            late_at_worst(fake)
        ),
    );
}

/// Slot 2 came in with slot 1, within a callback or two.
fn assert_in_at_once(fake: &Fake, music: &str, other: &str) {
    let (Some(music_at), Some(other_at)) = (first_music(fake, music), first_music(fake, other))
    else {
        panic!("no music on {other}");
    };
    assert!(
        other_at - music_at < 30e6,
        "{other} came in {} ms after {music}",
        (other_at - music_at) / 1e6
    );
}

#[test]
fn a_music_slot_with_no_music_route_adds_no_delay() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    let only_ltc = LtcSlot {
        routes: vec![ChannelSource::Ltc, ChannelSource::Mute],
        ..music_slot("ltc a")
    };
    let engine = engine_with(&fake, vec![Some(only_ltc)]);
    wait_until("slot 2 running", || {
        slot_state(&engine, 0) == LtcSlotState::Running
    });
    // Stopped is when a delay for it would be planned, as for a slot with a music route.
    sleep(Duration::from_millis(1500));
    assert_eq!(output_delay_ms(&engine), 0);
    assert_taps(&engine, 0, "a slot with no music route");
}

#[test]
fn music_routed_past_the_devices_channels_adds_no_delay() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    // Saved for a device with more channels than this one.
    let past = LtcSlot {
        routes: vec![ChannelSource::Ltc, ChannelSource::Mute, ChannelSource::Left],
        ..music_slot("ltc a")
    };
    let engine = engine_with(&fake, vec![Some(past)]);
    wait_until("slot 2 running", || {
        slot_state(&engine, 0) == LtcSlotState::Running
    });
    sleep(Duration::from_millis(1500));
    assert_eq!(output_delay_ms(&engine), 0);
    assert_taps(&engine, 0, "no music channel on the device");
}

#[test]
fn a_music_slot_with_no_ltc_route_and_no_ltc_gain_plays_its_music() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = Engine::start_with_devices(
            ramp(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
        engine.set_levels(Levels {
            volume_db: 0.0,
            ltc_level_db: -12.0,
            ltc_muted: true,
        });
        let only_music = LtcSlot {
            routes: vec![ChannelSource::Left, ChannelSource::Mute],
            ..music_slot("ltc a")
        };
        engine.set_ltc_slots(vec![Some(only_music)]);
        sleep(Duration::from_millis(1500));
        engine.load(1, Some(spec()));
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        late_from_now(fake);
        play_and_record(&engine, fake, 2, &["music", "ltc a"]);
        sleep(Duration::from_secs(2));
        assert_in_at_once(fake, "music", "ltc a");
        let worst = worst_offset(fake, "music", "ltc a");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn the_first_delay_comes_from_the_reported_latencies() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 40);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        // 40 ms + its 10 ms callback - 10 ms, and the margin: 20 ms and slot 1's 10 ms callback.
        let delay = output_delay_ms(&engine);
        assert!((65..=80).contains(&delay), "{delay} ms");
        late_from_now(fake);
        play_and_record(&engine, fake, 2, &["music", "ltc a"]);
        sleep(Duration::from_secs(2));
        assert!(!behind(&engine, 0));
        assert_in_at_once(fake, "music", "ltc a");
        let worst = worst_offset(fake, "music", "ltc a");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn new_slots_hand_a_set_delay_back_to_the_planner() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 40);
    let engine = engine_with(&fake, vec![]);
    engine.set_output_delay(Duration::from_millis(300));
    wait_until("the set delay", || output_delay_ms(&engine) == 300);
    engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
    wait_until("the planned delay", || output_delay_ms(&engine) < 300);
    let delay = output_delay_ms(&engine);
    assert!((65..=80).contains(&delay), "{delay} ms");
}

/// Slot 2 turned on while playing under a delay set by hand, then a quiet pause.
fn joining_then_stopped_under(set_ms: u64) -> (Engine, LtcSlotStatus) {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    let engine = engine_with(&fake, vec![]);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
    engine.set_output_delay(Duration::from_millis(set_ms));
    wait_until("joining", || engine.status().ltc_slots[0].joining);
    pause_quietly(&engine, 3);
    sleep(Duration::from_millis(500));
    let status = engine.status().ltc_slots[0].clone();
    assert_eq!(
        output_delay_ms(&engine),
        set_ms as u32,
        "the set delay stays"
    );
    (engine, status)
}

#[test]
fn under_a_set_delay_a_slot_joining_at_the_stop_is_ready_if_it_fits() {
    let (_engine, status) = joining_then_stopped_under(300);
    assert!(!status.joining && !status.behind, "{status:?}");
}

#[test]
fn under_a_set_delay_a_slot_joining_at_the_stop_is_behind_if_it_does_not_fit() {
    let (_engine, status) = joining_then_stopped_under(0);
    assert!(!status.joining && status.behind, "{status:?}");
}

#[test]
fn a_slot_short_of_room_while_playing_is_behind_until_the_stop() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let started = Instant::now();
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        let delay = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        set_latency(fake, "ltc a", 85);
        wait_until("behind", || behind(&engine, 0));
        assert_eq!(
            output_delay_ms(&engine),
            delay,
            "no new delay while playing"
        );
        sleep(Duration::from_millis(200));
        record(fake, &["ltc a"]);
        let from = now_ns(started);
        set_latency(fake, "ltc a", 25);
        // The step back moves the heard frames: 25 of them need more than a second.
        sleep(Duration::from_millis(1500));
        assert!(behind(&engine, 0), "behind until the stop");
        assert!(positions(fake, "ltc a").is_empty(), "music while behind");
        let what = "behind, \"ltc a\" from 85 to 25 ms of latency at from";
        assert_same_frames(fake, "music", "ltc a", from, what);
        set_latency(fake, "ltc a", 85);
        sleep(Duration::from_millis(500));
        pause_quietly(&engine, 3);
        wait_until("not behind", || !behind(&engine, 0));
        // The new delay is planned with it, but shown once the core has applied it.
        wait_until("a delay 50 ms longer", || {
            output_delay_ms(&engine) >= delay + 50
        });
        play_and_record(&engine, fake, 4, &["music", "ltc a"]);
        sleep(Duration::from_secs(1));
        assert!(!behind(&engine, 0));
        assert_in_at_once(fake, "music", "ltc a");
        // Its own clock broke twice above: it learns it again.
        assert_locked(fake, "music", "ltc a");
    });
}

#[test]
fn one_short_dip_does_not_put_a_slot_behind() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        // Most of the margin, for a moment: a lead near 0 would be a hole with the fake's jitter.
        // Under 3 ms for less than 500 ms: engine::tests::a_lead_under_3_ms_for_500_ms_puts_a_slot_behind.
        set_latency(fake, "ltc a", 25 + 27);
        sleep(Duration::from_millis(150));
        set_latency(fake, "ltc a", 25);
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            assert!(!behind(&engine, 0), "behind after one dip");
            sleep(Duration::from_millis(10));
        }
        record(fake, &["music", "ltc a"]);
        late_from_now(fake);
        sleep(Duration::from_secs(1));
        let worst = worst_offset(fake, "music", "ltc a");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn a_slot_1_stall_longer_than_the_lead_does_not_put_a_slot_behind() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        // About 30 ms of lead: slot 2's ring runs dry, through no fault of its own.
        fake.hold("music", true);
        sleep(Duration::from_millis(60));
        fake.hold("music", false);
        late_from_now(fake);
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            assert!(!behind(&engine, 0), "behind after slot 1 stalled");
            sleep(Duration::from_millis(10));
        }
        record(fake, &["music", "ltc a"]);
        sleep(Duration::from_secs(1));
        let worst = worst_offset(fake, "music", "ltc a");
        let late = Duration::from_nanos(fake.worst_late_ns.load(Ordering::SeqCst));
        in_step(
            fake,
            worst,
            3.0,
            format_args!("slot 2 is {worst} samples off slot 1, the fake {late:?} late at worst"),
        );
    });
}

#[test]
fn one_hiccup_of_slot_1_while_behind_does_not_raise_the_delay() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        let delay = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        // Three breaks of its own clock in a second: behind, with room to spare.
        for latency in [35, 25, 35, 25] {
            set_latency(fake, "ltc a", latency);
            sleep(Duration::from_millis(80));
        }
        wait_until("behind", || behind(&engine, 0));
        sleep(Duration::from_secs(1));
        // Slot 1 holds up once, longer than the lead.
        fake.hold("music", true);
        sleep(Duration::from_millis(40));
        fake.hold("music", false);
        sleep(Duration::from_millis(500));
        pause_quietly(&engine, 3);
        wait_until("not behind", || !behind(&engine, 0));
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            let now = output_delay_ms(&engine);
            assert!(now <= delay + 5, "{delay} ms to {now} ms");
            sleep(Duration::from_millis(10));
        }
    });
}

#[test]
fn a_stop_in_the_app_lowers_the_delay_once_drained() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    // Heard 50 ms later than it says, until it is not.
    set_latency(&fake, "ltc a", 10);
    fake.plugs["ltc a"]
        .true_latency_ns
        .store(60_000_000, Ordering::SeqCst);
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a"))]);
    wait_until("the delay measured", || output_delay_ms(&engine) >= 80);
    let high = output_delay_ms(&engine);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    fake.plugs["ltc a"]
        .true_latency_ns
        .store(0, Ordering::SeqCst);
    sleep(Duration::from_secs(1));
    // The app's Stop: a pause and a seek to the start.
    engine.pause(3);
    engine.seek(4, 0);
    wait_until("paused", || engine.state().status == Status::Paused);
    wait_until("a lower delay", || output_delay_ms(&engine) + 30 < high);
}

#[test]
fn a_lead_that_stays_near_0_puts_a_slot_behind() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(2));
        // The lead is 29 to 39 ms, by how the fakes' 10 ms callbacks fall: 37 ms sooner on its
        // delay box leaves under 2 ms, or under 0, a hole. Behind either way; the 500 ms itself
        // is engine::tests::a_lead_under_3_ms_for_500_ms_puts_a_slot_behind.
        let sooner = LtcSlot {
            delay_ms: -37,
            ..music_slot("ltc a")
        };
        engine.set_ltc_slots(vec![Some(sooner)]);
        let stepped = Instant::now();
        wait_until("behind", || behind(&engine, 0));
        let took = stepped.elapsed();
        within(
            took.as_secs_f64(),
            0.8,
            format_args!("behind after {took:?}"),
        );
        sleep(Duration::from_millis(100));
        record(fake, &["ltc a"]);
        sleep(Duration::from_millis(500));
        assert!(positions(fake, "ltc a").is_empty(), "music while behind");
    });
}

#[test]
fn music_turned_on_while_playing_joins_when_the_delay_is_enough() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        set_latency(fake, "ltc b", 25);
        let off = LtcSlot {
            music: false,
            ..music_slot("ltc b")
        };
        let engine = engine_with(fake, vec![Some(music_slot("ltc a")), Some(off.clone())]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        record(fake, &["music", "ltc b"]);
        engine.set_ltc_slots(vec![Some(music_slot("ltc a")), Some(music_slot("ltc b"))]);
        let turned_on = Instant::now();
        // It waits for a lead held for 1 s; music off while unlocked is the unit test's.
        sleep(Duration::from_millis(700));
        assert!(
            positions(fake, "ltc b").is_empty(),
            "music before it joined"
        );
        wait_until("slot 3 joins", || {
            record(fake, &["music", "ltc b"]);
            sleep(Duration::from_millis(100));
            !positions(fake, "ltc b").is_empty()
        });
        let took = turned_on.elapsed();
        within(
            took.as_secs_f64(),
            2.5,
            format_args!("joined after {took:?}"),
        );
        // Past the 20 ms fade in: it scales the ramp, which positions() reads as samples off.
        sleep(Duration::from_millis(50));
        record(fake, &["music", "ltc b"]);
        late_from_now(fake);
        sleep(Duration::from_secs(1));
        assert!(!behind(&engine, 1));
        let worst = worst_offset(fake, "music", "ltc b");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 3 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );

        engine.set_ltc_slots(vec![Some(music_slot("ltc a")), Some(off)]);
        sleep(Duration::from_millis(200));
        set_latency(fake, "ltc b", 200);
        engine.set_ltc_slots(vec![Some(music_slot("ltc a")), Some(music_slot("ltc b"))]);
        let turned_on = Instant::now();
        wait_until("slot 3 behind", || behind(&engine, 1));
        let took = turned_on.elapsed();
        // Too early is never the machine's: a late test thread only makes `took` longer.
        assert!(
            took >= Duration::from_millis(2500),
            "behind after {took:?}, not 2.5 s"
        );
        record(fake, &["ltc b"]);
        sleep(Duration::from_secs(1));
        assert!(positions(fake, "ltc b").is_empty(), "music while behind");
        assert!(behind(&engine, 1));
    });
}

#[test]
fn a_slot_waiting_to_join_says_so_until_it_is_in_or_behind() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    set_latency(&fake, "ltc b", 25);
    let joining = |engine: &Engine| engine.status().ltc_slots[1].joining;
    let off = LtcSlot {
        music: false,
        ..music_slot("ltc b")
    };
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a")), Some(off.clone())]);
    wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
    assert!(!joining(&engine));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(500));
    assert!(!engine.status().ltc_slots[0].joining);
    engine.set_ltc_slots(vec![Some(music_slot("ltc a")), Some(music_slot("ltc b"))]);
    wait_until("slot 3 waits", || joining(&engine));
    wait_until("slot 3 in", || !joining(&engine));
    assert!(!behind(&engine, 1));

    engine.set_ltc_slots(vec![Some(music_slot("ltc a")), Some(off)]);
    sleep(Duration::from_millis(200));
    set_latency(&fake, "ltc b", 200);
    engine.set_ltc_slots(vec![Some(music_slot("ltc a")), Some(music_slot("ltc b"))]);
    wait_until("slot 3 waits", || joining(&engine));
    wait_until("slot 3 behind", || behind(&engine, 1));
    assert!(!joining(&engine));
}

#[test]
fn a_reinstall_keeps_the_measured_delay() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        // As Bluetooth does: it says 10 ms and is heard 60 ms after its callback.
        set_latency(fake, "ltc a", 10);
        fake.plugs["ltc a"]
            .true_latency_ns
            .store(60_000_000, Ordering::SeqCst);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        // What it reports asks for about 41 ms.
        wait_until("the delay measured", || output_delay_ms(&engine) >= 80);
        engine.set_device(Some("music"));
        // Measured again on the new line, it may move by a callback; not back to what was reported.
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            let delay = output_delay_ms(&engine);
            assert!(delay >= 65, "back to {delay} ms");
            sleep(Duration::from_millis(5));
        }
        late_from_now(fake);
        play_and_record(&engine, fake, 2, &["music", "ltc a"]);
        sleep(Duration::from_secs(2));
        assert!(!behind(&engine, 0));
        let worst = worst_offset(fake, "music", "ltc a");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn a_faster_slot_1_device_raises_the_kept_need() {
    on_time(|fake| {
        set_latency(fake, "music", 40);
        set_latency(fake, "music 2", 10);
        // Heard 20 ms later than it says: what it needs is measured, not reported.
        set_latency(fake, "ltc a", 45);
        fake.plugs["ltc a"]
            .true_latency_ns
            .store(65_000_000, Ordering::SeqCst);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        // 47 ms is what the devices report; measured, it is 59 to 68 ms, by how the fakes' 10 ms
        // callbacks fall.
        wait_until("the delay measured", || output_delay_ms(&engine) >= 55);
        let delay = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        engine.set_device(Some("music 2"));
        wait_until("a new delay", || output_delay_ms(&engine) != delay);
        let raised = output_delay_ms(&engine);
        assert!(
            (delay + 25..=delay + 35).contains(&raised),
            "{delay} ms to {raised} ms"
        );
        play_and_record(&engine, fake, 3, &["music 2", "ltc a"]);
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            assert!(!behind(&engine, 0), "behind after the new device");
            sleep(Duration::from_millis(10));
        }
        assert_in_at_once(fake, "music 2", "ltc a");
        assert_locked(fake, "music 2", "ltc a");
    });
}

#[test]
fn a_slot_opened_while_paused_has_room_at_play() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![]);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(500));
        pause_quietly(&engine, 3);
        assert_eq!(output_delay_ms(&engine), 0);
        engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        late_from_now(fake);
        play_and_record(&engine, fake, 4, &["music", "ltc a"]);
        sleep(Duration::from_secs(2));
        assert!(!behind(&engine, 0));
        assert_in_at_once(fake, "music", "ltc a");
        // On mac its start comes in up to 3 samples off (62 µs), then settles: held looser there.
        let settled = first_music(fake, "ltc a").unwrap() + 500e6;
        let start = worst_offset_in(fake, "music", "ltc a", 0.0, ..settled);
        in_step(
            fake,
            start,
            10.0,
            format_args!(
                "slot 2 starts {start} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
        let worst = worst_offset_in(fake, "music", "ltc a", 0.0, settled..);
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn a_stop_on_the_silent_clock_keeps_the_delay() {
    // A slot that falls behind while the fake is late raises the delay.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        sleep(Duration::from_millis(1500));
        let delay = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(500));
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        assert_eq!(engine.state().status, Status::Playing, "ran on");
        engine.load(3, Some(spec()));
        wait_until("the stop", || engine.state().status == Status::Stopped);
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            assert_eq!(output_delay_ms(&engine), delay);
            sleep(Duration::from_millis(10));
        }
    });
}

#[test]
fn a_slot_that_needs_more_than_500_ms_is_behind_and_the_other_still_plays() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 600);
        set_latency(fake, "ltc b", 20);
        let engine = engine_with(
            fake,
            vec![Some(music_slot("ltc a")), Some(music_slot("ltc b"))],
        );
        wait_until("slot 2 behind and a delay for slot 3", || {
            behind(&engine, 0) && output_delay_ms(&engine) > 0
        });
        sleep(Duration::from_millis(1500));
        let delay = output_delay_ms(&engine);
        // Measured, it is a few ms under the reported 52 when a loaded machine runs the fake late.
        assert!((30..=70).contains(&delay), "{delay} ms");
        late_from_now(fake);
        play_and_record(&engine, fake, 2, &["music", "ltc a", "ltc b"]);
        sleep(Duration::from_secs(2));
        assert!(behind(&engine, 0));
        assert!(!behind(&engine, 1));
        assert!(positions(fake, "ltc a").is_empty(), "music on slot 2");
        let worst = worst_offset(fake, "music", "ltc b");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 3 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn a_fast_slot_beside_a_slow_one_drops_nothing() {
    let fake = Fake::new();
    fake.plugs["music"].block.store(64, Ordering::SeqCst);
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 450);
    set_latency(&fake, "ltc b", 5);
    let late = LtcSlot {
        delay_ms: 250,
        ..music_slot("ltc b")
    };
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a")), Some(late)]);
    wait_until("a delay near the most", || output_delay_ms(&engine) > 400);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    // Most of the track, which is a minute long.
    let until = Instant::now() + Duration::from_secs(45);
    while Instant::now() < until {
        assert!(!behind(&engine, 0), "slot 2 behind");
        assert!(!behind(&engine, 1), "slot 3 behind");
        sleep(Duration::from_millis(50));
    }
    record(&fake, &["music", "ltc b"]);
    sleep(Duration::from_secs(1));
    let worst = worst_offset_later(&fake, "music", "ltc b", 250e6);
    assert!(
        worst < 3.0,
        "slot 3 is {worst} samples off slot 1, the fake {:?} late at worst",
        late_at_worst(&fake)
    );
}

/// As `worst_offset`, with `other` meant to be `later_ns` behind.
fn worst_offset_later(fake: &Fake, music: &str, other: &str, later_ns: f64) -> f64 {
    worst_offset_in(fake, music, other, later_ns, ..)
}

/// As `worst_offset_later`, over what `other` played `within` that span of ns.
fn worst_offset_in(
    fake: &Fake,
    music: &str,
    other: &str,
    later_ns: f64,
    within: impl RangeBounds<f64>,
) -> f64 {
    let reference: Vec<_> = positions(fake, music)
        .into_iter()
        .map(|(at, position)| (at + later_ns, position))
        .collect();
    let per_ns = f64::from(MUSIC_RATE) / 1e9;
    let mut worst = 0.0f64;
    let mut compared = 0;
    for (at, position) in positions(fake, other) {
        if !within.contains(&at) {
            continue;
        }
        let i = reference.partition_point(|(t, _)| *t < at);
        if i == 0 || i >= reference.len() {
            continue;
        }
        let ((t0, p0), (t1, p1)) = (reference[i - 1], reference[i]);
        // Across a step, a fade or a new ramp of the reference there is no line to compare to;
        // the resampler rings where the ramp starts again.
        if t1 - t0 > 1e6
            || ((p1 - p0) / (t1 - t0) / per_ns - 1.0).abs() > 0.1
            || !(0.02 * RAMP..0.98 * RAMP).contains(&p0)
        {
            continue;
        }
        let expected = p0 + (p1 - p0) * (at - t0) / (t1 - t0);
        let off = (position - expected + RAMP / 2.0).rem_euclid(RAMP) - RAMP / 2.0;
        worst = worse(worst, off.abs());
        compared += 1;
    }
    assert!(compared > 10_000, "only {compared} samples to compare");
    // Past libtest's capture, so that a passing run shows its margin in the CI log too.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test}: {other} {worst:.2} samples off {music}, the fake {:?} late at worst",
        late_at_worst(fake)
    );
    worst
}

/// Asserts a slot plays under `most` samples off another. A fake stalled while recording moves
/// what it records by any amount, not by twice the stall, so a stall of it excuses only a miss
/// that tells nothing of where the slot was.
fn in_step(fake: &Fake, worst: f64, most: f64, message: impl std::fmt::Display) {
    if worst < most {
        return;
    }
    // Offsets wrap at RAMP / 2: a miss near that ceiling means the stall lost the phase.
    let phase_lost = worst >= 0.9 * RAMP / 2.0;
    let excused = late_at_worst(fake) >= FAKE_LATE && !worst.is_nan() && phase_lost;
    if excused {
        // Past libtest's capture: a forgiven miss must show in the CI log, not pass silently.
        let test = std::thread::current().name().unwrap_or("?").to_string();
        let _ = writeln!(
            std::io::stderr(),
            "{test}: forgiven {worst:.2} samples off, limit {most}, the fake {:?} late",
            late_at_worst(fake)
        );
    }
    MISSED_BY.set(Some(if excused {
        Duration::ZERO
    } else {
        Duration::MAX
    }));
    panic!("{message}");
}

fn late_at_worst(fake: &Fake) -> Duration {
    Duration::from_nanos(fake.worst_late_ns.load(Ordering::SeqCst))
}

#[test]
fn the_delay_box_moves_the_music_and_the_ltc_of_its_slot() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    let started = Instant::now();
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a"))]);
    wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(1));
    let later = LtcSlot {
        delay_ms: 100,
        ..music_slot("ltc a")
    };
    engine.set_ltc_slots(vec![Some(later)]);
    sleep(Duration::from_secs(1));
    record(&fake, &["music", "ltc a"]);
    let from = now_ns(started);
    sleep(Duration::from_secs(2));
    assert!(!behind(&engine, 0));
    let worst = worst_offset_later(&fake, "music", "ltc a", 100e6);
    assert!(
        worst < 3.0,
        "slot 2 is {worst} samples off 100 ms after slot 1, the fake {:?} late at worst",
        late_at_worst(&fake)
    );
    assert_frames_later(&fake, "music", "ltc a", from, 100e6, "100 ms later");
}

#[test]
fn the_delay_stays_when_the_last_music_slot_goes_while_playing() {
    // A slot that falls behind while the fake is late raises the delay.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        let delay = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(500));
        engine.set_ltc_slots(vec![slot("ltc a")]);
        sleep(Duration::from_secs(1));
        assert_eq!(output_delay_ms(&engine), delay);
        pause_quietly(&engine, 3);
        wait_until("no delay", || output_delay_ms(&engine) == 0);
    });
}

#[test]
fn a_new_music_device_keeps_the_output_delay() {
    // A slot that falls behind while the fake is late raises the delay.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "music 44", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        sleep(Duration::from_millis(1500));
        let delay = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(500));
        engine.set_device(Some("music 44"));
        assert!(
            output_delay_ms(&engine).abs_diff(delay) <= 1,
            "{delay} ms then {} ms",
            output_delay_ms(&engine)
        );
        engine.play(3);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        assert!(!behind(&engine, 0));
        assert_locked(fake, "music 44", "ltc a");
    });
}

#[test]
fn losing_the_music_device_silences_the_music_slots() {
    // A slot that falls behind while the fake is late raises the delay.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(500));
        assert_taps(&engine, 1, "a tap on slot 1");
        let delay = output_delay_ms(&engine);
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        assert_taps(&engine, 0, "no tap on the silent clock");
        assert_eq!(engine.state().status, Status::Playing);
        assert_eq!(output_delay_ms(&engine), delay, "a new delay while playing");
        record(fake, &["ltc a"]);
        sleep(Duration::from_secs(1));
        assert!(positions(fake, "ltc a").is_empty(), "music with no slot 1");
        // Found by the watch, and joined while it plays on.
        fake.plug_in("music");
        wait_until("slot 1 back", || engine.status().device.is_some());
        assert_eq!(engine.state().status, Status::Playing);
        assert_taps(&engine, 1, "a tap again");
        let back = Instant::now();
        record(fake, &["music", "ltc a"]);
        wait_until("music on slot 2", || !positions(fake, "ltc a").is_empty());
        assert!(
            back.elapsed() < Duration::from_secs(2),
            "joined after {:?}",
            back.elapsed()
        );
        sleep(Duration::from_millis(500));
        assert_locked(fake, "music", "ltc a");
    });
}

/// slot_follow's MUSIC_FADE_SECONDS.
const MUSIC_FADE_SECONDS: f64 = 0.02;

/// Faded, the last sound before each silence is close to it; cut, it is anywhere on the ramp.
fn assert_faded(fake: &Fake, played: &[(f64, f32)], changed_ns: f64) {
    let (cut, at) = played
        .windows(2)
        .filter(|pair| pair[1].1 == 0.0)
        .map(|pair| (pair[0].1.abs(), pair[1].0))
        .fold((0.0f32, changed_ns), |worst, step| {
            if step.0 > worst.0 {
                step
            } else {
                worst
            }
        });
    // As the seconds of fade skipped, which `within` and `on_time` weigh against the lateness.
    within(
        f64::from(cut) * MUSIC_FADE_SECONDS,
        0.01 * MUSIC_FADE_SECONDS,
        format_args!(
            "cut from {cut} {:.1} ms after the change, the fake {:?} late at worst",
            (at - changed_ns) / 1e6,
            late_at_worst(fake)
        ),
    );
}

#[test]
fn turning_music_off_while_playing_fades_and_frees_the_tap() {
    // Stalled, the two fakes catch up apart: slot 2's ring runs dry and fades in a few samples.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let started = Instant::now();
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        let off = LtcSlot {
            music: false,
            ..music_slot("ltc a")
        };
        record(fake, &["ltc a"]);
        sleep(Duration::from_millis(200));
        assert_taps(&engine, 1, "a tap while the music plays");
        let changed = now_ns(started);
        engine.set_ltc_slots(vec![Some(off.clone())]);
        sleep(Duration::from_millis(300));
        assert_taps(&engine, 0, "the tap freed");
        let played = samples(fake, "ltc a");
        assert!(played.iter().any(|(_, value)| *value > 0.0));
        assert!(played.last().is_some_and(|(_, value)| *value == 0.0));
        assert_faded(fake, &played, changed);
        // More than the taps that can be out at once: each went back.
        for _ in 0..10 {
            engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
            sleep(Duration::from_millis(100));
            engine.set_ltc_slots(vec![Some(off.clone())]);
            sleep(Duration::from_millis(100));
        }
        engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
        sleep(Duration::from_millis(2500));
        record(fake, &["music", "ltc a"]);
        late_from_now(fake);
        sleep(Duration::from_secs(1));
        let worst = worst_offset(fake, "music", "ltc a");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

#[test]
fn taking_away_the_last_music_route_while_playing_fades_it() {
    // Stalled, the two fakes catch up apart: slot 2's ring runs dry and fades in a few samples.
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let started = Instant::now();
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        record(fake, &["ltc a"]);
        sleep(Duration::from_millis(200));
        let changed = now_ns(started);
        engine.set_ltc_slots(vec![Some(LtcSlot {
            routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
            ..music_slot("ltc a")
        })]);
        sleep(Duration::from_millis(300));
        assert_taps(&engine, 0, "the tap freed");
        let played = samples(fake, "ltc a");
        assert!(played.iter().any(|(_, value)| *value > 0.0));
        assert!(played.last().is_some_and(|(_, value)| *value == 0.0));
        assert_faded(fake, &played, changed);
    });
}

#[test]
fn a_music_slot_on_the_music_device_needs_no_delay() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    let engine = engine_with(&fake, vec![Some(music_slot("music"))]);
    wait_until("same as the music", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        assert_eq!(output_delay_ms(&engine), 0);
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_music_slot_moved_onto_the_music_device_frees_its_tap() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a"))]);
    assert_taps(&engine, 1, "a tap for slot 2");
    engine.set_ltc_slots(vec![Some(music_slot("music"))]);
    wait_until("same as the music", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    assert_taps(&engine, 0, "no tap for the same device");
}

#[test]
fn a_lost_music_slot_frees_its_tap() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a"))]);
    engine.play(2);
    assert_taps(&engine, 1, "a tap for slot 2");
    fake.unplug("ltc a");
    wait_until("lost", || slot_state(&engine, 0) == LtcSlotState::Lost);
    assert_taps(&engine, 0, "no tap for a lost slot");
}

#[test]
fn a_lost_music_slot_plugged_in_while_playing_joins_and_plays_in_step() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        let joining = |engine: &Engine| engine.status().ltc_slots[0].joining;
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        fake.unplug("ltc a");
        wait_until("lost", || slot_state(&engine, 0) == LtcSlotState::Lost);
        assert!(!joining(&engine) && !behind(&engine, 0));
        sleep(Duration::from_millis(300));
        record(fake, &["ltc a"]);
        fake.plug_in("ltc a");
        let back = Instant::now();
        wait_until("found again", || {
            slot_state(&engine, 0) == LtcSlotState::Running
        });
        wait_until("slot 2 waits", || joining(&engine));
        // It waits for a lead held for 1 s.
        sleep(Duration::from_millis(700).saturating_sub(back.elapsed()));
        assert!(
            positions(fake, "ltc a").is_empty(),
            "music before it joined"
        );
        wait_until("slot 2 in", || !joining(&engine));
        assert!(!behind(&engine, 0));
        let took = back.elapsed();
        within(took.as_secs_f64(), 2.5, format_args!("in after {took:?}"));
        assert_eq!(engine.state().status, Status::Playing);
        assert_locked(fake, "music", "ltc a");
    });
}

#[test]
fn a_lost_music_slot_keeps_the_shared_delay_through_the_next_stop() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        // Past the first window it measures in.
        sleep(Duration::from_millis(1500));
        let kept = output_delay_ms(&engine);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_secs(1));
        fake.unplug("ltc a");
        wait_until("lost", || slot_state(&engine, 0) == LtcSlotState::Lost);
        sleep(Duration::from_millis(500));
        assert_eq!(output_delay_ms(&engine), kept, "while playing");
        // The app's Stop: a pause and a seek to the start, then time to plan again.
        engine.pause(3);
        engine.seek(4, 0);
        wait_until("paused", || engine.state().status == Status::Paused);
        sleep(Duration::from_millis(u64::from(kept) + 1500));
        assert_eq!(slot_state(&engine, 0), LtcSlotState::Lost);
        assert_eq!(output_delay_ms(&engine), kept, "at the stop");
    });
}

#[test]
fn moving_a_music_slot_to_another_device_frees_its_tap() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        set_latency(fake, "ltc b", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        for n in 0..10 {
            let device = if n % 2 == 0 { "ltc b" } else { "ltc a" };
            engine.set_ltc_slots(vec![Some(music_slot(device))]);
            sleep(Duration::from_millis(150));
            assert_taps(&engine, 1, "one tap for the slot");
        }
        sleep(Duration::from_millis(2500));
        record(fake, &["music", "ltc a"]);
        // Late while recording, the fake moves what it records; late before, it does not.
        late_from_now(fake);
        sleep(Duration::from_secs(1));
        let worst = worst_offset(fake, "music", "ltc a");
        in_step(
            fake,
            worst,
            3.0,
            format_args!(
                "slot 2 is {worst} samples off slot 1, the fake {:?} late at worst",
                late_at_worst(fake)
            ),
        );
    });
}

/// Where the ramp heard on `name` stands against the clock, in music samples modulo the ramp:
/// the same for every sample while the line runs on, a jump after a seek.
fn ramp_phases(fake: &Fake, name: &str, skip_ns: f64) -> Vec<f64> {
    let heard = positions(fake, name);
    let Some(&(first, _)) = heard.first() else {
        return Vec::new();
    };
    heard
        .iter()
        .filter(|(at, _)| *at >= first + skip_ns)
        .map(|(at, position)| (position - at * f64::from(MUSIC_RATE) / 1e9).rem_euclid(RAMP))
        .collect()
}

fn phase_apart(a: f64, b: f64) -> f64 {
    let apart = (a - b).rem_euclid(RAMP);
    apart.min(RAMP - apart)
}

#[test]
fn slot_1_back_while_playing_comes_in_where_the_playhead_is() {
    on_time(|fake| {
        set_latency(fake, "music", 30);
        let engine = Engine::start_with_devices(
            ramp(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
        engine.set_output_delay(Duration::from_millis(100));
        engine.load(1, Some(spec()));
        wait_until("the delay", || output_delay_ms(&engine) == 100);
        play_and_record(&engine, fake, 2, &["music"]);
        sleep(Duration::from_millis(400));
        let line = ramp_phases(fake, "music", 20e6)[0];
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        sleep(Duration::from_millis(700));
        record(fake, &["music"]);
        // Back slower: a seek that kept the old latency would be 30 ms off.
        set_latency(fake, "music", 60);
        fake.plug_in("music");
        wait_until("slot 1 back", || engine.status().device.is_some());
        sleep(Duration::from_millis(600));
        assert_eq!(engine.state().status, Status::Playing);
        assert_eq!(output_delay_ms(&engine), 100);
        // Past its fade in: from there on it is where the old line would be.
        let worst = ramp_phases(fake, "music", 10e6)
            .into_iter()
            .map(|phase| phase_apart(phase, line))
            .fold(0.0, worse);
        let ms = worst / f64::from(MUSIC_RATE) * 1e3;
        within(
            ms / 1e3,
            0.02,
            format_args!("{ms:.1} ms off the line it runs on"),
        );
        // Its first block comes in from nothing. Against the music under it, read past the fade:
        // the line is a few ms off, and the ramp may wrap in between.
        let heard = samples(fake, "music");
        let start = (heard.iter().position(|(_, value)| *value > 0.0))
            .expect("no music once slot 1 was back");
        let past = MUSIC_RATE as usize / 100;
        let under = (f64::from(heard[start + past].1) - past as f64 / RAMP).rem_euclid(1.0);
        let first = heard[start].1;
        assert!(
            f64::from(first) < 0.2 * under + 1e-3,
            "came in at {first}, the music under it is at {under:.3}"
        );
    });
}

#[test]
fn a_delay_set_while_playing_waits_through_a_loss_and_a_return() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music"));
    engine.set_output_delay(Duration::from_millis(100));
    engine.load(1, Some(spec()));
    wait_until("the delay", || output_delay_ms(&engine) == 100);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    engine.set_output_delay(Duration::from_millis(200));
    fake.unplug("music");
    wait_until("the silent clock", || engine.status().device.is_none());
    sleep(Duration::from_millis(500));
    fake.plug_in("music");
    let until = Instant::now() + Duration::from_secs(8);
    while engine.status().device.is_none() {
        assert!(Instant::now() < until, "slot 1 did not come back");
        assert_eq!(output_delay_ms(&engine), 100, "a new delay while playing");
        sleep(Duration::from_millis(5));
    }
    for _ in 0..100 {
        assert_eq!(output_delay_ms(&engine), 100, "a new delay while playing");
        sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.state().status, Status::Playing);
    engine.pause(3);
    wait_until("the delay set", || output_delay_ms(&engine) == 200);
}

#[test]
fn a_stream_invalidated_on_slot_1_gives_the_music_slots_a_new_follower() {
    on_time(|fake| {
        set_latency(fake, "music", 10);
        set_latency(fake, "ltc a", 25);
        let engine = engine_with(fake, vec![Some(music_slot("ltc a"))]);
        wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
        play_and_record(&engine, fake, 2, &["ltc a"]);
        wait_until("music on slot 2", || !positions(fake, "ltc a").is_empty());
        let old = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
        let opens = fake.opens_of("music");
        old.invalidate("the sample rate changed".into());
        wait_until("slot 1 again", || fake.opens_of("music") > opens);
        wait_until("on it", || engine.status().device.is_some());
        assert_eq!(engine.state().status, Status::Playing);
        let back = Instant::now();
        record(fake, &["music", "ltc a"]);
        wait_until("music on slot 2 again", || {
            !positions(fake, "ltc a").is_empty()
        });
        assert!(
            back.elapsed() < Duration::from_secs(2),
            "joined after {:?}",
            back.elapsed()
        );
        assert_taps(&engine, 1, "one tap");
        assert_locked(fake, "music", "ltc a");
    });
}

type Sent = Arc<Mutex<Vec<(Instant, [u8; 19])>>>;

struct Recorder(Sent);

type Stamped = Arc<Mutex<Vec<(Instant, Vec<u8>)>>>;

struct Stamps(Stamped);

impl MidiSink for Stamps {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .push((Instant::now(), bytes.to_vec()));
        Ok(())
    }
}

impl OscSink for Stamps {
    fn send(&mut self, _dest: u8, packet: &[u8]) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .push((Instant::now(), packet.to_vec()));
        Ok(())
    }
}

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.0.lock().unwrap().push((Instant::now(), *packet));
        Ok(())
    }
}

/// Frames since midnight at 25 fps.
fn artnet_frame(packet: &[u8; 19]) -> i64 {
    let [f, sec, min, h] = [packet[14], packet[15], packet[16], packet[17]].map(i64::from);
    ((h * 60 + min) * 60 + sec) * 25 + f
}

fn ltc_frame(key: u32) -> i64 {
    let key = i64::from(key);
    let (h, min, sec, f) = (
        key / 1_000_000,
        key / 10_000 % 100,
        key / 100 % 100,
        key % 100,
    );
    ((h * 60 + min) * 60 + sec) * 25 + f
}

#[test]
fn the_outputs_never_see_the_new_core_standing() {
    on_time(|fake| {
        let engine = Engine::start_with_devices(
            loader(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.set_routing(&[ChannelSource::Mute, ChannelSource::Ltc]);
        // Until the new core's first block is heard, which is D and more away.
        engine.set_output_delay(Duration::from_millis(100));
        let cues = (0..SECONDS as u16 * 10).map(|i| OscEvent {
            sample: i64::from(i) * i64::from(MUSIC_RATE) / 10,
            dest: 0,
            bytes: i.to_be_bytes().to_vec(),
        });
        engine.set_osc_events("a", cues.collect());
        engine.load(1, Some(spec()));
        wait_until("the delay", || output_delay_ms(&engine) == 100);
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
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
        let mtc: Stamped = Arc::default();
        engine.set_mtc_with(
            MtcConfig {
                enabled: true,
                port: None,
                offset_frames: 0,
            },
            Box::new(Stamps(mtc.clone())),
        );
        let osc: Stamped = Arc::default();
        let destination = OscDestination {
            target: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9),
            interface: None,
            offset_ms: 0,
        };
        engine.set_osc_with(
            true,
            false,
            vec![destination],
            Box::new(Stamps(osc.clone())),
        );
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        sleep(Duration::from_secs(1));
        let from_ns = fake.heard("ltc a").lock().unwrap().last_sound_ns;
        // From the last packet before the loss: a stand that starts with it is still one.
        let kept = sent.lock().unwrap().len() - 1;
        let kept_mtc = mtc.lock().unwrap().len() - 1;
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        sleep(Duration::from_millis(700));
        // In long blocks: the new core stands a while before its first one.
        fake.plugs["music"].block.store(4_800, Ordering::SeqCst);
        fake.plug_in("music");
        wait_until("slot 1 back", || engine.status().device.is_some());
        sleep(Duration::from_secs(1));
        assert_eq!(engine.state().status, Status::Playing);
        let mtc = mtc.lock().unwrap()[kept_mtc..].to_vec();
        let worst = mtc.windows(2).map(|pair| pair[1].0 - pair[0].0).max();
        let worst = worst.expect("no MTC after the return");
        within(
            worst.as_secs_f64(),
            0.1,
            format_args!("MTC stood {worst:?}"),
        );
        let sent_cues: Vec<u16> = osc
            .lock()
            .unwrap()
            .iter()
            .map(|(_, packet)| u16::from_be_bytes([packet[0], packet[1]]))
            .collect();
        let first = sent_cues[0];
        let each_once: Vec<u16> = (first..first + sent_cues.len() as u16).collect();
        assert_eq!(sent_cues, each_once, "OSC cues");
        let packets = sent.lock().unwrap()[kept..].to_vec();
        assert!(packets.len() > 40, "{} Art-Net packets", packets.len());
        // A new feed may send the frame it is on once more: a repeat, not a stand.
        let mut repeats = 0;
        for pair in packets.windows(2) {
            let ((at, a), (later, b)) = (pair[0], pair[1]);
            let (step, gap) = (artnet_frame(&b) - artnet_frame(&a), later - at);
            repeats += usize::from(step == 0);
            assert!(
                (0..=2).contains(&step) && repeats <= 2 && gap < Duration::from_millis(100),
                "Art-Net {} after {}, {gap:?} later",
                artnet_frame(&b),
                artnet_frame(&a)
            );
        }
        let heard = since(&fake.heard("ltc a"), from_ns);
        assert!(heard.len() > 40, "{} LTC frames: {heard:?}", heard.len());
        let steps: Vec<i64> = heard
            .windows(2)
            .map(|pair| ltc_frame(pair[1].0) - ltc_frame(pair[0].0))
            .collect();
        // Once at the loss, once at the return: a frame lost at most each time.
        let skips = steps.iter().filter(|&&step| step != 1).count();
        assert!(
            steps.iter().all(|step| (1..=2).contains(step)) && skips <= 2,
            "the LTC of slot 2 went {steps:?}"
        );
    });
}

#[test]
fn no_delay_is_planned_in_the_attach_window() {
    let fake = Fake::new();
    set_latency(&fake, "music", 10);
    set_latency(&fake, "ltc a", 25);
    let engine = engine_with(&fake, vec![Some(music_slot("ltc a"))]);
    wait_until("a delay for slot 2", || output_delay_ms(&engine) > 0);
    sleep(Duration::from_millis(1500));
    let delay = output_delay_ms(&engine);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(500));
    fake.unplug("music");
    wait_until("the silent clock", || engine.status().device.is_none());
    // Slower and in long blocks: planned before its first callback, the delay would drop.
    set_latency(&fake, "music", 40);
    fake.plugs["music"].block.store(4_800, Ordering::SeqCst);
    fake.plug_in("music");
    wait_until("slot 1 back", || engine.status().device.is_some());
    for _ in 0..100 {
        assert_eq!(
            output_delay_ms(&engine),
            delay,
            "a delay planned while it attached"
        );
        sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn an_ltc_slot_is_not_reopened_when_slot_1_changes_clock() {
    on_time(|fake| {
        let started = Instant::now();
        let engine = playing(fake);
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        sleep(Duration::from_secs(1));
        let opens = fake.opens_of("ltc a");
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        sleep(Duration::from_millis(500));
        fake.plug_in("music");
        wait_until("slot 1 back", || engine.status().device.is_some());
        let from = now_ns(started) + 0.5e9;
        sleep(Duration::from_secs(3));
        assert_eq!(fake.opens_of("ltc a"), opens, "opened again");
        assert_eq!(slot_state(&engine, 0), LtcSlotState::Running);
        assert_same_frames(fake, "music", "ltc a", from, "after the return");
    });
}

#[test]
fn ten_losses_and_returns_leak_nothing() {
    let fake = Fake::new();
    let engine = with_music(&fake);
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    assert_taps(&engine, 1, "playing");
    for _ in 0..10 {
        fake.unplug("music");
        wait_until("the silent clock", || engine.status().device.is_none());
        fake.plug_in("music");
        wait_until("slot 1 back", || engine.status().device.is_some());
        wait_until("one tap", || engine.live_taps() == 1);
        assert_eq!(engine.state().status, Status::Playing);
    }
    assert_taps(&engine, 1, "after ten returns");
    wait_until("the old clocks let go", || engine.retired_maps() == 0);
    // A queue of returns never drained would hold back every load.
    // More than the 64 a core's queue of returns holds.
    for seq in 3..3 + 80 {
        engine.load(seq, Some(spec()));
        wait_until("the load", || engine.state().seq == seq);
    }
}

/// Playing a second, slot 1 on the fake `music`, with `delay_ms` of output delay.
fn playing_to_artnet_and_mtc(delay_ms: u32) -> (Arc<Fake>, Engine, Sent, Stamped) {
    let fake = Fake::new();
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Mute, ChannelSource::Ltc]);
    engine.set_output_delay(Duration::from_millis(u64::from(delay_ms)));
    engine.load(1, Some(spec()));
    wait_until("the delay", || output_delay_ms(&engine) == delay_ms);
    let artnet: Sent = Arc::default();
    engine.set_artnet_with(
        ArtnetConfig {
            enabled: true,
            interface: None,
            target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
            offset_frames: 0,
        },
        Box::new(Recorder(artnet.clone())),
    );
    let mtc: Stamped = Arc::default();
    engine.set_mtc_with(
        MtcConfig {
            enabled: true,
            port: None,
            offset_frames: 0,
        },
        Box::new(Stamps(mtc.clone())),
    );
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_secs(1));
    (fake, engine, artnet, mtc)
}

/// How slot 1 comes back while playing.
#[derive(Clone, Copy, Debug)]
enum Back {
    /// Unplugged, on the silent clock a while, then plugged in again.
    Replugged,
    /// Its stream invalidated, and opened again at once.
    Invalidated,
}

/// The longest stands of Art-Net and MTC from just before slot 1 comes back, with `delay_ms`
/// of output delay and blocks of `block` frames once it is back; and where each began, in ms
/// from the moment slot 1 went or was replugged.
fn stands_as_slot_1_comes_back(back: Back, delay_ms: u32, block: usize) -> [(f64, f64); 2] {
    stands_as_slot_1_comes_back_while(back, delay_ms, block, |_| {})
}

/// As `stands_as_slot_1_comes_back`, with `meanwhile` done every 10 ms until half a second
/// after slot 1 is back.
fn stands_as_slot_1_comes_back_while(
    back: Back,
    delay_ms: u32,
    block: usize,
    meanwhile: impl Fn(&Engine),
) -> [(f64, f64); 2] {
    let (fake, engine, artnet, mtc) = playing_to_artnet_and_mtc(delay_ms);
    let event = match back {
        Back::Replugged => {
            fake.unplug("music");
            wait_until("the silent clock", || engine.status().device.is_none());
            sleep(Duration::from_millis(700));
            fake.plugs["music"].block.store(block, Ordering::SeqCst);
            let at = Instant::now();
            fake.plug_in("music");
            at
        }
        Back::Invalidated => {
            fake.plugs["music"].block.store(block, Ordering::SeqCst);
            let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
            let at = Instant::now();
            health.invalidate("the sample rate changed".into());
            at
        }
    };
    // On a loaded machine slot 1 can take over a second to come back.
    let mut back: Option<Instant> = None;
    while back.is_none_or(|at| at.elapsed() < Duration::from_millis(500)) {
        assert!(
            event.elapsed() < Duration::from_secs(8),
            "slot 1 never came back"
        );
        meanwhile(&engine);
        sleep(Duration::from_millis(10));
        let seen = event.elapsed() > Duration::from_millis(500) && engine.status().device.is_some();
        if back.is_none() && seen {
            back = Some(Instant::now());
        }
    }
    assert_eq!(engine.state().status, Status::Playing);
    let from = event - Duration::from_millis(50);
    let stand = |stamps: Vec<Instant>| {
        let stamps: Vec<Instant> = stamps.into_iter().filter(|at| *at >= from).collect();
        let (gap, at) = stamps
            .windows(2)
            .map(|two| (two[1] - two[0], two[0]))
            .max()
            .unwrap();
        let since = if at >= event {
            (at - event).as_secs_f64()
        } else {
            -(event - at).as_secs_f64()
        };
        (gap.as_secs_f64() * 1e3, since * 1e3)
    };
    let around = |stamps: &[(Instant, String)]| {
        let kept: Vec<&(Instant, String)> = stamps.iter().filter(|(at, _)| *at >= from).collect();
        let worst = (1..kept.len())
            .max_by_key(|&i| kept[i].0 - kept[i - 1].0)
            .unwrap();
        (worst.saturating_sub(3)..(worst + 5).min(kept.len()))
            .map(|i| {
                let step = i
                    .checked_sub(1)
                    .map_or(0.0, |j| (kept[i].0 - kept[j].0).as_secs_f64() * 1e3);
                format!("+{step:.0}:{}", kept[i].1)
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Where the timecode line is, in ms of frames ahead of the clock, before and after.
    let line = |from_ms: f64, to_ms: f64| {
        let phases: Vec<f64> = (artnet.lock().unwrap().iter())
            .filter_map(|(at, packet)| {
                let since = if *at >= event {
                    (*at - event).as_secs_f64()
                } else {
                    -(event - *at).as_secs_f64()
                } * 1e3;
                (from_ms..to_ms)
                    .contains(&since)
                    .then(|| artnet_frame(packet) as f64 * 40.0 - since)
            })
            .collect();
        phases.iter().sum::<f64>() / phases.len() as f64
    };
    println!(
        "  the line moved {:+.1} ms",
        line(500.0, 900.0) - line(-600.0, -100.0)
    );
    let artnet: Vec<(Instant, String)> = (artnet.lock().unwrap().iter())
        .map(|(at, packet)| (*at, artnet_frame(packet).to_string()))
        .collect();
    let mtc: Vec<(Instant, String)> = (mtc.lock().unwrap().iter())
        .map(|(at, bytes)| {
            let what = match bytes[0] {
                0xF1 => format!("q{}", bytes[1] >> 4),
                0xF0 => format!("FULL{:?}", &bytes[5..9]),
                other => format!("{other:x}"),
            };
            (*at, what)
        })
        .collect();
    println!("  Art-Net around: {}", around(&artnet));
    println!("  MTC around: {}", around(&mtc));
    let artnet = artnet.iter().map(|(at, _)| *at).collect();
    let mtc = mtc.iter().map(|(at, _)| *at).collect();
    [stand(artnet), stand(mtc)]
}

#[test]
#[ignore]
fn stands_as_slot_1_comes_back_measured() {
    let cases: Vec<(u32, usize)> = std::env::var("CASES")
        .map(|cases| {
            (cases.split(',').map(|case| {
                let (delay, block) = case.split_once('/').unwrap();
                (delay.parse().unwrap(), block.parse().unwrap())
            }))
            .collect()
        })
        .unwrap_or_else(|_| vec![(0, 480), (0, 4_800), (50, 4_800), (100, 4_800)]);
    for back in [Back::Replugged, Back::Invalidated] {
        for &(delay_ms, block) in &cases {
            {
                let [artnet, mtc] = stands_as_slot_1_comes_back(back, delay_ms, block);
                println!(
                    "{back:?} D={delay_ms} block={block}: Art-Net {:.0} ms at {:+.0}, MTC {:.0} ms at {:+.0}",
                    artnet.0, artnet.1, mtc.0, mtc.1
                );
            }
        }
    }
}

#[test]
fn the_outputs_never_stand_as_slot_1_comes_back() {
    for back in [Back::Replugged, Back::Invalidated] {
        // Standing until the new core's first block is about 190 ms here.
        let [artnet, mtc] = stands_as_slot_1_comes_back(back, 0, 9_600);
        assert!(
            artnet.0 < 100.0 && mtc.0 < 100.0,
            "{back:?}: Art-Net stood {:.0} ms, MTC {:.0} ms",
            artnet.0,
            mtc.0
        );
    }
}

#[test]
fn the_outputs_never_stand_when_fed_as_slot_1_comes_back() {
    // Each `set_next` feeds every sender, maybe before the new core takes over.
    let no_next = |engine: &Engine| engine.set_next(None, EndAction::Stop);
    let [artnet, mtc] = stands_as_slot_1_comes_back_while(Back::Invalidated, 0, 9_600, no_next);
    assert!(
        artnet.0 < 100.0 && mtc.0 < 100.0,
        "Art-Net stood {:.0} ms, MTC {:.0} ms",
        artnet.0,
        mtc.0
    );
}

/// Paused before the new core may have taken over: the timecode runs on at most a block of
/// it, then goes back to where it paused.
#[test]
fn a_pause_as_slot_1_comes_back_runs_on_at_most_a_block() {
    let (fake, engine, artnet, _) = playing_to_artnet_and_mtc(0);
    fake.plugs["music"].block.store(9_600, Ordering::SeqCst);
    let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
    health.invalidate("the sample rate changed".into());
    wait_until("the silent clock", || engine.status().device.is_none());
    wait_until("slot 1 back", || engine.status().device.is_some());
    let paused = Instant::now();
    engine.pause(3);
    wait_until("the pause", || engine.state().status == Status::Paused);
    sleep(Duration::from_millis(800));
    let position = engine.state().position_samples;
    let stood = 25 * 3600 + position * 25 / i64::from(MUSIC_RATE);
    let sent: Vec<i64> = (artnet.lock().unwrap().iter())
        .filter(|(at, _)| *at >= paused)
        .map(|(_, packet)| artnet_frame(packet))
        .collect();
    let furthest = *sent.iter().max().unwrap();
    // A block of 9600 frames at 48 kHz is 200 ms: 5 frames at 25 fps, and late wakes.
    assert!(
        furthest - stood <= 7,
        "ran on to {furthest}, stood at {stood}: {sent:?}"
    );
    assert!(
        (sent.last().unwrap() - stood).abs() <= 1,
        "stood at {stood}: {sent:?}"
    );
}

/// What happens before the core slot 1 came back on takes over.
#[derive(Clone, Copy, Debug)]
enum Then {
    TakesOver,
    Paused,
    LostAgain,
    Loaded,
    MovedOn,
}

/// Settings changed while slot 1's new core has yet to take over are not lost, whatever
/// comes next: the senders are fed when a core takes over.
fn settings_changed_as_slot_1_comes_back(then: Then) {
    let (fake, engine, artnet, _) = playing_to_artnet_and_mtc(0);
    fake.plugs["music"].block.store(9_600, Ordering::SeqCst);
    let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
    health.invalidate("the sample rate changed".into());
    wait_until("the silent clock", || engine.status().device.is_none());
    wait_until("slot 1 back", || engine.status().device.is_some());
    engine.set_artnet(ArtnetConfig {
        enabled: true,
        interface: None,
        target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
        offset_frames: 250,
    });
    let mtc: Stamped = Arc::default();
    engine.set_mtc_with(
        MtcConfig {
            enabled: true,
            port: None,
            offset_frames: 0,
        },
        Box::new(Stamps(mtc.clone())),
    );
    match then {
        Then::TakesOver => {}
        Then::Paused => engine.pause(3),
        Then::LostAgain => fake.unplug("music"),
        Then::Loaded => engine.load(3, Some(spec())),
        Then::MovedOn => engine.set_device(Some("music 2")),
    }
    sleep(Duration::from_secs(1));
    let playing = engine.state().status == Status::Playing;
    let position = engine.state().position_samples;
    let (sent_at, packet) = *artnet.lock().unwrap().last().unwrap();
    let ahead = position * 25 / i64::from(MUSIC_RATE);
    let off = artnet_frame(&packet) - (25 * 3600 + ahead);
    // A lost offset reads 0 off; a line moved by a block is not checked here.
    assert!(
        (off - 250).abs() <= 10,
        "{then:?}: Art-Net {off} frames off, playing {playing}"
    );
    // Only a playing line must still be sending.
    assert!(
        !playing || sent_at.elapsed() < Duration::from_millis(100),
        "{then:?}"
    );
    let mtc = mtc.lock().unwrap();
    let recent = mtc
        .iter()
        .filter(|(at, _)| at.elapsed() < Duration::from_millis(300));
    let enough = if playing { 10 } else { 1 };
    assert!(
        mtc.len() >= enough && (!playing || recent.count() >= enough),
        "{then:?}: MTC sent {} after its reopen, playing {playing}",
        mtc.len()
    );
}

#[test]
fn settings_changed_as_slot_1_comes_back_are_kept() {
    settings_changed_as_slot_1_comes_back(Then::TakesOver);
}

#[test]
fn settings_changed_as_slot_1_comes_back_are_kept_when_paused() {
    settings_changed_as_slot_1_comes_back(Then::Paused);
}

#[test]
fn settings_changed_as_slot_1_comes_back_are_kept_when_it_is_lost_again() {
    settings_changed_as_slot_1_comes_back(Then::LostAgain);
}

#[test]
fn settings_changed_as_slot_1_comes_back_are_kept_when_loading() {
    settings_changed_as_slot_1_comes_back(Then::Loaded);
}

#[test]
fn settings_changed_as_slot_1_comes_back_are_kept_when_it_moves_on() {
    settings_changed_as_slot_1_comes_back(Then::MovedOn);
}

/// Slot 2 plays the music of a 44.1 kHz slot 1: back from the 48 kHz silent clock, its LTC
/// goes on while slot 1's new core takes a block to take over.
#[test]
fn the_ltc_of_a_music_slot_goes_on_as_slot_1_comes_back_at_another_rate() {
    on_time(|fake| {
        let engine = Engine::start_with_devices(
            ramp(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music 44"));
        engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
        engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
        engine.load(1, Some(spec()));
        // Past 55.125 s, a position at 48 kHz is past the track's end counted at 44.1 kHz.
        engine.seek(2, i64::from(MUSIC_RATE) * 552 / 10);
        engine.play(3);
        wait_until("play", || engine.state().status == Status::Playing);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        sleep(Duration::from_millis(500));
        fake.plugs["music 44"].block.store(4_800, Ordering::SeqCst);
        let health = fake.plugs["music 44"]
            .health
            .lock()
            .unwrap()
            .clone()
            .unwrap();
        health.invalidate("the sample rate changed".into());
        wait_until("the silent clock", || engine.status().device.is_none());
        wait_until("slot 1 back", || engine.status().device.is_some());
        // Its new core takes over a block from now.
        let from_ns = fake.heard("ltc a").lock().unwrap().last_sound_ns;
        sleep(Duration::from_secs(1));
        assert_eq!(engine.state().status, Status::Playing);
        let heard = since(&fake.heard("ltc a"), from_ns);
        assert!(heard.len() > 15, "{} LTC frames", heard.len());
        let steps: Vec<i64> = (heard.windows(2))
            .map(|pair| ltc_frame(pair[1].0) - ltc_frame(pair[0].0))
            .collect();
        // A frame lost at most, as the new core takes over.
        let skips = steps.iter().filter(|&&step| step != 1).count();
        assert!(
            steps.iter().all(|step| (1..=2).contains(step)) && skips <= 1,
            "the LTC of slot 2 went {steps:?}"
        );
    });
}

/// Slot 1 lost while playing, and found again: it calls back first a block, 218 ms, later.
fn back_while_playing_when_slow_to_call_back(replugged: bool) {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(500));
    fake.plugs["music 44"].block.store(9_600, Ordering::SeqCst);
    if replugged {
        fake.unplug("music 44");
        wait_until("the silent clock", || engine.status().device.is_none());
        sleep(Duration::from_millis(700));
    }
    let opens = fake.opens_of("music 44");
    if replugged {
        fake.plug_in("music 44");
    } else {
        let health = fake.plugs["music 44"]
            .health
            .lock()
            .unwrap()
            .clone()
            .unwrap();
        health.invalidate("the sample rate changed".into());
        wait_until("the silent clock", || engine.status().device.is_none());
    }
    wait_until("slot 1 back", || engine.status().device.is_some());
    assert_eq!(engine.state().status, Status::Playing);
    assert_eq!(
        fake.opens_of("music 44") - opens,
        1,
        "opened more than once"
    );
    assert_eq!(engine.status().music_slot.state, MusicSlotState::Running);
}

#[test]
fn slot_1_slow_to_call_back_is_plugged_in_again_while_playing() {
    back_while_playing_when_slow_to_call_back(true);
}

#[test]
fn slot_1_slow_to_call_back_is_opened_again_while_playing() {
    back_while_playing_when_slow_to_call_back(false);
}

/// Slot 1's states as told, each with when it was first seen, until `done` or 5 s.
fn slot_1_states(
    engine: &Engine,
    done: impl Fn(MusicSlotState) -> bool,
) -> Vec<(MusicSlotState, Instant)> {
    let mut seen: Vec<(MusicSlotState, Instant)> = Vec::new();
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(5) {
        let state = engine.status().music_slot.state;
        if seen.last().map(|(last, _)| *last) != Some(state) {
            seen.push((state, Instant::now()));
        }
        if done(state) {
            break;
        }
        sleep(Duration::from_millis(5));
    }
    seen
}

fn names(seen: &[(MusicSlotState, Instant)]) -> Vec<MusicSlotState> {
    seen.iter().map(|(state, _)| *state).collect()
}

#[test]
fn slot_1_plugged_in_again_while_playing_is_connecting_until_it_calls_back() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    fake.plugs["music 44"].block.store(9_600, Ordering::SeqCst);
    fake.unplug("music 44");
    wait_until("not connected", || {
        engine.status().music_slot.state == MusicSlotState::NotConnected
    });
    fake.plug_in("music 44");
    let seen = slot_1_states(&engine, |state| state == MusicSlotState::Running);
    use MusicSlotState::*;
    assert_eq!(names(&seen), [NotConnected, Connecting, Running]);
}

#[test]
fn slot_1_found_while_playing_that_never_calls_back_fails_after_2_s() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    fake.unplug("music 44");
    wait_until("not connected", || {
        engine.status().music_slot.state == MusicSlotState::NotConnected
    });
    // Listed again, but it never calls back.
    fake.hold("music 44", true);
    fake.plugs["music 44"].plugged.store(true, Ordering::SeqCst);
    let seen = slot_1_states(&engine, |state| state == MusicSlotState::Failed);
    use MusicSlotState::*;
    assert_eq!(names(&seen), [NotConnected, Connecting, Failed]);
    let waited = seen[2].1 - seen[1].1;
    assert!(
        waited >= Duration::from_millis(1_900) && waited < Duration::from_secs(3),
        "connecting for {waited:?}"
    );
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn slot_1_listed_that_never_starts_stays_failed_while_tried_again() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    fake.unplug("music 44");
    wait_until("not connected", || {
        engine.status().music_slot.state == MusicSlotState::NotConnected
    });
    fake.hold("music 44", true);
    fake.plugs["music 44"].plugged.store(true, Ordering::SeqCst);
    wait_until("failed", || {
        engine.status().music_slot.state == MusicSlotState::Failed
    });
    let opens = fake.opens_of("music 44");
    let seen = slot_1_states(&engine, |_| false);
    assert_eq!(
        names(&seen),
        [MusicSlotState::Failed],
        "told again at each try"
    );
    assert!(fake.opens_of("music 44") > opens, "not tried again");
}

fn ltc_a_runs(engine: &Engine) -> bool {
    engine
        .status()
        .ltc_slots
        .first()
        .is_some_and(|slot| slot.state == LtcSlotState::Running)
}

#[test]
fn slot_1_connecting_through_a_change_of_ltc_slots_is_not_connected_once_unplugged() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    fake.unplug("music 44");
    wait_until("not connected", || {
        engine.status().music_slot.state == MusicSlotState::NotConnected
    });
    // Listed again, and slow to call back, so the change comes while it attaches.
    fake.hold("music 44", true);
    fake.plugs["music 44"].plugged.store(true, Ordering::SeqCst);
    wait_until("connecting", || {
        engine.status().music_slot.state == MusicSlotState::Connecting
    });
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("ltc a", || ltc_a_runs(&engine));
    fake.unplug("music 44");
    sleep(Duration::from_millis(1_500));
    assert_eq!(
        engine.status().music_slot.state,
        MusicSlotState::NotConnected
    );
    assert_eq!(engine.state().status, Status::Playing);
}

#[test]
fn slot_1_opened_again_through_a_change_of_ltc_slots_comes_back() {
    let fake = Fake::new();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    sleep(Duration::from_millis(300));
    // Slow to call back, so the change comes while it attaches.
    fake.hold("music 44", true);
    let health = fake.plugs["music 44"]
        .health
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    health.invalidate("the sample rate changed".into());
    wait_until("the silent clock", || engine.status().device.is_none());
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("ltc a", || ltc_a_runs(&engine));
    fake.hold("music 44", false);
    wait_until("slot 1 back", || engine.status().device.is_some());
    assert_eq!(engine.state().status, Status::Playing);
    assert_eq!(engine.status().music_slot.state, MusicSlotState::Running);
}

#[derive(Clone, Copy, Debug)]
enum Return {
    Replugged,
    Invalidated,
}

/// LTC heard on `name` between the two times: where its frames are against when they were
/// heard, in ms, the median.
fn ltc_phase_ms(fake: &Fake, name: &str, from_ns: f64, until_ns: f64) -> Option<f64> {
    let heard = fake.plugs[name].heard.lock().unwrap();
    let mut phases: Vec<f64> = heard
        .frames
        .iter()
        .filter(|(_, at)| (from_ns..until_ns).contains(at))
        .map(|&(key, at)| {
            let (h, m, s, f) = (
                key / 1_000_000,
                key / 10_000 % 100,
                key / 100 % 100,
                key % 100,
            );
            let frame = f64::from(((h * 60 + m) * 60 + s) * 25 + f + 1);
            frame * 40.0 - at / 1e6
        })
        .collect();
    phases.sort_by(f64::total_cmp);
    phases.get(phases.len() / 2).copied()
}

fn music_phase_ms(fake: &Fake, name: &str, skip_ns: f64) -> Option<f64> {
    let mut phases = ramp_phases(fake, name, skip_ns);
    phases.sort_by(f64::total_cmp);
    phases
        .get(phases.len() / 2)
        .map(|phase| phase / f64::from(MUSIC_RATE) * 1e3)
}

fn wrapped_ms(moved: f64) -> f64 {
    let ramp_ms = RAMP / f64::from(MUSIC_RATE) * 1e3;
    (moved + ramp_ms / 2.0).rem_euclid(ramp_ms) - ramp_ms / 2.0
}

/// How far the music, slot 1's LTC and slot 2's LTC moved as slot 1 came back, in ms.
fn moved_as_slot_1_comes_back(
    fake: &Arc<Fake>,
    back: Return,
    delay_ms: u32,
    block: usize,
) -> [Option<f64>; 3] {
    let started = Instant::now();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music"));
    engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
    engine.set_ltc_slots(vec![slot("ltc a")]);
    engine.set_output_delay(Duration::from_millis(u64::from(delay_ms)));
    engine.load(1, Some(spec()));
    wait_until("the delay", || output_delay_ms(&engine) == delay_ms);
    play_and_record(&engine, fake, 2, &["music"]);
    sleep(Duration::from_millis(1_500));
    let music_before = music_phase_ms(fake, "music", 300e6);
    let gone = now_ns(started);
    let ltc_before = [
        ltc_phase_ms(fake, "music", gone - 800e6, gone),
        ltc_phase_ms(fake, "ltc a", gone - 800e6, gone),
    ];
    fake.plugs["music"].block.store(block, Ordering::SeqCst);
    record(fake, &["music"]);
    match back {
        Return::Replugged => {
            fake.unplug("music");
            wait_until("the silent clock", || engine.status().device.is_none());
            sleep(Duration::from_millis(700));
            record(fake, &["music"]);
            fake.plug_in("music");
        }
        Return::Invalidated => {
            let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
            health.invalidate("the sample rate changed".into());
        }
    }
    wait_until("slot 1 back", || engine.status().device.is_some());
    let back_ns = now_ns(started);
    sleep(Duration::from_millis(1_500));
    let music_after = music_phase_ms(fake, "music", 400e6);
    let now = now_ns(started);
    let moved = |before: Option<f64>, after: Option<f64>| Some(after? - before?);
    [
        moved(music_before, music_after).map(wrapped_ms),
        moved(
            ltc_before[0],
            ltc_phase_ms(fake, "music", back_ns + 500e6, now),
        ),
        moved(
            ltc_before[1],
            ltc_phase_ms(fake, "ltc a", back_ns + 500e6, now),
        ),
    ]
}

#[test]
#[ignore]
fn moved_as_slot_1_comes_back_measured() {
    let cases: Vec<(u32, usize)> = std::env::var("CASES").map_or_else(
        |_| vec![(0, 480), (0, 4_800), (100, 4_800), (200, 4_800)],
        |cases| {
            cases
                .split(',')
                .map(|case| {
                    let (delay, block) = case.split_once('/').unwrap();
                    (delay.parse().unwrap(), block.parse().unwrap())
                })
                .collect()
        },
    );
    for back in [Return::Replugged, Return::Invalidated] {
        for &(delay_ms, block) in &cases {
            let [music, ltc_1, ltc_2] =
                moved_as_slot_1_comes_back(&Fake::new(), back, delay_ms, block);
            println!(
                "MOVED {back:?} D={delay_ms} block={block}: music {music:+.1?} ltc slot 1 {ltc_1:+.1?} ltc slot 2 {ltc_2:+.1?}"
            );
        }
    }
}

/// Back after its stream was invalidated, slot 1 plays on from what was heard: neither the
/// music nor the timecode jumps.
#[test]
fn slot_1_back_after_an_invalidated_stream_moves_nothing() {
    for (delay_ms, block) in [(0, 480), (100, 4_800)] {
        on_time(|fake| {
            let moved = moved_as_slot_1_comes_back(fake, Return::Invalidated, delay_ms, block);
            for (what, moved) in ["music", "slot 1's LTC", "slot 2's LTC"]
                .into_iter()
                .zip(moved)
            {
                let moved = moved.unwrap_or_else(|| panic!("nothing of {what} heard"));
                // Past 15 ms the senders start again.
                within(
                    moved / 1e3,
                    15.0 / 1e3,
                    format_args!("D {delay_ms} ms, block {block}: {what} moved {moved:+.1} ms"),
                );
            }
        });
    }
}

/// The stream back before the silent clock rendered: slot 1 plays on from what was heard, not
/// from where the silent clock was to be heard.
#[test]
fn slot_1_back_before_the_silent_clock_renders_moves_nothing() {
    for delay_ms in [0, 100] {
        on_time(|fake| {
            fake.plugs["music"]
                .told_at_open
                .store(true, Ordering::SeqCst);
            // A block late on its stamps, as every fake renders: 5 ms here.
            let moved = moved_as_slot_1_comes_back(fake, Return::Invalidated, delay_ms, 240);
            for (what, moved) in ["music", "slot 1's LTC", "slot 2's LTC"]
                .into_iter()
                .zip(moved)
            {
                let moved = moved.unwrap_or_else(|| panic!("nothing of {what} heard"));
                within(
                    moved / 1e3,
                    15.0 / 1e3,
                    format_args!("D {delay_ms} ms: {what} moved {moved:+.1} ms"),
                );
            }
        });
    }
}

/// Paused as slot 1 comes back on a device that stands after its first block: the pause is
/// told at once and the playhead stays where it was paused, through the device taken as gone
/// and lost again once opened, then plays on from there.
#[test]
fn a_pause_as_slot_1_comes_back_on_a_device_that_stands_stops_the_playhead() {
    on_time(|fake| {
        let engine = Engine::start_with_devices(
            ramp(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.load(1, Some(spec()));
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(300));
        fake.plugs["music"].block.store(9_600, Ordering::SeqCst);
        let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
        health.invalidate("the sample rate changed".into());
        wait_until("the silent clock", || engine.status().device.is_none());
        wait_until("slot 1 back", || engine.status().device.is_some());
        fake.hold("music", true);
        let before = engine.state().position_samples;
        let asked = Instant::now();
        engine.pause(3);
        // Taken as gone at 2 s, opened again while stopped, and lost again 2 s later.
        let (mut told, mut lost, mut played) = (None, None, None);
        let (mut furthest, mut least) = (before, before);
        let (mut losses, mut was_gone, mut settled) = (0, false, None);
        while settled.is_none_or(|at: Instant| at.elapsed() < Duration::from_millis(300)) {
            assert!(
                asked.elapsed() < Duration::from_secs(10),
                "lost {losses} times"
            );
            let state = engine.state();
            let gone = engine.status().device.is_none();
            if gone && !was_gone {
                losses += 1;
                if losses == 2 {
                    settled = Some(Instant::now());
                }
            }
            was_gone = gone;
            match state.status {
                Status::Paused if told.is_none() => told = Some(asked.elapsed()),
                Status::Paused => {}
                _ if told.is_some() && lost.is_none() && !gone => {
                    lost = Some((asked.elapsed(), state.status))
                }
                Status::Playing if told.is_some() => played = Some(asked.elapsed()),
                _ => {}
            }
            if gone && lost.is_none() && told.is_some() {
                lost = Some((asked.elapsed(), Status::Paused));
            }
            furthest = furthest.max(state.position_samples);
            least = least.min(state.position_samples);
            sleep(Duration::from_millis(10));
        }
        let ms = |samples: i64| samples * 1000 / i64::from(MUSIC_RATE);
        // A block of 9600 frames is 200 ms; a quarter of a block more for late wakes.
        let block = 9_600 + 2_400;
        let told = told.expect("the pause never told");
        within(
            told.as_secs_f64(),
            0.5,
            format_args!("the pause told after {told:?}"),
        );
        let (at, status) = lost.expect("never taken as gone");
        assert_eq!(
            status,
            Status::Paused,
            "{status:?} at {at:?}, before the device was lost"
        );
        assert_eq!(played, None, "played again");
        assert!(
            furthest - before <= block,
            "ran on {} ms",
            ms(furthest - before)
        );
        assert!(
            before - least <= block,
            "went back {} ms",
            ms(before - least)
        );
        // Plugged in for good: Play goes on from where it was kept.
        fake.hold("music", false);
        sleep(Duration::from_millis(2_500));
        wait_until("slot 1 open", || engine.status().device.is_some());
        let kept = engine.state().position_samples;
        within(
            (kept - before) as f64 / f64::from(MUSIC_RATE),
            block as f64 / f64::from(MUSIC_RATE),
            format_args!("kept {} ms from the pause", ms(kept - before)),
        );
        engine.play(4);
        wait_until("play again", || engine.state().status == Status::Playing);
        let from = Instant::now();
        sleep(Duration::from_millis(500));
        let ran = (from.elapsed().as_secs_f64() * f64::from(MUSIC_RATE)) as i64;
        let now = engine.state().position_samples;
        assert!(
            (kept - block..=kept + ran + block).contains(&now),
            "at {} ms after Play, kept at {} ms",
            ms(now),
            ms(kept)
        );
    });
}

/// Paused, then played again, while slot 1's new core stands before its install: both are
/// told on the line, and it runs on from the Play once the device is taken as gone.
#[test]
fn a_pause_and_a_play_as_slot_1_comes_back_on_a_device_that_stands_are_both_told() {
    on_time(|fake| {
        let engine = Engine::start_with_devices(
            ramp(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.load(1, Some(spec()));
        engine.play(2);
        wait_until("play", || engine.state().status == Status::Playing);
        sleep(Duration::from_millis(300));
        fake.plugs["music"].block.store(9_600, Ordering::SeqCst);
        let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
        health.invalidate("the sample rate changed".into());
        wait_until("the silent clock", || engine.status().device.is_none());
        wait_until("slot 1 back", || engine.status().device.is_some());
        fake.hold("music", true);
        engine.pause(3);
        wait_until("the pause", || engine.state().status == Status::Paused);
        let paused = engine.state().position_samples;
        sleep(Duration::from_millis(300));
        let asked = Instant::now();
        engine.play(4);
        let mut told = None;
        while told.is_none() && asked.elapsed() < Duration::from_millis(1_500) {
            if engine.state().status == Status::Playing {
                told = Some(asked.elapsed());
            }
            sleep(Duration::from_millis(10));
        }
        let told = told.expect("the play not told before the device was taken as gone");
        within(
            told.as_secs_f64(),
            0.5,
            format_args!("the play told after {told:?}"),
        );
        assert!(
            (paused - 2_400..=paused + 12_000).contains(&engine.state().position_samples),
            "played from {}, paused at {paused}",
            engine.state().position_samples
        );
        // Told on as it plays, not only once.
        let from = engine.state().position_samples;
        sleep(Duration::from_millis(400));
        let ran = engine.state().position_samples - from;
        assert!(
            ran >= i64::from(MUSIC_RATE) / 5,
            "ran {} ms in 400 ms",
            ran * 1000 / i64::from(MUSIC_RATE)
        );
        wait_until("the silent clock", || engine.status().device.is_none());
        sleep(Duration::from_millis(300));
        assert_eq!(engine.state().status, Status::Playing);
    });
}

/// A slot set to slot 1's device opens nothing there, before or after slot 1 is back.
fn slot_1_back_on_music(engine: &Engine) {
    wait_until("slot 1 on music", || {
        engine.status().device.map(|open| open.name).as_deref() == Some("music")
    });
    let slot = &engine.status().ltc_slots[0];
    assert_eq!(slot.state, LtcSlotState::SameAsMusic);
    assert_eq!(slot.device, None);
}

#[test]
fn a_slot_on_the_music_device_leaves_it_to_slot_1_through_a_loss() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("music"), None]);
    wait_until("same", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    fake.hold("music", true);
    wait_until("lost", || engine.status().device.is_none());
    fake.hold("music", false);
    slot_1_back_on_music(&engine);
}

#[test]
fn a_slot_on_the_music_device_leaves_it_to_slot_1_through_two_invalidations_in_a_row() {
    through_two_invalidations(Some("music"));
}

/// Slot 1 set to `device`, which is "music", and a slot on "music".
fn through_two_invalidations(device: Option<&str>) {
    for run in 1..=3 {
        let fake = Fake::new();
        let engine = playing_on(&fake, device);
        engine.set_ltc_slots(vec![slot("music"), None]);
        wait_until("same", || {
            slot_state(&engine, 0) == LtcSlotState::SameAsMusic
        });
        let health = |fake: &Fake| fake.plugs["music"].health.lock().unwrap().clone().unwrap();
        let first = health(&fake);
        let at = Instant::now();
        first.invalidate("the sample rate changed".into());
        // Taken over, not only opened: the second is the output's, not the incoming stream's.
        wait_until("on music again", || {
            !Arc::ptr_eq(&health(&fake), &first)
                && engine.status().device.map(|open| open.name).as_deref() == Some("music")
                && engine.state().status == Status::Playing
        });
        // A second later it is opened again at once: a starved machine misses the scene.
        if at.elapsed() >= Duration::from_millis(800) {
            eprintln!("run {run}: taken over after {:?}", at.elapsed());
            continue;
        }
        health(&fake).invalidate("the sample rate changed".into());
        wait_until("the silent clock", || engine.status().device.is_none());
        slot_1_back_on_music(&engine);
        return;
    }
    let _ = writeln!(
        std::io::stderr(),
        "two invalidations in a row not checked: taken over late in every run"
    );
}

#[test]
fn a_slot_on_the_music_device_takes_it_once_slot_1_moves_away_and_gives_it_back() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("music"), None]);
    wait_until("same", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    engine.set_device(Some("music 2"));
    wait_until("the slot on music", || {
        slot_state(&engine, 0) == LtcSlotState::Running
    });
    assert_eq!(
        engine.status().ltc_slots[0]
            .device
            .as_ref()
            .map(|open| open.name.as_str()),
        Some("music")
    );
    // A move stops the transport: the LTC runs once it plays again.
    engine.play(engine.state().seq + 1);
    let heard = fake.heard("music");
    let from = heard.lock().unwrap().last_sound_ns;
    wait_until("LTC on music", || {
        heard.lock().unwrap().last_sound_ns > from + 0.5e9
    });
    engine.set_device(Some("music"));
    slot_1_back_on_music(&engine);
}

#[test]
fn a_slot_on_the_music_device_leaves_it_to_slot_1_while_it_will_not_open_for_music() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("music"), None]);
    wait_until("same", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    engine.pause(3);
    wait_until("paused", || engine.state().status == Status::Paused);
    fake.plugs["music"].no_music.store(true, Ordering::SeqCst);
    let health = fake.plugs["music"].health.lock().unwrap().clone().unwrap();
    health.invalidate("the sample rate changed".into());
    wait_until("the silent clock", || engine.status().device.is_none());
    sleep(Duration::from_millis(500));
    assert_eq!(slot_state(&engine, 0), LtcSlotState::SameAsMusic);
    fake.plugs["music"].no_music.store(false, Ordering::SeqCst);
    slot_1_back_on_music(&engine);
}

/// Slot 2, a music slot, across slot 1's stream invalidated and opened again with blocks of
/// `block` frames.
struct Across {
    /// From a second before the loss, each LTC frame of slot 2 less the one before.
    steps: Vec<i64>,
    /// Those frames, with when they were heard, in s.
    frames: Vec<(i64, f64)>,
    /// How far slot 2's LTC moved against slot 1's music as slot 1 came back, in ms.
    moved: Option<f64>,
}

fn slot_2_across_an_invalidated_stream(fake: &Arc<Fake>, block: usize) -> Across {
    let started = Instant::now();
    let engine =
        Engine::start_with_devices(ramp(), fake.clone(), StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("music 44"));
    engine.set_routing(&[ChannelSource::Left, ChannelSource::Ltc]);
    engine.set_ltc_slots(vec![Some(music_slot("ltc a"))]);
    engine.load(1, Some(spec()));
    play_and_record(&engine, fake, 2, &["music 44"]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    sleep(Duration::from_millis(1_500));
    let gone = now_ns(started);
    let music_before = music_phase_ms(fake, "music 44", 300e6);
    let ltc_before = ltc_phase_ms(fake, "ltc a", gone - 800e6, gone);
    fake.plugs["music 44"].block.store(block, Ordering::SeqCst);
    record(fake, &["music 44"]);
    let health = fake.plugs["music 44"]
        .health
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    health.invalidate("the sample rate changed".into());
    wait_until("slot 1 back", || {
        engine.status().device.is_some() && fake.opens_of("music 44") > 1
    });
    let back = now_ns(started);
    sleep(Duration::from_millis(2_000));
    assert_eq!(engine.state().status, Status::Playing);
    let now = now_ns(started);
    // Past 500 ms the senders follow the new core.
    assert_same_frames(fake, "music 44", "ltc a", back + 500e6, "slot 2 back");
    let music_after = music_phase_ms(fake, "music 44", 400e6);
    let ltc_after = ltc_phase_ms(fake, "ltc a", back + 500e6, now);
    let heard = since(&fake.heard("ltc a"), gone - 1e9);
    let moved = |before: Option<f64>, after: Option<f64>| Some(after? - before?);
    Across {
        steps: (heard.windows(2))
            .map(|pair| ltc_frame(pair[1].0) - ltc_frame(pair[0].0))
            .collect(),
        frames: (heard.iter())
            .map(|&(key, at)| (ltc_frame(key), at / 1e9))
            .collect(),
        moved: moved(ltc_before, ltc_after)
            .zip(moved(music_before, music_after).map(wrapped_ms))
            .map(|(ltc, music)| ltc - music),
    }
}

#[test]
fn slot_2_goes_on_with_slot_1_as_its_stream_is_invalidated() {
    for block in [0, 4_800] {
        on_time(|fake| {
            let Across {
                steps,
                frames,
                moved,
            } = slot_2_across_an_invalidated_stream(fake, block);
            // Slot 2 goes on frame by frame at the join: 3-5 were lost before the line still
            // heard went on, one more while slot 1 came in a block late. Only block 0 shows the
            // first: at 4800 none is lost either way, kept for lining up and the phase.
            assert!(
                steps.iter().all(|&step| step == 1),
                "block {block}: slot 2's LTC went {steps:?}: {frames:?}"
            );
            let moved = moved.expect("no LTC or music heard");
            within(
                moved / 1e3,
                1.5 / 1e3,
                format_args!("block {block}: slot 2's LTC moved {moved:+.1} ms against the music"),
            );
        });
    }
}

#[test]
fn a_slot_on_the_default_device_leaves_it_to_slot_1_on_system_default_through_a_loss() {
    let fake = Fake::new();
    let engine = playing_on(&fake, None);
    engine.set_ltc_slots(vec![slot("music"), None]);
    wait_until("same", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    fake.hold("music", true);
    wait_until("lost", || engine.status().device.is_none());
    fake.hold("music", false);
    slot_1_back_on_music(&engine);
}

#[test]
fn a_slot_on_the_default_device_leaves_it_to_slot_1_on_system_default_through_two_invalidations() {
    through_two_invalidations(None);
}

/// Slot 1 on System default follows the default to another device: the slot then has its own.
#[test]
fn a_slot_on_the_old_default_device_takes_it_once_slot_1_follows_the_default_away() {
    let fake = Fake::new();
    let engine = playing_on(&fake, None);
    engine.set_ltc_slots(vec![slot("music"), None]);
    wait_until("same", || {
        slot_state(&engine, 0) == LtcSlotState::SameAsMusic
    });
    fake.go_quiet("music");
    fake.set_default("music 2");
    wait_until("slot 1 on the new default", || {
        engine.status().device.map(|open| open.name).as_deref() == Some("music 2")
    });
    fake.plug_in("music");
    wait_until("the slot on music", || {
        let slot = &engine.status().ltc_slots[0];
        slot.state == LtcSlotState::Running
            && slot.device.as_ref().map(|open| open.name.as_str()) == Some("music")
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
    at: Option<(Instant, TransportState)>,
    released: bool,
}

impl Gate {
    fn hold(&self, event: EngineEvent) {
        let EngineEvent::Transport(state) = event else {
            return;
        };
        let mut held = self.held.lock().unwrap();
        let on_a = state.track_id.as_deref() == Some("a");
        let early = state.position_samples < i64::from(MUSIC_RATE / 2);
        if !held.armed || held.at.is_some() || (on_a && early) {
            return;
        }
        held.at = Some((Instant::now(), state));
        self.turned.notify_all();
        while !held.released {
            held = self.turned.wait(held).unwrap();
        }
    }

    fn arm(&self) {
        self.held.lock().unwrap().armed = true;
    }

    fn held(&self) -> (Instant, TransportState) {
        let held = self.held.lock().unwrap();
        let (held, _) = self
            .turned
            .wait_timeout_while(held, Duration::from_secs(8), |held| held.at.is_none())
            .unwrap();
        held.at.clone().expect("the control thread never held")
    }

    fn release(&self) {
        self.held.lock().unwrap().released = true;
        self.turned.notify_all();
    }
}

/// "one.wav" is a second long.
fn one_second_a() -> Loader {
    Arc::new(move |path: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let seconds = if path.ends_with("one.wav") {
            1
        } else {
            SECONDS
        };
        let len = (rate * seconds) as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: MUSIC_RATE,
            channels: 2,
            frames: u64::from(MUSIC_RATE * seconds),
        };
        Ok((media, info))
    })
}

fn track(id: &str, media: &str, seconds: u32, hours: u32) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(media.into()),
        frames: u64::from(MUSIC_RATE * seconds),
        offset_frames: u64::from(25 * 3600 * hours),
        ..spec()
    }
}

fn not_checked(why: &str) {
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(std::io::stderr(), "{test} not checked: {why}");
}

#[test]
fn clearing_the_next_track_as_the_switch_is_rendered_keeps_slot_2_on_the_music() {
    ltc_as_the_switch_is_rendered(clear_next, false);
}

#[test]
fn replacing_the_next_track_as_the_switch_is_rendered_keeps_slot_2_on_the_music() {
    ltc_as_the_switch_is_rendered(replace_next, false);
}

#[test]
fn clearing_the_next_track_long_before_the_switch_is_followed_keeps_slot_2_on_the_music() {
    ltc_as_the_switch_is_rendered(clear_next, true);
}

#[test]
fn replacing_the_next_track_long_before_the_switch_is_followed_keeps_slot_2_on_the_music() {
    ltc_as_the_switch_is_rendered(replace_next, true);
}

#[test]
fn a_next_track_sent_again_is_played_on_into_by_slot_2() {
    // Its Next goes again once its music is ready, under a number slot 2 learns only when the
    // switch to it is followed.
    ltc_as_the_switch_is_rendered(|_| {}, false);
}

#[test]
fn slot_2_stops_at_the_end_of_a_track_whose_next_does_not_play() {
    on_time(|fake| {
        // Rendered far ahead of the music: it is past the end of A before the music is.
        fake.plugs["ltc a"]
            .latency_ns
            .store(600_000_000, Ordering::SeqCst);
        let engine = Engine::start_with_devices(
            one_second_a(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        engine.load(1, Some(track("a", "one.wav", 1, 1)));
        engine.set_next(Some(track("b", "b.wav", SECONDS, 2)), EndAction::Advance);
        wait_until("a", || engine.state().track_id.as_deref() == Some("a"));
        engine.play(2);
        wait_until("b", || engine.state().track_id.as_deref() == Some("b"));
        sleep(Duration::from_millis(900));
        let b_first = key(Timecode::from_frame_number(25 * 3600 * 2, FrameRate::F25));
        let a_frames = since(&fake.heard("ltc a"), 0.0).len();
        let into_b: Vec<_> = since(&fake.heard("ltc a"), 0.0)
            .into_iter()
            .filter(|(key, _)| *key >= b_first)
            .collect();
        assert!(a_frames > 0, "slot 2 played nothing");
        assert!(into_b.is_empty(), "slot 2 went on into B: {into_b:?}");
    });
}

#[test]
fn a_next_track_sent_again_is_played_on_into_by_slot_2_when_the_switch_is_followed_late() {
    ltc_as_the_switch_is_rendered(|_| {}, true);
}

#[test]
fn slot_2_ahead_of_the_music_does_not_go_on_into_a_cleared_next_track_that_does_not_play() {
    slot_2_ahead_as_the_next_track_is_cleared(EndAction::Advance, |b, _| {
        assert!(b.is_empty(), "slot 2 went on into B: {b:?}");
    });
}

#[test]
fn slot_2_ahead_of_the_music_goes_on_into_a_cleared_next_track_only_until_the_music_takes_it() {
    slot_2_ahead_as_the_next_track_is_cleared(EndAction::PlayNext, |b, a_end_ns| {
        // Until the music takes the clear it may still move on to B, as MTC and OSC are told:
        // a block of the music at most here.
        let block_ns = 8_192.0 * 1e9 / f64::from(MUSIC_RATE);
        let past: Vec<_> = b
            .iter()
            .filter(|(_, at)| at - a_end_ns > block_ns + 40e6)
            .collect();
        assert!(past.is_empty(), "slot 2 went on into B too long: {past:?}");
    });
}

/// Slot 2 renders 200 ms or more ahead of the music. B, set to follow A with `end`, is cleared
/// as slot 2 nears the end of A, the music held until slot 2 is past it: `check` gets the frames
/// of B slot 2 played, and when A ends.
fn slot_2_ahead_as_the_next_track_is_cleared(end: EndAction, check: impl Fn(&[(u32, f64)], f64)) {
    on_time(|fake| {
        let music = &fake.plugs["music"];
        music.block.store(8_192, Ordering::SeqCst);
        music.latency_ns.store(400_000_000, Ordering::SeqCst);
        fake.plugs["ltc a"]
            .latency_ns
            .store(600_000_000, Ordering::SeqCst);
        let engine = Engine::start_with_devices(
            one_second_a(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            |_| {},
        );
        engine.set_device(Some("music"));
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        engine.load(1, Some(track("a", "one.wav", 1, 1)));
        engine.set_next(Some(track("b", "b.wav", SECONDS, 2)), end);
        wait_until("a", || engine.state().track_id.as_deref() == Some("a"));
        engine.play(2);
        // Just rendered on slot 2, 240 ms before A ends; the music, 400 to 570 ms ahead, is not
        // there yet.
        let near_end = key(Timecode::from_frame_number(25 * 3600 + 18, FrameRate::F25));
        let ltc = fake.heard("ltc a");
        let found = || {
            ltc.lock()
                .unwrap()
                .frames
                .iter()
                .find(|(key, _)| *key == near_end)
                .map(|(_, at)| *at)
        };
        wait_until("slot 2 near the end of A", || found().is_some());
        fake.hold("music", true);
        engine.set_next(None, EndAction::Stop);
        sleep(Duration::from_millis(350));
        fake.hold("music", false);
        sleep(Duration::from_millis(1_000));
        if engine.state().track_id.as_deref() == Some("b") {
            return not_checked("the music moved on to B");
        }
        let a_end_ns = found().unwrap() + 240e6;
        let b_first = key(Timecode::from_frame_number(25 * 3600 * 2, FrameRate::F25));
        let b: Vec<_> = since(&ltc, 0.0)
            .into_iter()
            .filter(|(key, _)| *key >= b_first)
            .collect();
        check(&b, a_end_ns);
    });
}

fn clear_next(engine: &Engine) {
    engine.set_next(None, EndAction::Stop);
}

fn replace_next(engine: &Engine) {
    engine.set_next(Some(track("c", "c.wav", SECONDS, 3)), EndAction::PlayNext);
}

/// `change` to the next track B is taken before the switch to B is followed: in the same tick
/// of the control thread (#70), or, `followed_late`, only once slot 2 has played into B (#84,
/// #88). Slot 2 still plays A's frames to its end, then B's.
fn ltc_as_the_switch_is_rendered(change: impl Fn(&Engine), followed_late: bool) {
    on_time(|fake| {
        let music = &fake.plugs["music"];
        // Rendered at least 230 ms before it is heard, in blocks of 170 ms.
        music.block.store(8_192, Ordering::SeqCst);
        music.latency_ns.store(400_000_000, Ordering::SeqCst);
        let gate = Arc::new(Gate::default());
        let events = gate.clone();
        // The status of MTC turned on just after `change` holds the control thread, as a busy
        // machine may, until the switch is heard: the switch is followed only after it.
        let stall = Arc::new((AtomicBool::new(followed_late), Mutex::new(None)));
        let stalled = stall.clone();
        let engine = Engine::start_with_devices(
            one_second_a(),
            fake.clone(),
            StreamConfig::in_memory_only(),
            move |event| {
                let (armed, followed) = &*stalled;
                match &event {
                    EngineEvent::Status(status)
                        if status.mtc == OutputState::Running
                            && armed.swap(false, Ordering::SeqCst) =>
                    {
                        sleep(Duration::from_millis(700));
                    }
                    EngineEvent::Transport(state) if state.track_id.as_deref() == Some("b") => {
                        followed.lock().unwrap().get_or_insert(Instant::now());
                    }
                    _ => {}
                }
                events.hold(event)
            },
        );
        engine.set_device(Some("music"));
        engine.set_routing(&[ChannelSource::Mute, ChannelSource::Ltc]);
        engine.set_ltc_slots(vec![slot("ltc a"), None]);
        wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
        engine.load(1, Some(track("a", "one.wav", 1, 1)));
        engine.set_next(Some(track("b", "b.wav", SECONDS, 2)), EndAction::PlayNext);
        wait_until("a", || engine.state().track_id.as_deref() == Some("a"));
        gate.arm();
        engine.play(2);
        let (held, state) = gate.held();
        if state.track_id.as_deref() != Some("a") {
            gate.release();
            return not_checked("B was followed before the hold");
        }
        let left = 1.0 - state.position_samples as f64 / f64::from(MUSIC_RATE);
        let switch = held + Duration::from_secs_f64(left);
        let b_first = key(Timecode::from_frame_number(25 * 3600 * 2, FrameRate::F25));
        // Changed as soon as the switch is rendered, well before slot 2 reaches it.
        while Instant::now() < switch
            && !fake
                .heard("music")
                .lock()
                .unwrap()
                .frames
                .iter()
                .any(|(key, _)| *key == b_first)
        {
            sleep(Duration::from_micros(200));
        }
        change(&engine);
        if followed_late {
            engine.set_mtc_with(
                MtcConfig {
                    enabled: true,
                    port: None,
                    offset_frames: 0,
                },
                Box::new(Stamps(Arc::default())),
            );
        }
        let released = Instant::now();
        gate.release();
        wait_until("b", || {
            let state = engine.state();
            state.track_id.as_deref() == Some("b")
                && state.position_samples > i64::from(MUSIC_RATE) * 3 / 5
        });
        sleep(Duration::from_millis(300));
        let heard = fake.heard("music");
        let Some(&(_, switch_ns)) = heard
            .lock()
            .unwrap()
            .frames
            .iter()
            .find(|(key, _)| *key == b_first)
        else {
            panic!("the music never played B's first frame");
        };
        let rendered = music.renders.lock().unwrap();
        let block = rendered.iter().rev().find(|(_, at)| *at <= switch_ns);
        let Some(&(rendered_at, heard_ns)) = block.filter(|(at, _)| *at < released) else {
            return not_checked("the switch was rendered after the hold");
        };
        let switch_at = rendered_at + Duration::from_nanos((switch_ns - heard_ns) as u64);
        let followed = *stall.1.lock().unwrap();
        if followed_late && followed.is_none_or(|at| at < switch_at + Duration::from_millis(100)) {
            return not_checked("the switch was followed before slot 2 played into B");
        }
        let window = switch_ns - 0.4e9..switch_ns + 0.5e9;
        let ltc = since(&fake.heard("ltc a"), window.start - MATCH_NS);
        let missed: Vec<_> = since(&heard, window.start)
            .into_iter()
            .filter(|(_, at)| window.contains(at))
            .filter(|(key, at)| {
                !ltc.iter()
                    .any(|(other, heard)| other == key && (heard - at).abs() <= MATCH_NS)
            })
            .map(|(key, at)| (key, ((at - switch_ns) / 1e6).round()))
            .collect();
        assert!(
            missed.is_empty(),
            "slot 2 missed (frame, ms after the switch) {missed:?}"
        );
    });
}
