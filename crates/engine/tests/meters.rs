//! Peak meters: what each output channel of each slot carries, measured after the mix.

use std::any::Any;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Meter, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ltc_out, Anchor, ChannelSource, Command, Core, DeviceInfo, Engine, LoadedTrack, Loader,
    LtcCommand, LtcFeed, LtcRenderer, LtcSlot, LtcSlotState, LtcTrack, Media, MediaInfo, Music,
    OpenDevice, Problem, SlotLevels, Status, TimeMap, TrackSpec, MAX_CHANNELS,
};
use timecode::ltc::{dbfs_to_amplitude, DEFAULT_LTC_LEVEL_DBFS};
use timecode::FrameRate;

const RATE: u32 = 48_000;
const SECONDS: u32 = 20;

fn db(peak: f32) -> f32 {
    20.0 * peak.log10()
}

fn media(left: Vec<f32>, right: Vec<f32>) -> Arc<LoadedTrack> {
    let frames = left.len() as i64;
    Arc::new(LoadedTrack {
        id: "a".into(),
        media: Some(Music::Memory(Arc::new(Media {
            sample_rate: RATE,
            left: left.into_boxed_slice(),
            right: right.into_boxed_slice(),
        }))),
        frames,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    })
}

fn sine(amplitude: f32, len: usize) -> Vec<f32> {
    (0..len)
        .map(|i| amplitude * (std::f32::consts::TAU * 1_000.0 * i as f32 / RATE as f32).sin())
        .collect()
}

fn routes(channels: &[ChannelSource]) -> [ChannelSource; MAX_CHANNELS] {
    let mut map = [ChannelSource::Mute; MAX_CHANNELS];
    map[..channels.len()].copy_from_slice(channels);
    map
}

/// A core with a meter, `track` loaded and playing, rendered for half a second.
fn played(channels: &[ChannelSource], track: Arc<LoadedTrack>, ltc: Option<f32>) -> Vec<f32> {
    let meter = Arc::new(Meter::new(channels.len()));
    let mut core = Core::new(RATE, channels.len());
    core.set_meter(meter.clone());
    core.apply(Command::Routing(routes(channels)));
    if let Some(ltc) = ltc {
        core.apply(Command::Gains { music: 1.0, ltc });
    }
    core.apply(Command::Load {
        seq: 1,
        track: Some(track),
    });
    core.apply(Command::Play { seq: 2 });
    let mut out = vec![0.0; 480 * channels.len()];
    for _ in 0..50 {
        core.render(&mut out);
    }
    meter.take()
}

#[test]
fn a_sine_at_minus_6_dbfs_reads_minus_6_db() {
    let amplitude = 10f32.powf(-6.0 / 20.0);
    let len = RATE as usize;
    let peaks = played(
        &[ChannelSource::Left, ChannelSource::Right],
        media(sine(amplitude, len), sine(amplitude, len)),
        Some(0.0),
    );
    for peak in peaks {
        assert!((db(peak) + 6.0).abs() <= 0.1, "{} dB", db(peak));
    }
}

#[test]
fn mute_reads_zero_and_mono_the_mean_of_the_two_sides() {
    let len = RATE as usize;
    let peaks = played(
        &[
            ChannelSource::Left,
            ChannelSource::Mute,
            ChannelSource::Mono,
            ChannelSource::Right,
        ],
        media(vec![0.5; len], vec![0.1; len]),
        Some(0.0),
    );
    assert_eq!(peaks[0], 0.5);
    assert_eq!(peaks[1], 0.0);
    assert!((peaks[2] - 0.3).abs() < 1e-6, "{}", peaks[2]);
    assert_eq!(peaks[3], 0.1);
}

#[test]
fn ltc_at_its_default_level_reads_that_level() {
    let len = RATE as usize;
    let peaks = played(
        &[ChannelSource::Ltc, ChannelSource::Left],
        media(vec![0.0; len], vec![0.0; len]),
        None,
    );
    assert_eq!(peaks[0], dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS));
    assert_eq!(peaks[1], 0.0);
}

#[test]
fn nothing_playing_reads_zero() {
    let meter = Arc::new(Meter::new(2));
    let mut core = Core::new(RATE, 2);
    core.set_meter(meter.clone());
    let mut out = vec![0.0; 960];
    core.render(&mut out);
    assert_eq!(meter.take(), vec![0.0, 0.0]);
}

fn ltc_renderer(map: &Arc<TimeMap>, gain: Option<f32>) -> (LtcRenderer, Arc<Meter>) {
    let (mut control, mut renderer) = ltc_out(map.clone(), 44_100, 2);
    let meter = Arc::new(Meter::new(2));
    renderer.set_meter(meter.clone());
    assert!(control.send(LtcCommand::Routing(routes(&[
        ChannelSource::Mute,
        ChannelSource::Ltc
    ]))));
    if let Some(gain) = gain {
        assert!(control.send(LtcCommand::Gain(gain)));
    }
    let track = LtcTrack {
        rate: FrameRate::F25,
        origin: 90_000,
        end: i64::from(RATE) * 60,
    };
    assert!(control.send(LtcCommand::Feed(LtcFeed {
        engine_rate: RATE,
        track: Some(track),
        loads: 1,
        next: None,
    })));
    // The control end may go: what it sent is already queued.
    drop(control);
    (renderer, meter)
}

fn run_ltc(map: &TimeMap, renderer: &mut LtcRenderer) {
    let mut out = vec![0.0; 441 * 2];
    for n in 0..100i64 {
        let at = n as u64 * 10_000_000;
        map.publish(Anchor {
            position: n * 480,
            at_nanos: at + 12_000_000,
            playing: true,
            generation: 1,
            loads: 1,
        });
        renderer.render(&mut out, at + 27_000_000);
    }
}

#[test]
fn the_ltc_of_another_device_reads_its_level_and_zero_when_off() {
    let map = Arc::new(TimeMap::default());
    let (mut renderer, meter) = ltc_renderer(&map, None);
    run_ltc(&map, &mut renderer);
    assert_eq!(
        meter.take(),
        vec![0.0, dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS)]
    );

    let map = Arc::new(TimeMap::default());
    let (mut renderer, meter) = ltc_renderer(&map, Some(0.0));
    run_ltc(&map, &mut renderer);
    assert_eq!(meter.take(), vec![0.0, 0.0]);
}

type Render = Box<dyn FnMut(&mut [f32], u64) + Send>;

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

/// Devices by name with their channel count; none at all means the silent clock.
struct Fake {
    devices: Mutex<Vec<(&'static str, usize)>>,
    open: Mutex<Vec<(String, Arc<Health>)>>,
}

impl Fake {
    fn new(devices: Vec<(&'static str, usize)>) -> Arc<Fake> {
        Arc::new(Fake {
            devices: Mutex::new(devices),
            open: Mutex::default(),
        })
    }

    fn unplug(&self, name: &str) {
        self.devices
            .lock()
            .unwrap()
            .retain(|(device, _)| *device != name);
        for (device, health) in self.open.lock().unwrap().iter() {
            if device == name {
                health.lose("unplugged".into());
            }
        }
    }

    fn plug_in(&self, name: &'static str, channels: usize) {
        self.devices.lock().unwrap().push((name, channels));
    }

    fn channels(&self, name: &str) -> Result<usize, Problem> {
        self.devices
            .lock()
            .unwrap()
            .iter()
            .find(|(device, _)| *device == name)
            .map(|(_, channels)| *channels)
            .ok_or_else(|| Problem::DeviceOpen("not here".into()))
    }

    fn start(&self, name: &str, channels: usize, epoch: Instant, mut render: Render) -> Opened {
        let health = Arc::new(Health::default());
        self.open
            .lock()
            .unwrap()
            .push((name.to_string(), health.clone()));
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let base = began.duration_since(epoch).as_nanos() as u64;
            let mut clock = 0u64;
            let mut out = vec![0.0; 480 * channels];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(RATE) / 1_000_000_000;
                while clock + 480 <= due {
                    render(&mut out, base + clock * 1_000_000_000 / u64::from(RATE));
                    beat.callback();
                    clock += 480;
                }
                sleep(Duration::from_millis(3));
            }
        });
        Opened {
            info: OpenDevice {
                id: None,
                name: name.into(),
                channels: channels as u16,
                sample_rate: RATE,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        }
    }
}

impl Devices for Fake {
    fn list(&self) -> Vec<DeviceInfo> {
        self.devices
            .lock()
            .unwrap()
            .iter()
            .map(|(name, channels)| DeviceInfo {
                id: None,
                name: name.to_string(),
                channels: *channels as u16,
                is_default: false,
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
        let name = name.ok_or(Problem::NoDevice)?;
        let channels = self.channels(name)?;
        let mut renderer = make(RATE, channels);
        Ok(self.start(
            name,
            channels,
            epoch,
            Box::new(move |out, at| renderer.render(out, at)),
        ))
    }

    fn open_ltc(
        &self,
        name: &DeviceRef,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
        let name = name.label.as_str();
        let channels = self.channels(name)?;
        let mut renderer = make(RATE, channels);
        Ok(self.start(
            name,
            channels,
            epoch,
            Box::new(move |out, at| renderer.render(out, at)),
        ))
    }
}

fn loader() -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = (rate * SECONDS) as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.5; len].into_boxed_slice(),
            right: vec![0.25; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: RATE,
            channels: 2,
            frames: u64::from(RATE * SECONDS),
        };
        Ok((media, info))
    })
}

fn spec() -> TrackSpec {
    TrackSpec {
        id: "a".into(),
        media: Some("a.wav".into()),
        sample_rate: RATE,
        frames: u64::from(RATE * SECONDS),
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn wait_for(what: &str, engine: &Engine, done: impl Fn(&[SlotLevels]) -> bool) -> Vec<SlotLevels> {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        let levels = engine.take_levels();
        if done(&levels) {
            return levels;
        }
        assert!(
            Instant::now() < until,
            "waited too long for {what}: {levels:?}"
        );
        sleep(Duration::from_millis(20));
    }
}

fn shape(levels: &[SlotLevels]) -> Vec<(u8, bool, usize)> {
    levels
        .iter()
        .map(|slot| (slot.slot, slot.live, slot.peaks.len()))
        .collect()
}

fn ltc_slot(device: &str, channels: usize) -> Option<LtcSlot> {
    let mut routes = vec![ChannelSource::Mute; channels];
    routes[1] = ChannelSource::Ltc;
    Some(LtcSlot {
        device: device.into(),
        device_id: None,
        routes,
        delay_ms: 0,
        music: false,
    })
}

#[test]
fn the_silent_clock_is_not_live_but_still_measures() {
    let fake = Fake::new(Vec::new());
    let engine = Engine::start_with_devices(loader(), fake, StreamConfig::in_memory_only(), |_| {});
    engine.load(1, Some(spec()));
    engine.play(2);
    let until = Instant::now() + Duration::from_secs(8);
    while engine.state().status != Status::Playing {
        assert!(Instant::now() < until, "never played");
        sleep(Duration::from_millis(10));
    }
    let levels = wait_for("the music", &engine, |levels| {
        levels.first().is_some_and(|slot| slot.peaks[0] > 0.0)
    });
    assert_eq!(shape(&levels), vec![(1, false, 2)]);
    assert_eq!(levels[0].peaks, vec![0.5, 0.25]);
}

#[test]
fn the_channels_follow_the_device_and_an_off_slot_is_not_listed() {
    let fake = Fake::new(vec![("two", 2), ("eight", 8), ("eight b", 8)]);
    let engine = Engine::start_with_devices(loader(), fake, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("two"));
    wait_for("two channels", &engine, |levels| {
        shape(levels) == vec![(1, true, 2)]
    });
    engine.set_device(Some("eight"));
    wait_for("eight channels", &engine, |levels| {
        shape(levels) == vec![(1, true, 8)]
    });

    engine.set_ltc_slots(vec![ltc_slot("two", 2), None]);
    wait_for("slot 2 on two", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (2, true, 2)]
    });
    engine.set_ltc_slots(vec![ltc_slot("eight b", 8), None]);
    wait_for("slot 2 on eight b", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (2, true, 8)]
    });
    // On the music's own device the slot shows what that device plays.
    engine.set_ltc_slots(vec![None, ltc_slot("eight", 8)]);
    wait_for("slot 3 on the music device", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (3, true, 8)]
    });
    // Wanted but not there: listed, not live, one zero per channel set.
    engine.set_ltc_slots(vec![ltc_slot("gone", 4), None]);
    let levels = wait_for("slot 2 missing", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (2, false, 4)]
    });
    assert_eq!(levels[1].peaks, vec![0.0; 4]);
}

#[test]
fn a_device_that_will_not_open_falls_back_to_the_silent_clock() {
    let fake = Fake::new(vec![("two", 2)]);
    let engine = Engine::start_with_devices(loader(), fake, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("two"));
    wait_for("the device", &engine, |levels| {
        shape(levels) == vec![(1, true, 2)]
    });
    engine.set_device(None);
    wait_for("the silent clock", &engine, |levels| {
        shape(levels) == vec![(1, false, 2)]
    });
}

#[test]
fn a_slot_on_the_music_device_reads_what_slot_1_reads() {
    let fake = Fake::new(vec![("eight", 8)]);
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("eight"));
    engine.set_ltc_slots(vec![None, ltc_slot("eight", 8)]);
    engine.load(1, Some(spec()));
    engine.play(2);
    let levels = wait_for("the music on both", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (3, true, 8)] && levels[0].peaks[0] > 0.0
    });
    assert_eq!(levels[0].peaks[..2], [0.5, 0.25]);
    assert_eq!(levels[1].peaks, levels[0].peaks);

    // The device goes: the music falls back to the silent clock, and the slot has no device.
    fake.unplug("eight");
    let levels = wait_for("the silent clock", &engine, |levels| {
        shape(levels) == vec![(1, false, 2), (3, false, 8)]
    });
    assert_eq!(levels[1].peaks, vec![0.0; 8]);
}

#[test]
fn a_slot_on_the_device_slot_1_comes_back_on() {
    let fake = Fake::new(vec![("eight", 8)]);
    let engine = Engine::start_with_devices(
        loader(),
        fake.clone(),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("eight"));
    engine.set_ltc_slots(vec![None, ltc_slot("eight", 8)]);
    engine.load(1, Some(spec()));
    engine.play(2);
    wait_for("the music on both", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (3, true, 8)] && levels[0].peaks[0] > 0.0
    });
    fake.unplug("eight");
    wait_for("the silent clock", &engine, |levels| {
        shape(levels) == vec![(1, false, 2), (3, false, 8)]
    });
    fake.plug_in("eight", 8);
    let levels = wait_for("the music on both again", &engine, |levels| {
        shape(levels) == vec![(1, true, 8), (3, true, 8)] && levels[0].peaks[0] > 0.0
    });
    assert_eq!(levels[1].peaks, levels[0].peaks);
    assert_eq!(engine.state().status, Status::Playing);
    let slot = &engine.status().ltc_slots[1];
    assert_eq!(slot.state, LtcSlotState::SameAsMusic);
}
