//! Slots 2 and 3 play from a cache, mixed into the main music at their offsets.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{Devices, Health, Opened, Renderer};
use cuebo_engine::{
    AuxSpec, AuxState, DeviceInfo, Engine, EngineEvent, Loader, Media, MediaInfo, OpenDevice,
    Problem, SlotMix, Status, StreamConfig, TrackSpec,
};
use timecode::FrameRate;

const RATE: u32 = 44_100;
const TRACK_RATE: u32 = 48_000;
const SECONDS: f64 = 30.0;
const MAIN: f32 = 0.25;
const AUX: f32 = 0.5;

type Heard = Arc<Mutex<Vec<f32>>>;

/// Renders in real time and keeps the left channel of everything it rendered.
struct Recorder(Heard);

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

impl Devices for Recorder {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            name: "rec".into(),
            channels: 2,
            is_default: true,
        }]
    }

    fn open(
        &self,
        _: Option<&str>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(RATE, 2);
        let heard = self.0.clone();
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let thread = std::thread::spawn(move || {
            const FRAMES: usize = 512;
            let began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; FRAMES * 2];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(RATE) / 1_000_000_000;
                while clock <= due {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(RATE);
                    renderer.render(&mut out, at);
                    beat.callback();
                    heard.lock().unwrap().extend(out.iter().step_by(2));
                    clock += FRAMES as u64;
                }
                sleep(Duration::from_millis(2));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                name: "rec".into(),
                channels: 2,
                sample_rate: RATE,
            },
            health,
            stream: Box::new(Rendering {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        })
    }
}

/// The main slot: `MAIN` all through, counted per decode.
fn main_loader(decodes: Arc<AtomicUsize>) -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        decodes.fetch_add(1, Ordering::SeqCst);
        let len = (SECONDS * f64::from(rate)) as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![MAIN; len].into_boxed_slice(),
            right: vec![MAIN; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: TRACK_RATE,
            channels: 2,
            frames: (SECONDS * f64::from(TRACK_RATE)) as u64,
        };
        Ok((media, info))
    })
}

struct Rig {
    engine: Engine,
    heard: Heard,
    events: Arc<Mutex<Vec<EngineEvent>>>,
    decodes: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
    dir: PathBuf,
}

fn rig(config: impl FnOnce(PathBuf) -> StreamConfig) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let heard: Heard = Arc::default();
    let events: Arc<Mutex<Vec<EngineEvent>>> = Arc::default();
    let decodes = Arc::new(AtomicUsize::new(0));
    let sink = events.clone();
    let engine = Engine::start_with_devices(
        main_loader(decodes.clone()),
        Arc::new(Recorder(heard.clone())),
        config(path.join("cache")),
        move |event| sink.lock().unwrap().push(event),
    );
    engine.set_device(Some("rec"));
    Rig {
        engine,
        heard,
        events,
        decodes,
        _dir: dir,
        dir: path,
    }
}

/// `AUX` all through, at 48 kHz.
fn wav(dir: &Path, name: &str, seconds: f64) -> PathBuf {
    let path = dir.join(name);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: TRACK_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for _ in 0..(seconds * f64::from(TRACK_RATE)) as usize * 2 {
        writer.write_sample(16_384i16).unwrap();
    }
    writer.finalize().unwrap();
    path
}

fn slot(offset_samples: i64, gain_db: f64, muted: bool) -> SlotMix {
    SlotMix {
        offset_samples,
        gain_db,
        muted,
    }
}

fn track(aux: Option<&Path>, mix: SlotMix) -> TrackSpec {
    TrackSpec {
        id: "t".into(),
        media: Some("main.wav".into()),
        sample_rate: TRACK_RATE,
        frames: (SECONDS * f64::from(TRACK_RATE)) as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F30,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [
            aux.map(|path| AuxSpec {
                path: path.to_path_buf(),
                mix,
            }),
            None,
        ],
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < until, "waited too long: {what}");
        sleep(Duration::from_millis(2));
    }
}

fn heard_since(rig: &Rig, from: usize) -> Vec<f32> {
    rig.heard.lock().unwrap()[from..].to_vec()
}

fn heard_now(rig: &Rig) -> usize {
    rig.heard.lock().unwrap().len()
}

fn sounds(rig: &Rig, from: usize, level: f32) -> bool {
    heard_since(rig, from)
        .iter()
        .any(|&sample| (sample - level).abs() < 1e-3)
}

fn playing(rig: &Rig, seq: u64) {
    wait_for("playing", || {
        let state = rig.engine.state();
        state.seq == seq && state.status == Status::Playing
    });
}

#[test]
fn an_offset_in_track_samples_lands_at_the_same_time_at_the_engine_rate() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 2.0);
    // Half a second of the 48 kHz track: 22_050 samples at 44.1 kHz.
    rig.engine
        .load(1, Some(track(Some(&aux), slot(24_000, 0.0, false))));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    let from = heard_now(&rig);
    rig.engine.play(2);
    wait_for("the slot heard", || sounds(&rig, from, MAIN + AUX));
    let heard = heard_since(&rig, from);
    // The fade-in of a play is silent at its first sample, the track's sample 0.
    let start = heard.iter().position(|&s| s != 0.0).unwrap() - 1;
    let enter = heard.iter().position(|&s| s > MAIN + 0.01).unwrap();
    assert_eq!(enter - start, 22_050, "{:?}", &heard[enter - 2..enter + 3]);
}

#[test]
fn a_new_slot_mix_while_playing_reloads_nothing() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 2.0);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(0, 0.0, false))));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    let from = heard_now(&rig);
    rig.engine.play(2);
    playing(&rig, 2);
    wait_for("both heard", || sounds(&rig, from, MAIN + AUX));
    let before = rig.engine.state().position_samples;
    let events_before = rig.events.lock().unwrap().len();
    let from = heard_now(&rig);
    rig.engine
        .set_slot_mix([slot(0, 0.0, false), slot(0, 0.0, true), SlotMix::default()]);
    wait_for("the slot muted", || {
        let heard = heard_since(&rig, from);
        heard.len() > 4_410 && heard[heard.len() - 1] == MAIN
    });
    let state = rig.engine.state();
    assert_eq!(state.status, Status::Playing);
    assert!(state.position_samples > before);
    assert_eq!(rig.decodes.load(Ordering::SeqCst), 1);
    let reloads = rig.events.lock().unwrap()[events_before..]
        .iter()
        .filter(|event| {
            matches!(event, EngineEvent::Status(status) if status.aux[0] != AuxState::Ready)
        })
        .count();
    assert_eq!(reloads, 0);
    // No sample drops: the mute ramps down.
    let heard = heard_since(&rig, from);
    for pair in heard.windows(2) {
        assert!((pair[1] - pair[0]).abs() < 0.01, "{pair:?}");
    }
}

#[test]
fn a_slot_still_preparing_does_not_hold_the_play_and_comes_in_when_ready() {
    let rig = rig(|cache| StreamConfig {
        write_bytes_per_second: 10_000_000,
        ..StreamConfig::new(cache)
    });
    // Made at full speed until the play is told, some hundred times longer than that takes.
    let aux = wav(&rig.dir, "aux.wav", 120.0);
    let from = heard_now(&rig);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(0, 0.0, false))));
    rig.engine.play(2);
    playing(&rig, 2);
    assert!(
        matches!(rig.engine.status().aux[0], AuxState::Preparing { .. }),
        "{:?}",
        rig.engine.status().aux
    );
    assert!(sounds(&rig, from, MAIN));
    assert!(!sounds(&rig, from, MAIN + AUX));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    wait_for("the slot heard", || sounds(&rig, from, MAIN + AUX));
    assert_eq!(rig.engine.state().status, Status::Playing);
}

#[test]
fn a_video_without_audio_is_told_and_the_track_plays() {
    let rig = rig(StreamConfig::new);
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video/no-audio.mp4");
    let from = heard_now(&rig);
    rig.engine
        .load(1, Some(track(Some(&video), slot(0, 0.0, false))));
    wait_for("no audio told", || {
        rig.engine.status().aux[0] == AuxState::NoAudio
    });
    assert_eq!(rig.engine.status().problem, None);
    rig.engine.play(2);
    playing(&rig, 2);
    wait_for("the main slot heard", || sounds(&rig, from, MAIN));
}

#[test]
fn the_meter_of_slot_1_sees_the_slots() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 2.0);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(0, 0.0, false))));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    let from = heard_now(&rig);
    rig.engine.play(2);
    wait_for("both heard", || sounds(&rig, from, MAIN + AUX));
    let _ = rig.engine.take_levels();
    sleep(Duration::from_millis(100));
    let levels = rig.engine.take_levels();
    let music = levels.iter().find(|slot| slot.slot == 1).unwrap();
    assert!(music.peaks[0] > MAIN + 0.2, "{levels:?}");
}
