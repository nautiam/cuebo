//! A device lost and plugged back in opens again by itself, found by a watch that reads names
//! only. Made-up devices that need no card.

use std::any::Any;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::chase::{
    ChaseConfig, ChaseState, InputProblem, SampleKind, TimecodeSample, TimecodeSource,
};
use cuebo_engine::outputs::{no_device_named, Devices, Health, Opened, Renderer};
use cuebo_engine::{
    ChannelSource, ChaseMode, DeviceInfo, EndAction, Engine, Loader, LtcRenderer, LtcSlot,
    LtcSlotState, Media, MediaError, MediaInfo, MusicSlotState, OpenDevice, Problem, Status,
    StreamConfig, TrackSpec,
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
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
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
    health: Mutex<Option<Arc<Health>>>,
}

#[derive(Default)]
struct Fake {
    plugs: Vec<Plug>,
    opens: Mutex<Vec<String>>,
    lists: AtomicUsize,
    reads: AtomicUsize,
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
                health: Mutex::new(None),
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

    fn start(&self, label: &str, mut render: Render, epoch: Instant) -> Result<Opened, Problem> {
        self.opens.lock().unwrap().push(label.to_string());
        let labelled = self.labelled();
        let plug = labelled
            .iter()
            .find(|(name, _)| name == label)
            .map(|(_, plug)| *plug)
            .or_else(|| {
                self.plugs
                    .iter()
                    .find(|plug| plug.name == label && plug.opens_unlisted.load(Ordering::SeqCst))
            })
            .ok_or_else(|| no_device_named(label))?;
        if plug.broken.load(Ordering::SeqCst) {
            return Err(Problem::DeviceOpen("the device is busy".into()));
        }
        let health = Arc::new(Health::default());
        if plug.flapping.load(Ordering::SeqCst) {
            health.invalidate("the sample rate changed".into());
        }
        *plug.health.lock().unwrap() = Some(health.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let block = RATE as usize / 100;
            let mut out = vec![0.0; block * CHANNELS];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(RATE) / 1_000_000_000;
                while clock + block as u64 <= due {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(RATE);
                    render(&mut out, at);
                    beat.callback();
                    clock += block as u64;
                }
                sleep(Duration::from_millis(3));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                name: label.to_string(),
                channels: CHANNELS as u16,
                sample_rate: RATE,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        })
    }
}

impl Devices for Fake {
    fn list(&self) -> Vec<DeviceInfo> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        self.labelled()
            .into_iter()
            .enumerate()
            .map(|(at, (name, _))| DeviceInfo {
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

    fn default_output(&self) -> Option<String> {
        self.labelled().into_iter().next().map(|(name, _)| name)
    }

    fn open(
        &self,
        name: Option<&str>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let label = match name {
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
            Some(name) => name.to_string(),
            None => match self.labelled().into_iter().next() {
                Some((label, _)) => label,
                None => {
                    self.opens.lock().unwrap().push(String::new());
                    return Err(Problem::NoDevice);
                }
            },
        };
        let mut renderer = make(RATE, CHANNELS);
        self.start(
            &label,
            Box::new(move |out, at| renderer.render(out, at)),
            epoch,
        )
    }

    fn open_ltc(
        &self,
        name: &str,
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
    Arc::new(|_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = rate as usize * 30;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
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
    let devices: Arc<dyn Devices> = fake.clone();
    Engine::start_with_devices(loader(), devices, StreamConfig::in_memory_only(), |_| {})
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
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

#[test]
fn found_while_playing_on_silence_waits_until_stopped() {
    let fake = Fake::new(&[("A", None, false)]);
    let engine = start(&fake);
    engine.set_device(Some("A"));
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_until("play", || engine.state().status == Status::Playing);
    fake.plug_in("A", None);
    sleep(Duration::from_millis(2_500));
    assert_eq!(device(&engine), None, "opened while playing");
    assert_eq!(engine.state().status, Status::Playing);
    engine.pause(3);
    wait_until("A", || device(&engine).as_deref() == Some("A"));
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
fn a_device_kept_for_slot_1_is_not_taken_by_a_twin_waiting_on_slot_2() {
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
    sleep(Duration::from_millis(3_500));
    assert_eq!(fake.opens_of("X"), 0, "taken while slot 1 waits for a stop");
    assert_eq!(engine.status().ltc_slots[0].state, LtcSlotState::Lost);
    engine.pause(3);
    wait_until("slot 1", || device(&engine).as_deref() == Some("X"));
    assert_eq!(engine.status().ltc_slots[0].state, LtcSlotState::Lost);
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
