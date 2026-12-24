//! Tracks over the memory limit play from a cache the engine makes on disk.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use cuebo_engine::{
    AuxSpec, EndAction, Engine, EngineEvent, Loader, LoopRange, MediaError, MediaProblem,
    MediaReason, Preparing, Problem, SlotMix, Status, StreamConfig, TrackSpec, TransportState,
};
use timecode::FrameRate;

type Events = Arc<Mutex<Vec<EngineEvent>>>;

/// Anything over a second plays from the cache.
fn config(cache: &Path) -> StreamConfig {
    StreamConfig {
        in_memory_max_seconds: 1.0,
        ..StreamConfig::new(cache.to_path_buf())
    }
}

fn start(config: StreamConfig) -> (Engine, Events) {
    let events: Events = Arc::default();
    let sink = events.clone();
    let engine = Engine::start_with_devices(
        Arc::new(cuebo_engine::load_media),
        cuebo_engine::system_devices(),
        config,
        move |event| sink.lock().unwrap().push(event),
    );
    (engine, events)
}

fn wav(dir: &Path, name: &str, seconds: f64) -> PathBuf {
    let path = dir.join(name);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(seconds * 48_000.0) as usize * 2 {
        writer.write_sample((i % 20_000) as i16).unwrap();
    }
    writer.finalize().unwrap();
    path
}

fn spec(id: &str, media: &Path, seconds: f64) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(media.to_path_buf()),
        sample_rate: 48_000,
        frames: (seconds * 48_000.0) as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F30,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < until, "waited too long: {what}");
        sleep(Duration::from_millis(2));
    }
}

fn playing_past(engine: &Engine, seq: u64, samples: i64) -> TransportState {
    wait_for("playing", || {
        let state = engine.state();
        state.seq == seq && state.status == Status::Playing && state.position_samples > samples
    });
    engine.state()
}

fn preparing(events: &Events) -> Vec<Preparing> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            EngineEvent::Status(status) => status.preparing.clone(),
            EngineEvent::Transport(_) => None,
        })
        .collect()
}

fn caches(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".pcm"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_long_track_is_cached_once_and_plays_from_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 3.0);
    let short = wav(dir.path(), "short.wav", 0.5);
    let (engine, events) = start(config(&cache));
    engine.load(1, Some(spec("a", &long, 3.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    let made = preparing(&events);
    assert!(!made.is_empty());
    assert!(made.iter().all(|p| p.track_id == "a"), "{made:?}");
    assert!(
        made.windows(2).all(|w| w[0].progress <= w[1].progress),
        "{made:?}"
    );
    assert_eq!(engine.status().preparing, None);
    assert_eq!(caches(&cache).len(), 1);
    sleep(Duration::from_millis(300));
    assert_eq!(engine.status().underruns, 0);

    // Played again later: the cache is opened, not made again.
    engine.load(3, Some(spec("b", &short, 0.5)));
    engine.play(4);
    playing_past(&engine, 4, 0);
    engine.load(5, Some(spec("a", &long, 3.0)));
    engine.play(6);
    playing_past(&engine, 6, 4_800);
    assert_eq!(preparing(&events).len(), made.len());
    assert_eq!(caches(&cache).len(), 1);
}

#[test]
fn a_changed_long_file_gets_a_cache_of_its_own_when_loaded_again() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 3.0);
    let (engine, _) = start(config(&cache));
    engine.load(1, Some(spec("a", &long, 3.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    wav(dir.path(), "long.wav", 2.0);
    engine.load(3, Some(spec("a", &long, 2.0)));
    engine.play(4);
    playing_past(&engine, 4, 0);
    assert_eq!(caches(&cache).len(), 2);
}

#[test]
fn a_short_track_makes_no_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 0.8);
    let (engine, events) = start(config(&cache));
    engine.load(1, Some(spec("a", &short, 0.8)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    assert!(preparing(&events).is_empty());
    assert!(caches(&cache).is_empty());
}

#[test]
fn making_a_cache_removes_old_ones_over_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    for n in 1..=2u8 {
        let path = cache.join(format!("{n:016x}.pcm"));
        std::fs::write(&path, [0u8; 600]).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
    }
    let long = wav(dir.path(), "long.wav", 2.0);
    let (engine, _) = start(StreamConfig {
        cache_cap_bytes: 1,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 2.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    // The new cache stays: its track holds it.
    let left = caches(&cache);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(!left[0].starts_with("000000000000000"), "{left:?}");
}

#[test]
fn a_long_next_track_is_prepared_under_its_own_id() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 0.5);
    let long = wav(dir.path(), "long.wav", 2.0);
    let (engine, events) = start(config(&cache));
    engine.load(1, Some(spec("a", &short, 0.5)));
    engine.set_next(Some(spec("b", &long, 2.0)), EndAction::PlayNext);
    engine.play(2);
    wait_for("the switch to b", || {
        engine.state().track_id.as_deref() == Some("b") && engine.state().position_samples > 4_800
    });
    let made = preparing(&events);
    assert!(!made.is_empty());
    assert!(made.iter().all(|p| p.track_id == "b"), "{made:?}");
    assert_eq!(caches(&cache).len(), 1);
    assert_eq!(engine.status().underruns, 0);
}

#[test]
fn a_long_track_goes_on_to_another_long_one_without_a_miss() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let first = wav(dir.path(), "first.wav", 3.0);
    let second = wav(dir.path(), "second.wav", 2.0);
    let (engine, _) = start(config(&cache));
    engine.load(1, Some(spec("a", &first, 3.0)));
    engine.set_next(Some(spec("b", &second, 2.0)), EndAction::PlayNext);
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    wait_for("both caches", || caches(&cache).len() == 2);
    wait_for("the switch to b", || {
        engine.state().track_id.as_deref() == Some("b") && engine.state().position_samples > 24_000
    });
    assert_eq!(engine.status().underruns, 0);
}

#[test]
fn the_same_long_file_as_next_has_its_head_ready() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 2.0);
    let (engine, events) = start(StreamConfig {
        behind_seconds: 0.2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 2.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("again", &long, 2.0)), EndAction::PlayNext);
    wait_for("the switch", || {
        engine.state().track_id.as_deref() == Some("again")
            && engine.state().position_samples > 9_600
    });
    assert_eq!(engine.status().underruns, 0);
    // Made once, for both.
    assert!(preparing(&events).iter().all(|p| p.track_id == "a"));
}

/// Small blocks and slots for about nine seconds, so the blocks of a far place are not kept.
fn small_blocks(cache: &Path) -> StreamConfig {
    StreamConfig {
        block_frames: 4_096,
        ahead_seconds_while_caching: 6.0,
        ..config(cache)
    }
}

/// A read of a block of the cache this slow: the disk was too busy for a seek to wait it out,
/// as an SSD to itself reads one in well under a millisecond.
const SLOW_READ: Duration = Duration::from_millis(50);

/// Reads blocks of the cache files in `cache` over and over until `stop`: the slowest read.
fn watch_reads(cache: PathBuf, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<Duration> {
    std::thread::spawn(move || {
        let mut slowest = Duration::ZERO;
        let mut block = vec![0; 32 * 1024];
        let mut at = 1u64;
        while !stop.load(Ordering::SeqCst) {
            for path in std::fs::read_dir(&cache).into_iter().flatten().flatten() {
                let Ok(mut file) = std::fs::File::open(path.path()) else {
                    continue;
                };
                let len = file.metadata().map_or(0, |meta| meta.len());
                if len <= block.len() as u64 {
                    continue;
                }
                at = at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let offset = (at >> 33) % (len - block.len() as u64);
                let began = Instant::now();
                if file.seek(SeekFrom::Start(offset)).is_ok() && file.read_exact(&mut block).is_ok()
                {
                    slowest = slowest.max(began.elapsed());
                }
            }
            sleep(Duration::from_millis(5));
        }
        slowest
    })
}

/// The underruns of three seeks far into the cache, and the slowest read of it meanwhile.
fn seeks_far_into_the_cache() -> (u64, Duration) {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 30.0);
    let (engine, _) = start(small_blocks(&cache));
    let stop = Arc::new(AtomicBool::new(false));
    let reads = watch_reads(cache.clone(), stop.clone());
    engine.load(1, Some(spec("a", &long, 30.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    for (seq, seconds) in [(3, 25.0), (4, 12.0), (5, 18.5)] {
        let target = (seconds * 48_000.0) as i64;
        engine.seek(seq, target);
        playing_past(&engine, seq, target);
        sleep(Duration::from_millis(100));
    }
    stop.store(true, Ordering::SeqCst);
    (engine.status().underruns, reads.join().unwrap())
}

#[test]
fn a_seek_waits_for_the_blocks_it_lands_on() {
    for run in 1..=3 {
        let (underruns, slowest) = seeks_far_into_the_cache();
        if underruns == 0 {
            return;
        }
        assert!(
            slowest >= SLOW_READ,
            "{underruns} underruns, the cache read in {slowest:?} at worst"
        );
        eprintln!("run {run}: {underruns} underruns, a read of the cache took {slowest:?}");
    }
    // Past libtest's capture, which shows only what failing tests print.
    let _ = writeln!(
        std::io::stderr(),
        "a_seek_waits_for_the_blocks_it_lands_on not checked: the disk was slow in every run"
    );
}

#[test]
fn a_loop_back_to_a_far_a_finds_its_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 30.0);
    let (engine, _) = start(small_blocks(&cache));
    engine.load(1, Some(spec("a", &long, 30.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    engine.seek(3, 25 * 48_000);
    playing_past(&engine, 3, 25 * 48_000);
    // A's blocks, read at the start, made room for those around the seek.
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        sample_rate: 48_000,
        start_sample: 48_000,
        end_sample: 26 * 48_000,
    }));
    wait_for("the jump back to A", || {
        let state = engine.state();
        (48_000..2 * 48_000).contains(&state.position_samples)
    });
    sleep(Duration::from_millis(200));
    assert_eq!(engine.status().underruns, 0);
}

#[test]
fn the_same_long_file_loaded_again_starts_with_its_head() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 30.0);
    let (engine, _) = start(small_blocks(&cache));
    engine.load(1, Some(spec("a", &long, 30.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    engine.seek(3, 22 * 48_000);
    playing_past(&engine, 3, 22 * 48_000);
    sleep(Duration::from_millis(100));
    engine.load(4, Some(spec("second cue", &long, 30.0)));
    engine.play(5);
    playing_past(&engine, 5, 4_800);
    assert_eq!(engine.status().underruns, 0);
}

#[test]
fn the_same_long_file_loaded_again_without_a_loop_reads_past_the_old_b() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 6.0);
    let (engine, _) = start(StreamConfig {
        block_frames: 4_096,
        ahead_seconds: 0.5,
        ahead_seconds_while_caching: 0.5,
        behind_seconds: 0.2,
        ..config(&cache)
    });
    // On a block's start: with the old loop, nothing from B on is read before B is reached.
    let b = 36 * 4_096;
    engine.load(1, Some(spec("a", &long, 6.0)));
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        sample_rate: 48_000,
        start_sample: 48_000,
        end_sample: b,
    }));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    engine.load(3, Some(spec("b", &long, 6.0)));
    engine.play(4);
    playing_past(&engine, 4, b as i64 + 24_000);
    assert_eq!(engine.status().underruns, 0);
}

/// A mono 8 kHz WAV whose header claims `seconds`, with one second of data behind it.
fn claimed(dir: &Path, seconds: u32) -> PathBuf {
    let path = dir.join("claimed.wav");
    let data = seconds * 8_000 * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&8_000u32.to_le_bytes());
    bytes.extend_from_slice(&16_000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    bytes.extend(std::iter::repeat_n(0u8, 16_000));
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_track_over_four_hours_is_refused_with_the_limit() {
    assert_eq!(cuebo_engine::MAX_TRACK_SECONDS, 14_400);
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = claimed(dir.path(), 4 * 3600 + 60);
    let (engine, _) = start(StreamConfig::new(cache.clone()));
    let mut too_long = spec("a", &path, 4.0 * 3600.0 + 60.0);
    too_long.sample_rate = 8_000;
    too_long.frames = (4 * 3600 + 60) * 8_000;
    engine.load(1, Some(too_long));
    wait_for("the refusal", || engine.status().problem.is_some());
    assert_eq!(
        engine.status().problem,
        Some(Problem::Media(MediaProblem {
            message: "longer than 4 hours".into(),
            reason: Some(MediaReason::TooLong),
            limit_seconds: Some(14_400),
        }))
    );
    assert!(caches(&cache).is_empty());
}

#[test]
fn a_track_over_four_hours_removes_no_other_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let old = cache.join("00000000000000aa.pcm");
    std::fs::write(&old, vec![0u8; 600_000]).unwrap();
    let path = claimed(dir.path(), 4 * 3600 + 60);
    let (engine, _) = start(StreamConfig {
        cache_cap_bytes: 1_000_000,
        ..StreamConfig::new(cache.clone())
    });
    let mut too_long = spec("a", &path, 4.0 * 3600.0 + 60.0);
    too_long.sample_rate = 8_000;
    too_long.frames = (4 * 3600 + 60) * 8_000;
    engine.load(1, Some(too_long));
    wait_for("the refusal", || engine.status().problem.is_some());
    let left: Vec<_> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    // Nor a temp file of its own.
    assert_eq!(left, vec![old]);
}

#[test]
fn a_cache_made_while_music_plays_is_written_slower() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let playing = wav(dir.path(), "playing.wav", 4.0);
    let next = wav(dir.path(), "next.wav", 2.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 1_000_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &playing, 4.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    let made_first = preparing(&events).len();
    let started = Instant::now();
    engine.set_next(Some(spec("b", &next, 2.0)), EndAction::PlayNext);
    wait_for("b's cache", || {
        preparing(&events).len() > made_first
            && engine.status().preparing.is_none()
            && caches(&cache).len() == 2
    });
    // Two seconds at 48 kHz are 768_000 bytes: most of a second at 1 MB/s.
    assert!(
        started.elapsed() >= Duration::from_millis(600),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn seeks_one_after_another_end_where_the_last_one_asked() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 30.0);
    let (engine, _) = start(small_blocks(&cache));
    engine.load(1, Some(spec("a", &long, 30.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    let started = Instant::now();
    let mut seq = 2;
    for i in 0..60u64 {
        seq += 1;
        engine.seek(seq, ((i * 7_919) % 28 * 48_000 + i * 1_000) as i64);
    }
    seq += 1;
    engine.seek(seq, 27 * 48_000);
    let state = playing_past(&engine, seq, 27 * 48_000);
    // Each seek waits for its own blocks, a few ms from a disk that has them.
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(state.position_samples < 28 * 48_000);
    sleep(Duration::from_millis(100));
    assert_eq!(engine.status().underruns, 0);
}

#[test]
fn a_seek_a_newer_one_replaced_is_never_played() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 6.0);
    let (engine, _) = start(StreamConfig {
        block_frames: 4_096,
        ahead_seconds: 0.5,
        ahead_seconds_while_caching: 0.5,
        behind_seconds: 0.2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 6.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    // Blocks 0 to 23 still read.
    let file = cache.join(&caches(&cache)[0]);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(4_096 + 24 * 4_096 * 8)
        .unwrap();
    engine.seek(3, 4 * 48_000);
    // Block 24 never reads, so this one waits its full quarter second: long enough for the
    // audio side to play the unreadable seek before, had it been sent.
    engine.seek(4, 23 * 4_096);
    engine.pause(5);
    wait_for("paused", || {
        let state = engine.state();
        state.seq == 5 && state.status == Status::Paused
    });
    sleep(Duration::from_millis(100));
    assert_eq!(engine.status().underruns, 0);
}

/// Before a release: 95 minutes at 8 kHz mono, its cache made at the engine's rate.
#[test]
#[ignore]
fn ninety_five_minutes_seek_and_loop_near_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = dir.path().join("long.wav");
    let spec_wav = hound::WavSpec {
        channels: 1,
        sample_rate: 8_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let minutes = 95;
    let frames = minutes * 60 * 8_000;
    let mut writer = hound::WavWriter::create(&path, spec_wav).unwrap();
    for i in 0..frames {
        writer.write_sample((i % 20_000) as i16).unwrap();
    }
    writer.finalize().unwrap();
    let (engine, _) = start(StreamConfig::new(cache.clone()));
    let mut track = spec("long", &path, 0.0);
    track.sample_rate = 8_000;
    track.frames = frames as u64;
    engine.load(1, Some(track));
    engine.play(2);
    let minute = |m: f64| (m * 60.0 * 8_000.0) as i64;
    let until = Instant::now() + Duration::from_secs(600);
    while engine.state().status != Status::Playing {
        assert!(Instant::now() < until, "the cache took too long");
        sleep(Duration::from_millis(50));
    }
    engine.seek(3, minute(94.0));
    playing_past(&engine, 3, minute(94.0));
    engine.set_loop(Some(LoopRange {
        track_id: "long".into(),
        sample_rate: 8_000,
        start_sample: minute(93.0) as u64,
        end_sample: minute(93.5) as u64,
    }));
    engine.seek(4, minute(93.45));
    playing_past(&engine, 4, minute(93.45));
    wait_for("the jump back to A", || {
        (minute(93.0)..minute(93.1)).contains(&engine.state().position_samples)
    });
    sleep(Duration::from_millis(200));
    assert_eq!(engine.status().underruns, 0);
    assert_eq!(caches(&cache).len(), 1);
}

fn age(path: &Path) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
}

// Not "load, then set next": the load's first trim runs on its own thread before the next
// track is known, and a load clears the next track, so the next one cannot be set first.
#[test]
fn a_next_tracks_cache_stays_while_a_cache_for_its_aux_slot_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 0.5);
    let (b, c) = (wav(dir.path(), "b.wav", 2.0), wav(dir.path(), "c.wav", 2.0));
    {
        let (engine, _) = start(config(&cache));
        engine.load(1, Some(spec("b", &b, 2.0)));
        engine.play(2);
        playing_past(&engine, 2, 0);
    }
    let made = caches(&cache);
    assert_eq!(made.len(), 1);
    let b_cache = cache.join(&made[0]);
    age(&b_cache);
    let one = std::fs::metadata(&b_cache).unwrap().len();
    let (engine, _) = start(StreamConfig {
        cache_cap_bytes: one + one / 2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("s", &short, 0.5)));
    wait_for("the short track", || {
        engine.state().track_id.as_deref() == Some("s")
    });
    let mut next = spec("b", &b, 2.0);
    next.aux[0] = Some(AuxSpec {
        path: c,
        mix: SlotMix::default(),
    });
    engine.set_next(Some(next), EndAction::PlayNext);
    wait_for("the aux cache", || {
        caches(&cache).iter().any(|name| *name != made[0])
    });
    assert!(caches(&cache).contains(&made[0]), "{:?}", caches(&cache));
}

#[test]
fn a_next_track_given_with_the_load_keeps_its_cache_through_the_loads_first_trim() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let (a, b) = (wav(dir.path(), "a.wav", 2.0), wav(dir.path(), "b.wav", 2.0));
    {
        let (engine, _) = start(config(&cache));
        engine.load(1, Some(spec("b", &b, 2.0)));
        engine.play(2);
        playing_past(&engine, 2, 0);
    }
    let made = caches(&cache);
    assert_eq!(made.len(), 1);
    let b_cache = cache.join(&made[0]);
    age(&b_cache);
    let one = std::fs::metadata(&b_cache).unwrap().len();
    let (engine, _) = start(StreamConfig {
        cache_cap_bytes: one + one / 2,
        ..config(&cache)
    });
    // A has no cache, so its load makes room at once; B, the oldest, is wanted next.
    // Not caught here: B wanted only just after A's loader starts, a race of microseconds.
    engine.load_with_next(
        1,
        Some(spec("a", &a, 2.0)),
        Some((spec("b", &b, 2.0), EndAction::PlayNext)),
    );
    wait_for("the cache of a", || {
        caches(&cache).iter().any(|name| *name != made[0])
    });
    assert!(caches(&cache).contains(&made[0]), "{:?}", caches(&cache));
}

#[test]
fn a_track_left_while_its_cache_is_made_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 1.0);
    let long = wav(dir.path(), "long.wav", 4.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("s", &short, 1.0)));
    engine.play(2);
    // Writes keep to their rate only while something plays: before, the whole cache can be
    // made within milliseconds, and a cache made is kept.
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("long", &long, 4.0)), EndAction::PlayNext);
    wait_for("the cache being made", || {
        preparing(&events).iter().any(|p| p.track_id == "long")
    });
    let other = wav(dir.path(), "other.wav", 0.5);
    engine.load(3, Some(spec("other", &other, 0.5)));
    // As the app does after every load.
    engine.set_next(None, EndAction::Stop);
    engine.play(4);
    playing_past(&engine, 4, 0);
    let temps = || {
        std::fs::read_dir(&cache)
            .map(|entries| {
                entries
                    .filter(|e| {
                        e.as_ref()
                            .unwrap()
                            .file_name()
                            .to_string_lossy()
                            .ends_with(".tmp")
                    })
                    .count()
            })
            .unwrap_or(0)
    };
    wait_for("the temp file gone", || temps() == 0);
    wait_for("nothing preparing", || engine.status().preparing.is_none());
    assert_eq!(caches(&cache), Vec::<String>::new());
}

fn transports(events: &Events) -> Vec<TransportState> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            EngineEvent::Transport(state) => Some(state.clone()),
            EngineEvent::Status(_) => None,
        })
        .collect()
}

fn progress_of(made: &[Preparing], id: &str) -> Vec<f32> {
    made.iter()
        .filter(|p| p.track_id == id)
        .map(|p| p.progress)
        .collect()
}

#[test]
fn loading_the_next_track_while_its_cache_is_made_goes_on_from_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let playing = wav(dir.path(), "playing.wav", 10.0);
    let next = wav(dir.path(), "next.wav", 4.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &playing, 10.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("x", &next, 4.0)), EndAction::PlayNext);
    wait_for("x a fifth made", || {
        progress_of(&preparing(&events), "x")
            .iter()
            .any(|&p| p >= 0.2)
    });
    let before = preparing(&events).len();
    let reached = progress_of(&preparing(&events), "x")
        .into_iter()
        .fold(0.0, f32::max);
    engine.load(3, Some(spec("x", &next, 4.0)));
    wait_for("x's cache", || {
        engine.status().preparing.is_none() && caches(&cache).len() == 2
    });
    let after = progress_of(&preparing(&events)[before..], "x");
    assert!(
        after.iter().all(|&p| p >= reached - 0.011),
        "{reached} then {after:?}"
    );
}

#[test]
fn loading_the_next_track_with_its_own_next_goes_on_with_its_cache_from_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let playing = wav(dir.path(), "playing.wav", 10.0);
    let next = wav(dir.path(), "next.wav", 4.0);
    let after_next = wav(dir.path(), "after.wav", 0.5);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &playing, 10.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("x", &next, 4.0)), EndAction::PlayNext);
    wait_for("x a fifth made", || {
        progress_of(&preparing(&events), "x")
            .iter()
            .any(|&p| p >= 0.2)
    });
    let before = preparing(&events).len();
    let reached = progress_of(&preparing(&events), "x")
        .into_iter()
        .fold(0.0, f32::max);
    engine.load_with_next(
        3,
        Some(spec("x", &next, 4.0)),
        Some((spec("y", &after_next, 0.5), EndAction::PlayNext)),
    );
    wait_for("x's cache", || {
        engine.status().preparing.is_none() && caches(&cache).len() == 2
    });
    let after = progress_of(&preparing(&events)[before..], "x");
    assert!(
        after.iter().all(|&p| p >= reached - 0.011),
        "{reached} then {after:?}"
    );
}

#[test]
fn a_play_next_waiting_for_the_cache_is_told_and_a_pause_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 1.0);
    // Long enough that its cache, made at full speed once nothing plays, takes a while.
    let long = wav(dir.path(), "long.wav", 60.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 100_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &short, 1.0)));
    engine.play(2);
    // Writes keep to their rate only while something plays: before, b's cache can be made
    // within milliseconds, and the switch then has nothing to wait for.
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("b", &long, 60.0)), EndAction::PlayNext);
    wait_for("the switch to b, waiting", || {
        transports(&events).iter().any(|state| {
            state.track_id.as_deref() == Some("b")
                && state.status == Status::Stopped
                && state.play_pending
        })
    });
    engine.pause(3);
    wait_for("the wait ended", || {
        let state = engine.state();
        state.seq == 3 && !state.play_pending
    });
    wait_for("b's cache", || engine.status().preparing.is_none());
    sleep(Duration::from_millis(200));
    assert_ne!(engine.state().status, Status::Playing);
}

#[test]
fn a_play_waiting_for_its_music_is_told_until_it_plays() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 0.5);
    // Held back until the wait is seen: a fast machine could otherwise load before the Play.
    let open = Arc::new(AtomicBool::new(false));
    let loader: Loader = {
        let open = open.clone();
        Arc::new(
            move |path: &Path, ltc: &[u16], rate: u32, cancel: &AtomicBool| {
                while !open.load(Ordering::SeqCst) {
                    if cancel.load(Ordering::SeqCst) {
                        return Err(MediaError::Cancelled);
                    }
                    sleep(Duration::from_millis(2));
                }
                cuebo_engine::load_media(path, ltc, rate, cancel)
            },
        )
    };
    let events: Events = Arc::default();
    let sink = events.clone();
    let engine = Engine::start_with_devices(
        loader,
        cuebo_engine::system_devices(),
        config(&cache),
        move |event| sink.lock().unwrap().push(event),
    );
    engine.load(1, Some(spec("a", &short, 0.5)));
    engine.play(2);
    wait_for("the wait told", || {
        transports(&events).iter().any(|state| state.play_pending)
    });
    open.store(true, Ordering::SeqCst);
    playing_past(&engine, 2, 0);
    assert!(!engine.state().play_pending);
}

#[test]
fn room_for_a_new_cache_is_made_before_it_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let old = cache.join("00000000000000aa.pcm");
    std::fs::write(&old, vec![0u8; 600_000]).unwrap();
    age(&old);
    let long = wav(dir.path(), "long.wav", 2.0);
    let seen: Arc<Mutex<Vec<bool>>> = Arc::default();
    let engine = {
        let (seen, old) = (seen.clone(), old.clone());
        Engine::start_with_devices(
            Arc::new(cuebo_engine::load_media),
            cuebo_engine::system_devices(),
            StreamConfig {
                cache_cap_bytes: 1_000_000,
                write_bytes_per_second: 400_000,
                ..config(&cache)
            },
            move |event| {
                if let EngineEvent::Status(status) = event {
                    if status.preparing.is_some() {
                        seen.lock().unwrap().push(old.exists());
                    }
                }
            },
        )
    };
    engine.load(1, Some(spec("a", &long, 2.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|&there| !there), "{seen:?}");
}

#[cfg(unix)]
#[test]
fn a_cache_file_that_will_not_go_is_told_but_play_goes_on() {
    use cuebo_engine::Problem;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("00000000000000aa.pcm"), [0u8; 100]).unwrap();
    let mode = |mode| std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(mode));
    let short = wav(dir.path(), "short.wav", 0.8);
    let (engine, _) = start(config(&cache));
    mode(0o555).unwrap();
    if std::fs::write(cache.join("x"), b"").is_ok() {
        mode(0o755).unwrap();
        eprintln!("skipped: run as root, the folder could not be locked");
        return;
    }
    let cleared = engine.clear_cache();
    mode(0o755).unwrap();
    assert!(cleared.is_err());
    wait_for("the problem told", || {
        matches!(engine.status().problem, Some(Problem::Cache(_)))
    });
    engine.load(1, Some(spec("a", &short, 0.8)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    assert!(matches!(engine.status().problem, Some(Problem::Cache(_))));
    assert_eq!(engine.clear_cache().unwrap(), 100);
    wait_for("the problem gone", || engine.status().problem.is_none());
}

#[cfg(unix)]
#[test]
fn a_cache_that_stops_reading_is_told_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 6.0);
    let (engine, _) = start(StreamConfig {
        block_frames: 4_096,
        ahead_seconds: 0.5,
        ahead_seconds_while_caching: 0.5,
        behind_seconds: 0.2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 6.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    let file = cache.join(&caches(&cache)[0]);
    // Cut outside Cuebo: the blocks past a second are gone.
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(4_096 + 48_000 * 8)
        .unwrap();
    wait_for("the problem told", || {
        matches!(
            engine.status().problem,
            Some(Problem::Media(MediaProblem { message, reason: Some(MediaReason::CacheRead), .. }))
                if message.starts_with("the cache could not be read: ")
        )
    });
    assert!(engine.status().underruns > 0);
}

/// The one-second `tone.flac` with its length cleared, as a stream may write it.
fn without_length(dir: &Path) -> PathBuf {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/audio/tone.flac");
    let mut bytes = std::fs::read(fixture).unwrap();
    // STREAMINFO: the low 36 bits of its bytes 10 to 17 are the total samples.
    assert_eq!(&bytes[..4], b"fLaC");
    bytes[8 + 13] &= 0xf0;
    bytes[8 + 14..8 + 18].fill(0);
    let path = dir.join("no length.flac");
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_file_without_its_length_over_the_memory_limit_is_refused_clearly() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = without_length(dir.path());
    let (engine, _) = start(StreamConfig {
        in_memory_max_seconds: 0.5,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &path, 1.0)));
    wait_for("the refusal", || engine.status().problem.is_some());
    assert_eq!(
        engine.status().problem,
        Some(Problem::Media(MediaProblem {
            message: "the file does not give its length and is longer than 1 second: \
                      save it again as FLAC"
                .into(),
            reason: Some(MediaReason::NoLength),
            limit_seconds: Some(1),
        }))
    );
    assert!(caches(&cache).is_empty());

    // Under the limit it plays from memory, as before.
    let (engine, _) = start(config(&cache));
    engine.load(1, Some(spec("a", &path, 1.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    assert_eq!(engine.status().problem, None);
}

#[test]
fn a_file_without_its_length_the_memory_loader_refuses_names_the_remedy() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = without_length(dir.path());
    let engine = Engine::start_with_devices(
        Arc::new(|_: &Path, _: &[u16], _, _: &_| {
            Err(cuebo_engine::MediaError::TooLong {
                limit_seconds: 5_400,
            })
        }),
        cuebo_engine::system_devices(),
        config(&cache),
        |_| {},
    );
    engine.load(1, Some(spec("a", &path, 1.0)));
    wait_for("the refusal", || engine.status().problem.is_some());
    let Some(Problem::Media(problem)) = engine.status().problem else {
        panic!("{:?}", engine.status().problem);
    };
    assert_eq!(
        (problem.reason, problem.limit_seconds),
        (Some(MediaReason::NoLength), Some(1))
    );
}

#[cfg(unix)]
#[test]
fn a_cache_that_reads_again_plays_again() {
    use cuebo_engine::Problem;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 6.0);
    let (engine, _) = start(StreamConfig {
        block_frames: 4_096,
        ahead_seconds: 0.5,
        ahead_seconds_while_caching: 0.5,
        behind_seconds: 0.2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 6.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    let file = cache.join(&caches(&cache)[0]);
    let whole = std::fs::read(&file).unwrap();
    let open = || std::fs::File::options().write(true).open(&file).unwrap();
    open().set_len(4_096 + 48_000 * 8).unwrap();
    let unreadable = || matches!(engine.status().problem, Some(Problem::Media(_)));
    wait_for("the problem told", unreadable);
    // The disk is back.
    std::fs::write(&file, &whole).unwrap();
    wait_for("the problem gone", || engine.status().problem.is_none());
    engine.load(3, Some(spec("a again", &long, 6.0)));
    engine.play(4);
    playing_past(&engine, 4, 4_800);
    sleep(Duration::from_millis(1_500));
    assert_eq!(engine.status().problem, None);
}

#[test]
fn a_burst_of_seeks_where_the_cache_will_not_read_waits_once() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 6.0);
    let (engine, _) = start(StreamConfig {
        block_frames: 4_096,
        ahead_seconds: 0.5,
        ahead_seconds_while_caching: 0.5,
        behind_seconds: 0.2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 6.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    let file = cache.join(&caches(&cache)[0]);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(4_096 + 48_000 * 8)
        .unwrap();
    let started = Instant::now();
    for seq in 3..11u64 {
        engine.seek(seq, (seq as i64) * 24_000);
    }
    engine.seek(11, 24_000);
    playing_past(&engine, 11, 24_000);
    // Each of the eight would wait a quarter second for blocks that never come.
    assert!(
        started.elapsed() < Duration::from_millis(1_000),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_next_tracks_problem_like_the_last_tracks_fault_stays_told() {
    next_tracks_problem_stays_told(Duration::ZERO);
}

/// Its decode runs at low priority: starved, its problem is told after the switch.
#[test]
fn a_next_tracks_problem_told_after_the_switch_stays_told() {
    next_tracks_problem_stays_told(Duration::from_millis(800));
}

fn next_tracks_problem_stays_told(late: Duration) {
    use cuebo_engine::{CacheFault, MediaError};
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 20.0);
    let short = wav(dir.path(), "b.wav", 0.5);
    // A second cache on the same failing disk would fail with the same words.
    let told: Arc<Mutex<String>> = Arc::default();
    let engine = {
        let told = told.clone();
        Engine::start_with_devices(
            Arc::new(move |path: &Path, ltc: &[u16], rate, cancel: &_| {
                if path.ends_with("b.wav") {
                    sleep(late);
                    let words = told.lock().unwrap().clone();
                    return Err(MediaError::Cache(CacheFault::Read, words));
                }
                cuebo_engine::load_media(path, ltc, rate, cancel)
            }),
            cuebo_engine::system_devices(),
            StreamConfig {
                block_frames: 4_096,
                ahead_seconds: 0.5,
                ahead_seconds_while_caching: 0.5,
                behind_seconds: 0.2,
                ..config(&cache)
            },
            |_| {},
        )
    };
    engine.load(1, Some(spec("a", &long, 20.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    let file = cache.join(&caches(&cache)[0]);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(4_096 + 48_000 * 8)
        .unwrap();
    // Still, so that the same blocks fail again and again.
    engine.pause(3);
    engine.seek(4, 10 * 48_000);
    wait_for("the fault told", || {
        matches!(engine.status().problem, Some(Problem::Media(_)))
    });
    let Some(Problem::Media(fault)) = engine.status().problem else {
        unreachable!()
    };
    *told.lock().unwrap() = fault.message.clone();
    engine.set_next(Some(spec("b", &short, 0.5)), EndAction::PlayNext);
    sleep(Duration::from_millis(100));
    engine.seek(5, 19 * 48_000 + 36_000);
    engine.play(6);
    wait_for("the next track", || {
        engine.state().track_id.as_deref() == Some("b")
    });
    let shown = Instant::now();
    while engine.status().problem != Some(Problem::Media(fault.clone())) {
        assert!(
            shown.elapsed() < Duration::from_secs(5),
            "not told {:?} after the switch: {:?}",
            shown.elapsed(),
            engine.status()
        );
        sleep(Duration::from_millis(2));
    }
    sleep(Duration::from_millis(200));
    assert_eq!(engine.status().problem, Some(Problem::Media(fault)));
}

/// Running timecode at 30 fps from `from`, as real time passes.
struct Running {
    origin: Instant,
    from: u64,
    emitted: u64,
}

impl cuebo_engine::chase::TimecodeSource for Running {
    fn poll(&mut self, out: &mut Vec<cuebo_engine::chase::TimecodeSample>) {
        let due = (self.origin.elapsed().as_secs_f64() * 30.0) as u64;
        while self.emitted <= due {
            out.push(cuebo_engine::chase::TimecodeSample {
                at: self.origin + Duration::from_secs_f64(self.emitted as f64 / 30.0),
                frame: self.from + self.emitted,
                rate: FrameRate::F30,
                kind: cuebo_engine::chase::SampleKind::Running,
            });
            self.emitted += 1;
        }
    }

    fn problem(&self) -> Option<cuebo_engine::chase::InputProblem> {
        None
    }
}

#[test]
fn a_seek_dropped_while_chasing_leaves_the_waits_after_it() {
    use cuebo_engine::{chase::ChaseConfig, ChaseMode, Driver};
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 6.0);
    let (engine, _) = start(StreamConfig {
        block_frames: 4_096,
        ahead_seconds: 0.5,
        ahead_seconds_while_caching: 0.5,
        behind_seconds: 0.2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &long, 6.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    let running = Running {
        origin: Instant::now(),
        from: 15,
        emitted: 0,
    };
    engine.set_timecode_in(Some((
        Box::new(running),
        ChaseConfig::default(),
        ChaseMode::Chase,
    )));
    wait_for("the chase", || engine.state().driver == Driver::Chase);
    // Taken back by the app: the seek itself is dropped.
    engine.seek(3, 24_000);
    wait_for("the app driving", || engine.state().driver == Driver::App);
    engine.close_timecode_in();
    let file = cache.join(&caches(&cache)[0]);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(4_096 + 48_000 * 8)
        .unwrap();
    // A's blocks will not read: the loop waits its quarter second for them.
    engine.set_loop(Some(LoopRange {
        track_id: "a".into(),
        sample_rate: 48_000,
        start_sample: 3 * 48_000,
        end_sample: 5 * 48_000,
    }));
    let sent = Instant::now();
    // Not a seek, which the wait would rightly give up for.
    engine.pause(4);
    wait_for("the pause after the loop", || engine.state().seq == 4);
    assert!(
        sent.elapsed() >= Duration::from_millis(200),
        "{:?}",
        sent.elapsed()
    );
}

/// Field 19 of a thread's stat line.
#[cfg(target_os = "linux")]
fn nice_in(stat: &str) -> i32 {
    let after_name = &stat[stat.rfind(')').unwrap() + 2..];
    after_name.split(' ').nth(16).unwrap().parse().unwrap()
}

#[cfg(target_os = "linux")]
fn nice_of_threads(name: &str) -> Vec<i32> {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(|task| {
            let dir = task.ok()?.path();
            let comm = std::fs::read_to_string(dir.join("comm")).ok()?;
            let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
            (comm.trim() == name).then(|| nice_in(&stat))
        })
        .collect()
}

#[cfg(target_os = "linux")]
#[test]
fn the_reader_of_a_playing_cache_keeps_normal_priority() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 2.0);
    let (engine, _) = start(config(&cache));
    engine.load(1, Some(spec("a", &long, 2.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    let normal = nice_in(&std::fs::read_to_string("/proc/thread-self/stat").unwrap());
    let readers = nice_of_threads("cuebo-stream");
    assert!(!readers.is_empty());
    assert!(readers.iter().all(|&nice| nice == normal), "{readers:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_cache_is_made_at_low_priority() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let playing = wav(dir.path(), "playing.wav", 10.0);
    let next = wav(dir.path(), "next.wav", 4.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &playing, 10.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("x", &next, 4.0)), EndAction::PlayNext);
    wait_for("x being made", || {
        preparing(&events).iter().any(|p| p.track_id == "x")
    });
    let normal = nice_in(&std::fs::read_to_string("/proc/thread-self/stat").unwrap());
    let makers = nice_of_threads("cuebo-decode");
    assert!(!makers.is_empty());
    assert!(makers.iter().all(|&nice| nice > normal), "{makers:?}");
}

#[test]
fn a_next_tracks_cache_being_made_stops_when_the_engine_does() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let playing = wav(dir.path(), "playing.wav", 10.0);
    let next = wav(dir.path(), "next.wav", 4.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &playing, 10.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("x", &next, 4.0)), EndAction::PlayNext);
    wait_for("x being made", || {
        preparing(&events).iter().any(|p| p.track_id == "x")
    });
    let made = caches(&cache);
    drop(engine);
    let temps = || {
        std::fs::read_dir(&cache)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .count()
    };
    wait_for("the temp file gone", || temps() == 0);
    assert_eq!(caches(&cache), made);
}

#[test]
fn a_build_taken_back_by_a_load_keeps_showing_its_progress() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let playing = wav(dir.path(), "playing.wav", 10.0);
    let next = wav(dir.path(), "next.wav", 4.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &playing, 10.0)));
    engine.play(2);
    playing_past(&engine, 2, 0);
    engine.set_next(Some(spec("x", &next, 4.0)), EndAction::PlayNext);
    wait_for("x a fifth made", || {
        progress_of(&preparing(&events), "x")
            .iter()
            .any(|&p| p >= 0.2)
    });
    let before = events.lock().unwrap().len();
    engine.load(3, Some(spec("x", &next, 4.0)));
    wait_for("x's cache", || {
        engine.status().preparing.is_none() && caches(&cache).len() == 2
    });
    let told: Vec<bool> = events.lock().unwrap()[before..]
        .iter()
        .filter_map(|event| match event {
            EngineEvent::Status(status) => Some(status.preparing.is_some()),
            EngineEvent::Transport(_) => None,
        })
        .collect();
    // Shown until the cache is made, never gone in between.
    let first_gone = told.iter().position(|&shown| !shown).unwrap();
    assert!(told[first_gone..].iter().all(|&shown| !shown), "{told:?}");
}

#[cfg(unix)]
#[test]
fn a_cache_problem_is_told_beside_a_media_problem() {
    use cuebo_engine::Problem;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("00000000000000aa.pcm"), [0u8; 100]).unwrap();
    let mode = |mode| std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(mode));
    let (engine, _) = start(config(&cache));
    mode(0o555).unwrap();
    if std::fs::write(cache.join("x"), b"").is_ok() {
        mode(0o755).unwrap();
        eprintln!("skipped: run as root, the folder could not be locked");
        return;
    }
    let cleared = engine.clear_cache();
    mode(0o755).unwrap();
    assert!(cleared.is_err());
    wait_for("the cache problem told", || {
        matches!(engine.status().problem, Some(Problem::Cache(_)))
    });
    engine.load(1, Some(spec("a", &dir.path().join("gone.wav"), 1.0)));
    wait_for("the media problem first", || {
        matches!(engine.status().problem, Some(Problem::Media(_)))
    });
    assert!(matches!(
        engine.status().cache_problem,
        Some(Problem::Cache(_))
    ));
    assert_eq!(engine.clear_cache().unwrap(), 100);
    wait_for("the cache problem gone", || {
        engine.status().cache_problem.is_none()
    });
}
