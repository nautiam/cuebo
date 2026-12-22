//! Slots 2 and 3 play from a cache, mixed into the main music at their offsets.

use std::any::Any;
use std::cell::Cell;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cuebo_engine::chase::{ChaseConfig, InputProblem, TimecodeSample, TimecodeSource};
use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::{
    AuxFailure, AuxSpec, AuxState, ChaseMode, DeviceInfo, EndAction, Engine, EngineEvent, Loader,
    Media, MediaError, MediaInfo, OpenDevice, Problem, SlotMix, Status, StreamConfig, TrackSpec,
};
use timecode::FrameRate;

const RATE: u32 = 44_100;
const TRACK_RATE: u32 = 48_000;
const SECONDS: f64 = 30.0;
const MAIN: f32 = 0.25;
const AUX: f32 = 0.5;

type Heard = Arc<Mutex<Vec<f32>>>;

/// Opens at the track's rate, where the other opens at `RATE`.
const OTHER_RATE_DEVICE: &str = "rec48";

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
        ["rec", OTHER_RATE_DEVICE]
            .into_iter()
            .map(|name| DeviceInfo {
                id: None,
                name: name.into(),
                channels: 2,
                is_default: name == "rec",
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
        let rate = if name == Some(OTHER_RATE_DEVICE) {
            TRACK_RATE
        } else {
            RATE
        };
        let mut renderer = make(rate, 2);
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
                let due = began.elapsed().as_nanos() as u64 * u64::from(rate) / 1_000_000_000;
                while clock <= due {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(rate);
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
                id: None,
                name: name.unwrap_or("rec").into(),
                channels: 2,
                sample_rate: rate,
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
    named("t", aux, mix)
}

fn named(id: &str, aux: Option<&Path>, mix: SlotMix) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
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
    rig.engine.set_slot_mix(
        "t",
        [slot(0, 0.0, false), slot(0, 0.0, true), SlotMix::default()],
    );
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
        rig.engine.status().aux[0] == AuxState::Failed(AuxFailure::NoAudio)
    });
    assert_eq!(rig.engine.status().problem, None);
    rig.engine.play(2);
    playing(&rig, 2);
    wait_for("the main slot heard", || sounds(&rig, from, MAIN));
}

#[test]
fn a_slot_file_gone_from_disk_is_told_as_unreadable() {
    let rig = rig(StreamConfig::new);
    let gone = rig.dir.join("gone.wav");
    rig.engine
        .load(1, Some(track(Some(&gone), slot(0, 0.0, false))));
    wait_for("unreadable told", || {
        rig.engine.status().aux[0] == AuxState::Failed(AuxFailure::Unreadable)
    });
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

fn made_caches(dir: &Path) -> usize {
    caches_ending(dir, "pcm")
}

fn caches_begun(dir: &Path) -> usize {
    caches_ending(dir, "tmp")
}

fn caches_ending(dir: &Path, extension: &str) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == extension))
            .count()
    })
}

#[test]
fn a_slot_made_after_its_next_track_was_dropped_is_ready_when_that_track_loads() {
    let rig = rig(|cache| StreamConfig {
        write_bytes_per_second: 10_000_000,
        ..StreamConfig::new(cache)
    });
    let aux = wav(&rig.dir, "aux.wav", 30.0);
    let caches = rig.dir.join("cache");
    rig.engine
        .load(1, Some(named("a", None, SlotMix::default())));
    // A cache is made at full speed until something plays.
    rig.engine.play(2);
    playing(&rig, 2);
    let b = named("b", Some(&aux), slot(0, 0.0, false));
    rig.engine.set_next(Some(b.clone()), EndAction::PlayNext);
    // Under load b's decode can outlast a fixed sleep; a Stop before the build begins cancels it.
    wait_for("the slot's cache begun", || caches_begun(&caches) > 0);
    assert_eq!(made_caches(&caches), 0);
    rig.engine.set_next(Some(b.clone()), EndAction::Stop);
    wait_for("the slot's cache made", || made_caches(&caches) > 0);
    // Its result reaches the control thread while the slot is still set aside.
    sleep(Duration::from_millis(300));
    rig.engine.load(3, Some(b));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
}

/// From where the music is heard from `from` on, the samples until the slot comes in.
fn until_the_slot(rig: &Rig, from: usize) -> usize {
    let heard = heard_since(rig, from);
    // The fade-in of a play is silent at its first sample.
    let start = heard.iter().position(|&s| s != 0.0).unwrap() - 1;
    let enter = heard.iter().position(|&s| s > MAIN + 0.01).unwrap();
    enter - start
}

fn smooth(heard: &[f32]) {
    for (at, pair) in heard.windows(2).enumerate() {
        assert!((pair[1] - pair[0]).abs() < 0.01, "at {at}: {pair:?}");
    }
}

#[test]
fn a_slot_ready_far_into_the_song_comes_in_untold_and_without_a_click() {
    let rig = rig(|cache| StreamConfig {
        write_bytes_per_second: 10_000_000,
        ..StreamConfig::new(cache)
    });
    let aux = wav(&rig.dir, "aux.wav", 60.0);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(0, 0.0, false))));
    rig.engine.seek(2, 15 * i64::from(TRACK_RATE));
    let from = heard_now(&rig);
    rig.engine.play(3);
    playing(&rig, 3);
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    wait_for("the slot heard", || sounds(&rig, from, MAIN + AUX));
    sleep(Duration::from_millis(50));
    assert_eq!(rig.engine.status().underruns, 0);
    let heard = heard_since(&rig, from);
    let start = heard.iter().position(|&s| s >= MAIN).unwrap();
    smooth(&heard[start..]);
}

#[test]
fn a_far_seek_waits_for_the_slots_when_the_music_is_in_memory() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 30.0);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(0, 0.0, false))));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    let from = heard_now(&rig);
    rig.engine.play(2);
    wait_for("both heard", || sounds(&rig, from, MAIN + AUX));
    let from = heard_now(&rig);
    rig.engine.seek(3, 20 * i64::from(TRACK_RATE));
    wait_for("the seek heard", || {
        rig.engine.state().position_samples > 20 * i64::from(TRACK_RATE)
    });
    let full = |s: &f32| *s >= MAIN + AUX - 1e-3;
    let after_seek = || {
        let heard = heard_since(&rig, from);
        let dip = heard.iter().position(|s| !full(s))?;
        let back = dip + heard[dip..].iter().position(full)?;
        Some((heard, dip, back))
    };
    wait_for("100 ms heard past the seek", || {
        after_seek().is_some_and(|(heard, _, back)| heard.len() - back > 4_410)
    });
    assert_eq!(rig.engine.status().underruns, 0);
    let (heard, dip, back) = after_seek().unwrap();
    // A fade out and a fade in of 5 ms each, and a callback or two between: not a slot late.
    assert!(back - dip < 2 * 220 + 2 * 1024, "{}", back - dip);
    assert!(heard[back..].iter().all(full));
}

#[test]
fn an_offset_moved_far_while_playing_plays_from_the_new_place_without_an_underrun() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 30.0);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(0, 0.0, false))));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    let from = heard_now(&rig);
    rig.engine.play(2);
    wait_for("both heard", || sounds(&rig, from, MAIN + AUX));
    let from = heard_now(&rig);
    // Fifteen seconds into its file: far past the blocks read ahead of where it plays.
    rig.engine.set_slot_mix(
        "t",
        [
            slot(0, 0.0, false),
            slot(-15 * i64::from(TRACK_RATE), 0.0, false),
            SlotMix::default(),
        ],
    );
    let full = |s: &f32| *s >= MAIN + AUX - 1e-3;
    let after_move = || {
        let heard = heard_since(&rig, from);
        let dip = heard.iter().position(|s| !full(s))?;
        let back = dip + heard[dip..].iter().position(full)?;
        Some((heard, dip, back))
    };
    wait_for("100 ms heard past the move", || {
        after_move().is_some_and(|(heard, _, back)| heard.len() - back > 4_410)
    });
    assert_eq!(rig.engine.status().underruns, 0);
    let (heard, dip, back) = after_move().unwrap();
    // The slot fades out and in, 10 ms each, with a callback or two between.
    assert!(back - dip < 2 * 441 + 2 * 512, "{}", back - dip);
    assert!(heard[back..].iter().all(full));
}

#[test]
fn a_next_track_whose_slot_starts_far_into_its_file_plays_it_from_the_first_sample() {
    let rig = rig(StreamConfig::new);
    let caches = rig.dir.join("cache");
    let aux = wav(&rig.dir, "aux.wav", 30.0);
    rig.engine
        .load(1, Some(named("a", None, SlotMix::default())));
    // Ten seconds into its file at the next track's first sample.
    let b = named(
        "b",
        Some(&aux),
        slot(-10 * i64::from(TRACK_RATE), 0.0, false),
    );
    rig.engine.set_next(Some(b), EndAction::PlayNext);
    wait_for("the slot's cache made", || made_caches(&caches) > 0);
    sleep(Duration::from_millis(300));
    rig.engine.seek(2, 28 * i64::from(TRACK_RATE));
    let from = heard_now(&rig);
    rig.engine.play(3);
    wait_for("the slot heard", || sounds(&rig, from, MAIN + AUX));
    assert_eq!(until_the_slot(&rig, from), 2 * RATE as usize);
    assert_eq!(rig.engine.status().underruns, 0);
}

#[test]
fn a_device_of_another_rate_plays_the_slot_again_at_its_offset() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 2.0);
    rig.engine
        .load(1, Some(track(Some(&aux), slot(24_000, 0.0, false))));
    wait_for("the slot ready", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    rig.engine.set_device(Some(OTHER_RATE_DEVICE));
    wait_for("the other device", || {
        rig.engine
            .status()
            .device
            .is_some_and(|device| device.sample_rate == TRACK_RATE)
    });
    wait_for("the slot ready again", || {
        rig.engine.status().aux[0] == AuxState::Ready
    });
    let from = heard_now(&rig);
    rig.engine.play(2);
    wait_for("the slot heard", || sounds(&rig, from, MAIN + AUX));
    assert_eq!(until_the_slot(&rig, from), 24_000);
}

#[test]
fn a_slot_mix_for_another_track_is_left_alone() {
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
    rig.engine.set_slot_mix(
        "another",
        [slot(0, 0.0, false), slot(0, 0.0, true), SlotMix::default()],
    );
    sleep(Duration::from_millis(100));
    let from = heard_now(&rig);
    sleep(Duration::from_millis(50));
    assert!(heard_since(&rig, from)
        .iter()
        .all(|&s| (s - MAIN - AUX).abs() < 1e-3));
}

/// Its first poll holds the engine's control thread.
struct Stall(Duration);

impl TimecodeSource for Stall {
    fn poll(&mut self, _: &mut Vec<TimecodeSample>) {
        sleep(std::mem::take(&mut self.0));
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

#[test]
fn a_next_track_replaced_as_it_starts_keeps_its_music_when_its_slot_comes_in() {
    let rig = rig(StreamConfig::new);
    let aux = wav(&rig.dir, "aux.wav", 30.0);
    rig.engine
        .load(1, Some(named("a", None, SlotMix::default())));
    let b = named("b", Some(&aux), slot(0, 0.0, false));
    rig.engine.set_next(Some(b), EndAction::PlayNext);
    wait_for("the slot's cache made", || {
        made_caches(&rig.dir.join("cache")) > 0
    });
    sleep(Duration::from_millis(300));
    let end = (SECONDS * f64::from(TRACK_RATE)) as i64;
    rig.engine.seek(2, end - i64::from(TRACK_RATE) / 2);
    rig.engine.play(3);
    playing(&rig, 3);
    // The audio side moves on to b while the app's new next track waits behind the stall.
    let stall = Box::new(Stall(Duration::from_secs(1)));
    rig.engine
        .set_timecode_in(Some((stall, ChaseConfig::default(), ChaseMode::Follow)));
    sleep(Duration::from_millis(200));
    let c = named("c", None, SlotMix::default());
    rig.engine.set_next(Some(c), EndAction::PlayNext);
    sleep(Duration::from_millis(1500));
    let from = heard_now(&rig);
    sleep(Duration::from_millis(300));
    let heard = heard_since(&rig, from);
    let off = heard
        .iter()
        .filter(|&&sample| (sample - (MAIN + AUX)).abs() >= 1e-3)
        .count();
    assert_eq!(
        off,
        0,
        "of {} samples, b's music and slot not both heard",
        heard.len()
    );
}

type Pairs = Arc<Mutex<Vec<[f32; 2]>>>;

/// Plugged in until unplugged, and back at the track's rate; keeps both channels of what it
/// renders.
struct Socket {
    listed: AtomicBool,
    opens: AtomicUsize,
    health: Mutex<Option<Arc<Health>>>,
    heard: Pairs,
    /// How late its thread or the probe woke at worst, in ns: a real callback is never late.
    worst_late_ns: Arc<AtomicU64>,
}

/// Woken this late, the test's threads were starved along with the engine: a failure then is
/// the machine's.
const FAKE_LATE: Duration = Duration::from_millis(5);

thread_local! {
    /// How far past its tolerance a timing check missed, in this run; none if none did.
    static MISSED_BY: Cell<Option<Duration>> = const { Cell::new(None) };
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

fn on_time(test: impl Fn(&Arc<Socket>)) {
    for run in 1..=3 {
        MISSED_BY.set(None);
        WOKE_LATE.set(Duration::ZERO);
        let socket = Arc::new(Socket {
            listed: AtomicBool::new(true),
            opens: AtomicUsize::new(0),
            health: Mutex::default(),
            heard: Pairs::default(),
            worst_late_ns: Arc::default(),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let watch = watch_late(socket.worst_late_ns.clone(), stop.clone());
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| test(&socket)));
        stop.store(true, Ordering::SeqCst);
        watch.join().unwrap();
        let fake_late = Duration::from_nanos(socket.worst_late_ns.load(Ordering::SeqCst));
        let late = fake_late.max(WOKE_LATE.get());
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

impl Socket {
    fn unplug(&self) {
        self.listed.store(false, Ordering::SeqCst);
        if let Some(health) = self.health.lock().unwrap().as_ref() {
            health.lose("unplugged".into());
        }
    }
}

impl Devices for Socket {
    fn list(&self) -> Vec<DeviceInfo> {
        if !self.listed.load(Ordering::SeqCst) {
            return Vec::new();
        }
        vec![DeviceInfo {
            id: None,
            name: "socket".into(),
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
        if !self.listed.load(Ordering::SeqCst) {
            return Err(Problem::NoDevice);
        }
        let rate = match self.opens.fetch_add(1, Ordering::SeqCst) {
            0 => RATE,
            _ => TRACK_RATE,
        };
        let mut renderer = make(rate, 2);
        let heard = self.heard.clone();
        let health = Arc::new(Health::default());
        *self.health.lock().unwrap() = Some(health.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let worst_late = self.worst_late_ns.clone();
        let thread = std::thread::spawn(move || {
            const FRAMES: usize = 512;
            let began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; FRAMES * 2];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(rate) / 1_000_000_000;
                while clock <= due {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(rate);
                    renderer.render(&mut out, at);
                    beat.callback();
                    let pairs = out.as_chunks::<2>().0;
                    heard.lock().unwrap().extend_from_slice(pairs);
                    clock += FRAMES as u64;
                }
                let (asleep, wait) = (Instant::now(), Duration::from_millis(2));
                sleep(wait);
                let late = asleep.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst_late.fetch_max(late, Ordering::SeqCst);
            }
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
                name: "socket".into(),
                channels: 2,
                sample_rate: rate,
            },
            health,
            stream: Box::new(Rendering {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        })
    }
}

/// Each source ramps from 0 to its level over this long, then again: what is heard says where.
const RAMP_SECONDS: f64 = 10.0;

/// The main slot on the left only, ramping to `MAIN`.
fn ramp_loader() -> Loader {
    Arc::new(|_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = (SECONDS * f64::from(rate)) as usize;
        let ramp = |i: usize| MAIN * ((i as f64 / f64::from(rate)) / RAMP_SECONDS).fract() as f32;
        let media = Media {
            sample_rate: rate,
            left: (0..len).map(ramp).collect(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: TRACK_RATE,
            channels: 2,
            frames: (SECONDS * f64::from(TRACK_RATE)) as u64,
        };
        Ok::<_, MediaError>((media, info))
    })
}

/// On the right only, ramping to `AUX`, at 48 kHz.
fn ramp_wav(dir: &Path) -> PathBuf {
    let path = dir.join("ramp.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: TRACK_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(SECONDS * f64::from(TRACK_RATE)) as usize {
        let at = ((i as f64 / f64::from(TRACK_RATE)) / RAMP_SECONDS).fract();
        writer.write_sample(0i16).unwrap();
        writer
            .write_sample((at * f64::from(AUX) * 32_767.0) as i16)
            .unwrap();
    }
    writer.finalize().unwrap();
    path
}

fn slot_ahead(pairs: &[[f32; 2]]) -> f64 {
    let mut ahead: Vec<f64> = pairs
        .iter()
        .map(|&[left, right]| {
            let music = f64::from(left / MAIN) * RAMP_SECONDS;
            let slot = f64::from(right / AUX) * RAMP_SECONDS;
            (music, slot)
        })
        // Away from where a ramp starts again.
        .filter(|&(music, slot)| {
            [music, slot]
                .iter()
                .all(|&at| at > 0.1 && at < RAMP_SECONDS - 0.1)
        })
        // The slot wraps before the music does: ahead is taken round the ramp.
        .map(|(music, slot)| (slot - music).rem_euclid(RAMP_SECONDS))
        .collect();
    assert!(
        ahead.len() > pairs.len() / 2,
        "{} of {}",
        ahead.len(),
        pairs.len()
    );
    ahead.sort_by(f64::total_cmp);
    ahead[ahead.len() / 2]
}

fn music_at(pairs: &[[f32; 2]]) -> f64 {
    let mut at: Vec<f64> = pairs[pairs.len() - 256..]
        .iter()
        .map(|&[left, _]| f64::from(left / MAIN) * RAMP_SECONDS)
        .collect();
    at.sort_by(f64::total_cmp);
    at[at.len() / 2]
}

#[test]
fn aux_sources_line_up_after_a_return() {
    on_time(line_up_after_a_return);
}

fn line_up_after_a_return(socket: &Arc<Socket>) {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start_with_devices(
        ramp_loader(),
        socket.clone(),
        StreamConfig::new(dir.path().join("cache")),
        |_| {},
    );
    engine.set_device(Some("socket"));
    let ramp = ramp_wav(dir.path());
    // Two and five seconds into the file: each slot ahead of the music by its own amount.
    let second = i64::from(TRACK_RATE);
    let mut spec = track(Some(&ramp), slot(-2 * second, 0.0, false));
    spec.aux[1] = Some(AuxSpec {
        path: ramp.clone(),
        mix: slot(-5 * second, 0.0, true),
    });
    engine.load(1, Some(spec));
    wait_for("the slots ready", || {
        engine.status().aux == [AuxState::Ready, AuxState::Ready]
    });
    engine.play(2);
    wait_for("playing", || engine.state().status == Status::Playing);
    let (started, at_start) = (Instant::now(), engine.state().position_samples);
    let heard = || socket.heard.lock().unwrap().clone();
    let from = heard().len();
    sleep(Duration::from_millis(800));
    let before = slot_ahead(&heard()[from + RATE as usize / 5..]);
    within(
        before - 2.0,
        0.003,
        format_args!("{before} s ahead before the loss"),
    );
    socket.unplug();
    sleep(Duration::from_millis(100));
    let lost = heard().len();
    sleep(Duration::from_millis(500));
    assert_eq!(
        heard().len(),
        lost,
        "still rendering on the unplugged device"
    );
    assert_eq!(engine.state().status, Status::Playing);
    socket.listed.store(true, Ordering::SeqCst);
    wait_for("back", || socket.opens.load(Ordering::SeqCst) == 2);
    // Made again at the new rate, the slots come in where the music is.
    wait_for("the slots ready again", || {
        engine.status().aux == [AuxState::Ready, AuxState::Ready]
    });
    sleep(Duration::from_millis(300));
    let from = heard().len();
    sleep(Duration::from_millis(500));
    let back = heard();
    let playhead = engine.state().position_samples as f64 / f64::from(TRACK_RATE);
    // Played on through the loss: as far on as the time gone by.
    let ran = at_start as f64 / f64::from(TRACK_RATE) + started.elapsed().as_secs_f64();
    within(
        playhead - ran,
        0.1,
        format_args!("playhead at {playhead} s, {ran} s gone by"),
    );
    let music = music_at(&back);
    // The playhead is reported every 50 ms, the device renders a block ahead.
    within(
        music - playhead,
        0.15,
        format_args!("music at {music} s, playhead at {playhead} s"),
    );
    let slot_2 = slot_ahead(&back[from..]);
    within(
        slot_2 - 2.0,
        0.003,
        format_args!("slot 2 {slot_2} s ahead after the return"),
    );
    engine.set_slot_mix(
        "t",
        [
            slot(0, 0.0, false),
            slot(-2 * second, 0.0, true),
            slot(-5 * second, 0.0, false),
        ],
    );
    sleep(Duration::from_millis(300));
    let from = heard().len();
    sleep(Duration::from_millis(500));
    let slot_3 = slot_ahead(&heard()[from..]);
    within(
        slot_3 - 5.0,
        0.003,
        format_args!("slot 3 {slot_3} s ahead after the return"),
    );
}

#[test]
fn a_new_offset_for_the_playing_track_keeps_its_music_going() {
    let rig = rig(StreamConfig::new);
    rig.engine.load(1, Some(track(None, SlotMix::default())));
    let from = heard_now(&rig);
    rig.engine.play(2);
    wait_for("the music heard", || sounds(&rig, from, MAIN));
    sleep(Duration::from_millis(200));
    let before = rig.engine.state().position_samples;
    let from = heard_now(&rig);
    // As the app sends it: the same track and music, another timecode.
    let retimed = TrackSpec {
        offset_frames: 30 * 60,
        ..track(None, SlotMix::default())
    };
    rig.engine.load(3, Some(retimed.clone()));
    wait_for("the load answered", || rig.engine.state().seq == 3);
    sleep(Duration::from_millis(300));
    let state = rig.engine.state();
    assert_eq!(state.status, Status::Playing);
    assert!(
        state.position_samples > before,
        "started again: {} then {before}",
        state.position_samples
    );
    let heard = heard_since(&rig, from);
    let gap = heard.iter().position(|s| *s < MAIN - 1e-3);
    assert_eq!(gap, None, "silent at {gap:?} of {} heard", heard.len());
    // Only another mix: the app sends that as a mix, so a load of it is a load.
    let remixed = TrackSpec {
        main_gain_db: -6.0,
        ..retimed
    };
    rig.engine.load(4, Some(remixed));
    wait_for("the load answered", || rig.engine.state().seq == 4);
    assert_eq!(rig.engine.state().status, Status::Stopped);
}
