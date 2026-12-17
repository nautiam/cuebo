use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use cuebo_media::{
    analyze, check_window, decode, read_window, WindowError, WindowReader, MAX_WINDOW_FRAMES,
    PREROLL_FRAMES,
};

const FORMATS: [&str; 5] = ["tone.wav", "tone.flac", "tone.mp3", "tone.ogg", "tone.m4a"];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/audio")
        .join(name)
}

fn go() -> AtomicBool {
    AtomicBool::new(false)
}

/// The mono mix of the whole file, as the waveform makes it.
fn whole(path: &Path) -> Vec<f32> {
    let mut mono = Vec::new();
    decode(path, &go(), &mut |block, channels, _| {
        let scale = 1.0 / channels as f32;
        for frame in block.chunks_exact(usize::from(channels)) {
            mono.push(frame.iter().sum::<f32>() * scale);
        }
    })
    .unwrap();
    mono
}

fn same_bits(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

#[test]
fn a_window_is_the_very_slice_of_the_whole_decode_in_every_format() {
    for name in FORMATS {
        let path = fixture(name);
        let all = whole(&path);
        let (_, peaks, _) = analyze(&path, &[], &go()).unwrap();
        let near_end = all.len() as u64 - 3_000;
        for start in [0, 1_000, 9_000, 20_000, 30_011, near_end] {
            let window = read_window(&path, &[], start, 2_048, &go()).unwrap();
            let from = start as usize;
            let expected = &all[from..(from + 2_048).min(all.len())];
            assert!(same_bits(&window, expected), "{name} at {start}");
            assert_eq!(
                check_window(start, &window, &peaks),
                Ok(()),
                "{name} at {start}"
            );
        }
    }
}

#[test]
fn a_window_read_off_its_place_does_not_match_the_peaks() {
    // A steady tone looks the same a period later, so noise. A shift much smaller than a
    // bucket can keep each bucket's extremes: the check is for an encoder delay or worse.
    let dir = temp_dir("off");
    let path = noise(&dir, 8_000, 8_000 * 60);
    let (_, peaks, _) = analyze(&path, &[], &go()).unwrap();
    for shift in [64, 1_105] {
        let window = read_window(&path, &[], 20_000 + shift, 4_096, &go()).unwrap();
        assert!(
            matches!(
                check_window(20_000, &window, &peaks),
                Err(WindowError::Mismatch(_))
            ),
            "{shift}"
        );
        assert_eq!(
            check_window(20_000 + shift, &window, &peaks),
            Ok(()),
            "{shift}"
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_window_too_short_for_a_whole_bucket_is_not_checked() {
    let path = fixture("tone.wav");
    let (_, peaks, _) = analyze(&path, &[], &go()).unwrap();
    let window = read_window(&path, &[], 300, 400, &go()).unwrap();
    assert_eq!(
        check_window(300, &window, &peaks),
        Err(WindowError::Unchecked)
    );
}

#[test]
fn a_window_mixes_the_channels_the_waveform_mixes() {
    let path = fixture("tone.wav");
    let (_, peaks, _) = analyze(&path, &[1], &go()).unwrap();
    let window = read_window(&path, &[1], 12_000, 4_096, &go()).unwrap();
    assert_eq!(check_window(12_000, &window, &peaks), Ok(()));
    let both = read_window(&path, &[], 12_000, 4_096, &go()).unwrap();
    assert!(!same_bits(&window, &both));
}

#[test]
fn a_window_has_a_cap_and_ends_with_the_file() {
    let path = fixture("tone.wav");
    assert_eq!(
        read_window(&path, &[], 0, MAX_WINDOW_FRAMES + 1, &go()),
        Err(WindowError::TooLong)
    );
    for name in FORMATS {
        let path = fixture(name);
        let all = whole(&path);
        let start = all.len() as u64 - 1_000;
        let window = read_window(&path, &[], start, 4_096, &go()).unwrap();
        assert!(same_bits(&window, &all[start as usize..]), "{name}");
        let past = read_window(&path, &[], all.len() as u64 + 10_000, 4_096, &go());
        assert_eq!(past, Ok(vec![]), "{name}");
    }
}

#[test]
fn one_reader_reads_windows_back_and_forth() {
    for name in FORMATS {
        let path = fixture(name);
        let all = whole(&path);
        let mut reader = WindowReader::open(&path, &[]).unwrap();
        for start in [30_000u64, 5_000, 40_000, 0] {
            let window = reader.read(start, 1_500, &go()).unwrap();
            let from = start as usize;
            assert!(
                same_bits(&window, &all[from..from + 1_500]),
                "{name} at {start}"
            );
        }
    }
}

#[test]
fn a_cancelled_window_stops() {
    let window = read_window(&fixture("tone.flac"), &[], 0, 4_096, &AtomicBool::new(true));
    assert_eq!(
        window,
        Err(WindowError::Media(cuebo_media::MediaError::Cancelled))
    );
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cuebo-window-{tag}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A mono 16-bit WAV of noise.
fn noise(dir: &Path, rate: u32, frames: u32) -> PathBuf {
    let mut bytes = Vec::with_capacity(44 + 2 * frames as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + 2 * frames).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(2 * rate).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(2 * frames).to_le_bytes());
    let mut state = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..frames {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend_from_slice(&((state >> 48) as u16).to_le_bytes());
    }
    let path = dir.join(format!("noise-{rate}-{frames}.wav"));
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_window_near_the_end_of_a_long_file_is_not_decoded_from_the_start() {
    let dir = temp_dir("long");
    // Four hours at 1 kHz.
    let path = noise(&dir, 1_000, 4 * 3_600 * 1_000);
    let (info, peaks, _) = analyze(&path, &[], &go()).unwrap();
    assert_eq!(info.frames, 14_400_000);
    let start = info.frames - 10_000;
    let mut reader = WindowReader::open(&path, &[]).unwrap();
    let window = reader.read(start, 8_192, &go()).unwrap();
    assert_eq!(window.len(), 8_192);
    assert_eq!(check_window(start, &window, &peaks), Ok(()));
    // The preroll, the window and at most a packet on each side.
    assert!(
        reader.decoded_frames() <= PREROLL_FRAMES + 8_192 + 2 * 4_608,
        "{} frames decoded",
        reader.decoded_frames()
    );
    fs::remove_dir_all(&dir).unwrap();
}

// fixtures/video/elst-1024.mp4 and the elst trim of the decode are on feat/aux-audio.
#[test]
#[ignore = "the elst trim is not on main yet: once it is, window::edit_of calls decode's"]
fn a_window_of_an_m4a_with_an_edit_list_is_trimmed_as_the_decode_is() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video/elst-1024.mp4");
    let all = whole(&path);
    let (_, peaks, _) = analyze(&path, &[], &go()).unwrap();
    for start in [0u64, 500, 47_000] {
        let window = read_window(&path, &[], start, 4_096, &go()).unwrap();
        let from = start as usize;
        assert!(same_bits(&window, &all[from..from + 4_096]), "at {start}");
        assert_eq!(check_window(start, &window, &peaks), Ok(()), "at {start}");
    }
}

#[test]
fn a_window_near_the_end_of_a_long_mp3_is_not_decoded_from_the_start() {
    // An MP3 has no index: the seek has to find its way frame after frame.
    let dir = temp_dir("mp3");
    let one = fs::read(fixture("tone.mp3")).unwrap();
    let path = dir.join("long.mp3");
    fs::write(&path, one.repeat(300)).unwrap();
    let all = whole(&path);
    let (_, peaks, _) = analyze(&path, &[], &go()).unwrap();
    let start = all.len() as u64 - 30_000;
    let mut reader = WindowReader::open(&path, &[]).unwrap();
    let window = reader.read(start, 8_192, &go()).unwrap();
    let from = start as usize;
    assert!(same_bits(&window, &all[from..from + 8_192]));
    assert_eq!(check_window(start, &window, &peaks), Ok(()));
    assert!(
        reader.decoded_frames() <= PREROLL_FRAMES + 8_192 + 4 * 1_152,
        "{} frames decoded",
        reader.decoded_frames()
    );
    fs::remove_dir_all(&dir).unwrap();
}
