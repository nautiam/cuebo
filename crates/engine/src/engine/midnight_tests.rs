//! Where incoming timecode falls in a track near midnight.

use super::*;

fn spec(rate: FrameRate, offset_frames: u64) -> TrackSpec {
    TrackSpec {
        id: "a".into(),
        media: None,
        sample_rate: 48_000,
        frames: 48_000 * 600,
        pre_roll_samples: 0,
        rate,
        offset_frames,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

#[test]
fn timecode_after_midnight_is_in_a_track_that_starts_before_it() {
    // The track starts at 23:59:30:00; 00:00:30:00 is 60 s in.
    let track = spec(FrameRate::F25, (23 * 3600 + 59 * 60 + 30) * 25);
    assert_eq!(
        track_samples(30.0 * 25.0, FrameRate::F25, &track),
        60.0 * 48_000.0
    );
}

#[test]
fn timecode_before_midnight_is_in_the_pre_roll_of_a_track_that_starts_after_it() {
    // The track starts at 00:00:30:00; 23:59:50:00 is 40 s before it.
    let track = spec(FrameRate::F25, 30 * 25);
    let frame = f64::from(23 * 3600 + 59 * 60 + 50) * 25.0;
    assert_eq!(
        track_samples(frame, FrameRate::F25, &track),
        -40.0 * 48_000.0
    );
}
