use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use cuebo_media::{
    analyze, decode, decode_frames, MediaError, MediaInfo, Peaks, PEAK_BUCKET_FRAMES,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/audio")
        .join(name)
}

fn analyzed(name: &str) -> (MediaInfo, Peaks) {
    let (info, peaks, _) = analyze(&fixture(name), &[], &AtomicBool::new(false))
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    (info, peaks)
}

fn highest(peaks: &Peaks) -> f32 {
    peaks.max.iter().copied().fold(f32::MIN, f32::max)
}

fn lowest(peaks: &Peaks) -> f32 {
    peaks.min.iter().copied().fold(f32::MAX, f32::min)
}

#[test]
fn lossless_formats_decode_every_frame() {
    for name in ["tone.wav", "tone-24bit.wav", "tone.flac"] {
        let (info, _) = analyzed(name);
        assert_eq!(
            info,
            MediaInfo {
                sample_rate: 48_000,
                channels: 2,
                frames: 48_000
            },
            "{name}"
        );
    }
}

#[test]
fn lossy_formats_decode_close_to_the_length() {
    for name in ["tone.mp3", "tone.ogg", "tone.m4a"] {
        let (info, _) = analyzed(name);
        assert_eq!((info.sample_rate, info.channels), (48_000, 2), "{name}");
        assert!(
            info.frames.abs_diff(48_000) <= 2_400,
            "{name}: {} frames",
            info.frames
        );
    }
}

#[test]
fn peaks_have_one_bucket_per_256_frames() {
    let (_, peaks) = analyzed("tone.wav");
    assert_eq!(PEAK_BUCKET_FRAMES, 256);
    assert_eq!(peaks.frames_per_bucket, 256);
    assert_eq!(peaks.min.len(), 188);
    assert_eq!(peaks.max.len(), 188);
}

#[test]
fn peaks_are_of_the_mono_mix() {
    // Left is a 0.5 sine and right is silent, so the mix peaks at 0.25. The lossy encoders
    // overshoot at the abrupt start of the tone; their figures are what ffmpeg decodes.
    for (name, low, high) in [
        ("tone.wav", -0.25, 0.25),
        ("tone.flac", -0.25, 0.25),
        ("tone.mp3", -0.2376, 0.2376),
        ("tone.ogg", -0.2564, 0.2563),
        ("tone.m4a", -0.3150, 0.2920),
    ] {
        let (_, peaks) = analyzed(name);
        assert!(
            (highest(&peaks) - high).abs() <= 0.01,
            "{name}: max {}",
            highest(&peaks)
        );
        assert!(
            (lowest(&peaks) - low).abs() <= 0.01,
            "{name}: min {}",
            lowest(&peaks)
        );
        assert!(
            peaks
                .min
                .iter()
                .zip(&peaks.max)
                .all(|(min, max)| min <= max),
            "{name}"
        );
    }
}

#[test]
fn mono_file_keeps_full_level() {
    let (info, peaks) = analyzed("mono-44100.wav");
    assert_eq!(
        (info.sample_rate, info.channels, info.frames),
        (44_100, 1, 44_100)
    );
    assert!(
        (highest(&peaks) - 0.5).abs() <= 0.01,
        "max {}",
        highest(&peaks)
    );
    assert_eq!(peaks.max.len(), 173);
}

#[test]
fn decode_delivers_interleaved_blocks() {
    let mut samples = 0usize;
    let mut right_is_silent = true;
    let mut left_peak = 0f32;
    let mut rates = Vec::new();
    let info = decode(
        &fixture("tone.wav"),
        &AtomicBool::new(false),
        &mut |block, channels, rate| {
            assert_eq!(channels, 2);
            rates.push(rate);
            assert_eq!(block.len() % 2, 0);
            samples += block.len();
            for frame in block.as_chunks::<2>().0 {
                left_peak = left_peak.max(frame[0].abs());
                right_is_silent &= frame[1] == 0.0;
            }
        },
    )
    .unwrap();
    assert_eq!(samples as u64, info.frames * 2);
    assert!(!rates.is_empty() && rates.iter().all(|&rate| rate == info.sample_rate));
    assert!(right_is_silent);
    assert!((left_peak - 0.5).abs() <= 0.01);
}

#[test]
fn unicode_path_opens() {
    assert_eq!(analyzed("Mở màn.wav").0.frames, 48_000);
}

#[test]
fn wrong_content_is_unsupported_not_a_panic() {
    let result = analyze(&fixture("fake.wav"), &[], &AtomicBool::new(false));
    assert!(
        matches!(result, Err(MediaError::Unsupported(_))),
        "{result:?}"
    );
}

#[test]
fn empty_file_is_an_error() {
    let result = analyze(&fixture("empty.wav"), &[], &AtomicBool::new(false));
    assert!(
        matches!(
            result,
            Err(MediaError::Unsupported(_) | MediaError::Decode(_))
        ),
        "{result:?}"
    );
}

#[test]
fn a_video_without_sound_or_an_audio_track_without_frames_has_no_audio() {
    let video = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video/no-audio.mp4");
    for path in [video, fixture("no-frames.wav")] {
        let result = analyze(&path, &[], &AtomicBool::new(false));
        assert_eq!(
            result.err(),
            Some(MediaError::NoAudio),
            "{}",
            path.display()
        );
    }
}

#[test]
fn an_audio_track_whose_packets_do_not_decode_is_damaged() {
    // tone.m4a with its AAC frames zeroed: every packet is there, none decodes.
    let result = analyze(&fixture("damaged.m4a"), &[], &AtomicBool::new(false));
    assert!(matches!(result, Err(MediaError::Decode(_))), "{result:?}");
}

#[test]
fn missing_file_is_io() {
    let result = analyze(&fixture("nope.wav"), &[], &AtomicBool::new(false));
    assert!(matches!(result, Err(MediaError::Io(_))), "{result:?}");
}

#[test]
fn a_folder_is_an_error_not_a_panic() {
    let result = analyze(&fixture(""), &[], &AtomicBool::new(false));
    assert!(result.is_err());
}

#[test]
fn cancel_stops_the_decode() {
    let result = analyze(&fixture("tone.wav"), &[], &AtomicBool::new(true));
    assert_eq!(result.unwrap_err(), MediaError::Cancelled);
}

#[test]
fn a_truncated_file_yields_the_frames_before_the_cut() {
    let bytes = std::fs::read(fixture("tone.flac")).unwrap();
    let dir = std::env::temp_dir().join(format!("cuebo-media-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cut = dir.join("cut.flac");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let result = analyze(&cut, &[], &AtomicBool::new(false));
    std::fs::remove_dir_all(&dir).unwrap();
    let (info, peaks, _) = result.expect("a cut file still opens");
    assert!(
        info.frames > 0 && info.frames < 48_000,
        "{} frames",
        info.frames
    );
    assert_eq!(peaks.max.len() as u64, info.frames.div_ceil(256));
}

#[test]
fn decode_frames_tells_the_length_the_header_gives_with_each_block() {
    for name in ["tone.wav", "tone.flac"] {
        let mut told = Vec::new();
        let info = decode_frames(
            &fixture(name),
            &AtomicBool::new(false),
            &mut |_, _, _, expected| told.push(expected),
        )
        .unwrap();
        assert_eq!(info.frames, 48_000, "{name}");
        assert!(!told.is_empty(), "{name}");
        assert!(told.iter().all(|&e| e == Some(48_000)), "{name}: {told:?}");
    }
}

#[test]
fn probe_reads_the_length_without_decoding() {
    for name in ["tone.wav", "tone.flac"] {
        assert_eq!(
            cuebo_media::probe(&fixture(name)).unwrap(),
            cuebo_media::Probe {
                sample_rate: 48_000,
                channels: 2,
                frames: Some(48_000)
            },
            "{name}"
        );
    }
    assert!(matches!(
        cuebo_media::probe(&fixture("no-such-file.wav")),
        Err(MediaError::Io(_))
    ));
}
