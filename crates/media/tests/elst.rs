use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use cuebo_media::{
    analyze, audio_edit, decode, probe, Edit, MediaError, Peaks, PEAK_BUCKET_FRAMES,
};

// The fixtures' burst: 2 ms of 4 kHz starting at frame 48000, as fixtures/video/README.md makes it.
const BURST_AT: usize = 48_000;
const BURST: usize = 96;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/video")
        .join(name)
}

fn left(path: &Path) -> Vec<f32> {
    let mut left = Vec::new();
    decode(path, &AtomicBool::new(false), &mut |block, channels, _| {
        left.extend(block.iter().step_by(usize::from(channels)));
    })
    .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
    left
}

fn burst(k: usize) -> f32 {
    let k = k as f32;
    let shape = (std::f32::consts::PI * k / BURST as f32).sin().powi(2);
    0.8 * (2.0 * std::f32::consts::PI * 4000.0 * k / 48_000.0).sin() * shape
}

/// The frame where the burst correlates best.
fn burst_start(left: &[f32]) -> usize {
    let score = |at: usize| -> f32 { (0..BURST).map(|k| left[at + k] * burst(k)).sum() };
    (40_000..left.len() - BURST)
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap()
}

fn loudest_bucket(peaks: &Peaks) -> usize {
    (0..peaks.max.len())
        .max_by(|a, b| peaks.max[*a].total_cmp(&peaks.max[*b]))
        .unwrap()
}

fn edit_of(path: &Path) -> Option<Edit> {
    audio_edit(&mut File::open(path).unwrap()).unwrap()
}

/// A copy of `name` with `change` made at the kind of the sound track's `elst`.
fn patched(name: &str, tag: &str, change: impl FnOnce(&mut [u8])) -> PathBuf {
    let mut bytes = fs::read(fixture(name)).unwrap();
    let sound = bytes.windows(4).position(|w| w == b"soun").unwrap();
    let elst = bytes[..sound]
        .windows(4)
        .rposition(|w| w == b"elst")
        .unwrap();
    change(&mut bytes[elst..]);
    let dir = std::env::temp_dir().join(format!("cuebo-elst-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{tag}.mp4"));
    fs::write(&path, bytes).unwrap();
    path
}

fn with_sound_media_time(name: &str, media_time: [u8; 4], tag: &str) -> PathBuf {
    // elst: kind, version and flags, count, then (duration, media time, rate) in version 0.
    patched(name, tag, |elst| elst[16..20].copy_from_slice(&media_time))
}

#[test]
fn elst_skips_priming_samples() {
    let path = fixture("elst-1024.mp4");
    assert_eq!(
        edit_of(&path),
        Some(Edit {
            skip_frames: 1024,
            delay_frames: 0
        })
    );
    assert_eq!(burst_start(&left(&path)), BURST_AT);
}

#[test]
fn elst_zero_changes_nothing() {
    let path = fixture("elst-0.mp4");
    assert_eq!(edit_of(&path), Some(Edit::default()));
    let unread = patched("elst-0.mp4", "unread", |elst| {
        elst[..4].copy_from_slice(b"xlst")
    });
    assert_eq!(edit_of(&unread), None);
    assert_eq!(left(&path), left(&unread));
}

#[test]
fn no_audio_track_is_reported() {
    let path = fixture("no-audio.mp4");
    assert_eq!(edit_of(&path), None);
    let cancel = AtomicBool::new(false);
    assert!(matches!(
        decode(&path, &cancel, &mut |_, _, _| {}),
        Err(MediaError::Unsupported(_))
    ));
    assert!(matches!(probe(&path), Err(MediaError::Unsupported(_))));
}

#[test]
fn peaks_and_probe_follow_the_edit() {
    let path = fixture("elst-1024.mp4");
    let (info, peaks, _) = analyze(&path, &[], &AtomicBool::new(false)).unwrap();
    assert_eq!(
        loudest_bucket(&peaks),
        BURST_AT / PEAK_BUCKET_FRAMES as usize
    );
    let unedited = with_sound_media_time("elst-1024.mp4", 0i32.to_be_bytes(), "probe");
    let (raw, _, _) = analyze(&unedited, &[], &AtomicBool::new(false)).unwrap();
    assert_eq!(info.frames, raw.frames - 1024);
    let header = probe(&path).unwrap().frames.unwrap();
    assert_eq!(header, probe(&unedited).unwrap().frames.unwrap() - 1024);
}

#[test]
fn a_strange_edit_list_decodes_as_without_one() {
    let unedited = left(&with_sound_media_time(
        "elst-1024.mp4",
        0i32.to_be_bytes(),
        "zero",
    ));
    assert_eq!(burst_start(&unedited), BURST_AT + 1024);
    // Before the media, and past its end.
    for (tag, media_time) in [("minus-two", -2i32), ("past-end", i32::MAX)] {
        let path = with_sound_media_time("elst-1024.mp4", media_time.to_be_bytes(), tag);
        assert_eq!(edit_of(&path), None, "{tag}");
        assert_eq!(left(&path), unedited, "{tag}");
    }
}

/// `elst-1024.mp4` with an empty edit of `empty_ms` before its sound. Its `moov` comes after the
/// samples, so growing it moves no chunk.
fn with_empty_edit(empty_ms: u32) -> PathBuf {
    let mut bytes = fs::read(fixture("elst-1024.mp4")).unwrap();
    let sound = bytes.windows(4).position(|w| w == b"soun").unwrap();
    let before = |bytes: &[u8], kind: &[u8; 4]| {
        bytes[..sound].windows(4).rposition(|w| w == kind).unwrap() - 4
    };
    let elst = before(&bytes, b"elst");
    let grown = [
        bytes.windows(4).position(|w| w == b"moov").unwrap() - 4,
        before(&bytes, b"trak"),
        before(&bytes, b"edts"),
        elst,
    ];
    for at in grown {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        bytes[at..at + 4].copy_from_slice(&(size + 12).to_be_bytes());
    }
    bytes[elst + 12..elst + 16].copy_from_slice(&2u32.to_be_bytes());
    let entry = [empty_ms.to_be_bytes(), (-1i32).to_be_bytes(), [0, 1, 0, 0]].concat();
    bytes.splice(elst + 16..elst + 16, entry);
    let dir = std::env::temp_dir().join(format!("cuebo-elst-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("empty-{empty_ms}.mp4"));
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn an_empty_edit_delays_the_decoded_sound() {
    let path = with_empty_edit(500);
    let delayed = Edit {
        skip_frames: 1024,
        delay_frames: 24_000,
    };
    assert_eq!(edit_of(&path), Some(delayed));
    let left = left(&path);
    assert!(left[..24_000].iter().all(|sample| *sample == 0.0));
    assert_eq!(burst_start(&left), BURST_AT + 24_000);
    let plain = fixture("elst-1024.mp4");
    let header = probe(&path).unwrap().frames.unwrap();
    assert_eq!(header, probe(&plain).unwrap().frames.unwrap() + 24_000);
    let (info, peaks, _) = analyze(&path, &[], &AtomicBool::new(false)).unwrap();
    assert_eq!(info.frames as usize, left.len());
    assert_eq!(
        loudest_bucket(&peaks),
        (BURST_AT + 24_000) / PEAK_BUCKET_FRAMES as usize
    );
}

#[test]
fn an_edit_in_a_timescale_other_than_the_rate_is_scaled_to_it() {
    let mut bytes = fs::read(fixture("elst-1024.mp4")).unwrap();
    let sound = bytes.windows(4).position(|w| w == b"soun").unwrap();
    let mdhd = bytes[..sound]
        .windows(4)
        .rposition(|w| w == b"mdhd")
        .unwrap();
    // mdhd version 0: kind, version and flags, creation, modification, then the timescale.
    bytes[mdhd + 16..mdhd + 20].copy_from_slice(&24_000u32.to_be_bytes());
    let path = std::env::temp_dir()
        .join(format!("cuebo-elst-{}", std::process::id()))
        .join("scale-24000.mp4");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    // 1024 at 24000 a second is 2048 frames of the 48 kHz sound, 1024 more than its priming.
    assert_eq!(burst_start(&left(&path)), BURST_AT - 1024);
}

#[test]
fn cancel_stops_the_decode_inside_a_delay() {
    let path = with_empty_edit(2000);
    let cancel = AtomicBool::new(false);
    let mut blocks = 0;
    let result = decode(&path, &cancel, &mut |block, _, _| {
        assert!(block.iter().all(|sample| *sample == 0.0));
        blocks += 1;
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(result, Err(MediaError::Cancelled));
    assert_eq!(blocks, 1);
}
