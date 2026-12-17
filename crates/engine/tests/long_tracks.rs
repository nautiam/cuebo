//! Tracks over the memory limit play from a cache the engine makes on disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use cuebo_engine::{
    EndAction, Engine, EngineEvent, LoopRange, Preparing, Status, StreamConfig, TrackSpec,
    TransportState,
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

#[test]
fn a_seek_waits_for_the_blocks_it_lands_on() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let long = wav(dir.path(), "long.wav", 30.0);
    let (engine, _) = start(small_blocks(&cache));
    engine.load(1, Some(spec("a", &long, 30.0)));
    engine.play(2);
    playing_past(&engine, 2, 4_800);
    for (seq, seconds) in [(3, 25.0), (4, 12.0), (5, 18.5)] {
        let target = (seconds * 48_000.0) as i64;
        engine.seek(seq, target);
        playing_past(&engine, seq, target);
        sleep(Duration::from_millis(100));
    }
    assert_eq!(engine.status().underruns, 0);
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
