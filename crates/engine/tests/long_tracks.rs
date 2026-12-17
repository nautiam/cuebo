//! Tracks over the memory limit play from a cache the engine makes on disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use cuebo_engine::{
    EndAction, Engine, EngineEvent, Preparing, Status, StreamConfig, TrackSpec, TransportState,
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

fn age(path: &Path) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
}

#[test]
fn the_next_tracks_cache_stays_while_the_current_ones_is_made() {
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
    let (engine, events) = start(StreamConfig {
        cache_cap_bytes: one + one / 2,
        ..config(&cache)
    });
    engine.load(1, Some(spec("a", &a, 2.0)));
    engine.set_next(Some(spec("b", &b, 2.0)), EndAction::PlayNext);
    engine.play(2);
    wait_for("the switch to b", || {
        engine.state().track_id.as_deref() == Some("b") && engine.state().position_samples > 4_800
    });
    let prepared = preparing(&events);
    assert!(prepared.iter().all(|p| p.track_id == "a"), "{prepared:?}");
}

#[test]
fn a_track_left_while_its_cache_is_made_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let short = wav(dir.path(), "short.wav", 0.5);
    let long = wav(dir.path(), "long.wav", 4.0);
    let (engine, events) = start(StreamConfig {
        write_bytes_per_second: 200_000,
        ..config(&cache)
    });
    engine.load(1, Some(spec("s", &short, 0.5)));
    engine.set_next(Some(spec("long", &long, 4.0)), EndAction::PlayNext);
    engine.play(2);
    wait_for("the cache being made", || {
        preparing(&events).iter().any(|p| p.track_id == "long")
    });
    let other = wav(dir.path(), "other.wav", 0.5);
    engine.load(3, Some(spec("other", &other, 0.5)));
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
    assert!(caches(&cache).is_empty());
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
            Some(cuebo_engine::Problem::Media(why)) if why.starts_with("the cache could not be read: ")
        )
    });
    assert!(engine.status().underruns > 0);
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
