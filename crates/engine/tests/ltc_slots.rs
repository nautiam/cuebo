//! Slots 2 and 3: devices that play LTC beside the music device, opened, lost and found
//! again by the engine, on made-up devices that need no card.

use std::any::Any;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ChannelSource, DeviceInfo, Engine, EngineStatus, Loader, LtcRenderer, LtcSlot, LtcSlotState,
    Media, MediaInfo, OpenDevice, Problem, Status, TrackSpec, TransportState, MAX_LTC_SLOTS,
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
}

struct Fake {
    plugs: HashMap<String, Plug>,
    names: Vec<String>,
    opens: Mutex<Vec<String>>,
    threads: Arc<AtomicUsize>,
    lists: AtomicUsize,
}

impl Fake {
    fn new() -> Arc<Fake> {
        let devices = [
            ("music", MUSIC_RATE),
            ("music 2", MUSIC_RATE),
            ("ltc a", LTC_RATE),
            ("ltc b", LTC_RATE),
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
        })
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
        let block = rate as usize / 100;
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let base = began.duration_since(epoch).as_nanos() as f64;
            let heard_ns = |sample: u64| base + sample as f64 * 1e9 / f64::from(rate);
            let mut decoder = LtcDecoder::new(rate);
            let mut clock = 0u64;
            let mut out = vec![0.0; block * CHANNELS];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(rate) / 1_000_000_000;
                while clock + block as u64 <= due && !quiet.load(Ordering::SeqCst) {
                    render(&mut out, heard_ns(clock) as u64);
                    beat.callback();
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
                sleep(Duration::from_millis(2));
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
                name: name.clone(),
                channels: CHANNELS as u16,
                is_default: name == "music",
            })
            .collect()
    }

    fn open(
        &self,
        name: Option<&str>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let name = name.unwrap_or("music");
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
        name: &str,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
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
        routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
        delay_ms: 0,
        music: false,
    })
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

/// Playing on "music", with its LTC on the second channel.
fn playing(fake: &Arc<Fake>) -> Engine {
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("music"));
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
    // The music's frames from as early as one of `ltc`'s can match.
    let music = since(&fake.heard(music), from_ns - later_ns - MATCH_NS);
    let ltc = since(&fake.heard(ltc), from_ns);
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
    assert!(
        strays.is_empty(),
        "{what}: frames not with the music {strays:?}"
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
fn losing_the_music_device_stops_the_ltc_of_slot_2() {
    let fake = Fake::new();
    let engine = playing(&fake);
    engine.set_ltc_slots(vec![slot("ltc a"), None]);
    wait_until("slot 2", || slot_state(&engine, 0) == LtcSlotState::Running);
    sleep(Duration::from_secs(1));
    fake.unplug("music");
    wait_until("paused", || engine.state().status != Status::Playing);
    let heard = fake.heard("ltc a");
    let stopped = heard.lock().unwrap().last_sound_ns;
    sleep(Duration::from_secs(1));
    assert_eq!(
        heard.lock().unwrap().last_sound_ns,
        stopped,
        "the LTC went on"
    );
    assert_eq!(slot_state(&engine, 0), LtcSlotState::Running);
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
