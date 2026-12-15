//! Renders LTC and decodes it back: the decoder must recover every frame, in order,
//! with frame boundaries within one sample of where the renderer put them.

use timecode::ltc::{render_ltc, DecodedFrame, LtcDecoder};
use timecode::{sample_at_frame, FrameRate, Timecode};

/// Renders `seconds` of LTC one second at a time and feeds it to a fresh decoder.
fn decode_stream(
    first: i64,
    origin: u64,
    seconds: u32,
    sr: u32,
    r: FrameRate,
    amp: f32,
) -> Vec<DecodedFrame> {
    let mut decoder = LtcDecoder::new(sr);
    let mut frames = Vec::new();
    let mut chunk = vec![0.0f32; sr as usize];
    for s in 0..seconds as i64 {
        render_ltc(&mut chunk, first + s * sr as i64, origin, sr, r, amp);
        frames.extend(decoder.push(&chunk));
    }
    frames
}

/// How many frames the decoder missed at the start of the stream.
fn skipped(frames: &[DecodedFrame], origin: u64, r: FrameRate) -> u64 {
    let first = frames[0].timecode.to_frame_number(r).unwrap();
    (first + r.frames_per_day() - origin % r.frames_per_day()) % r.frames_per_day()
}

fn names(frames: &[DecodedFrame]) -> Vec<String> {
    frames.iter().map(|f| f.timecode.to_string()).collect()
}

fn key(frames: &[DecodedFrame]) -> Vec<(String, u64)> {
    frames
        .iter()
        .map(|f| (f.timecode.to_string(), f.end_sample))
        .collect()
}

#[test]
fn round_trip_all_rates_and_sample_rates() {
    for r in FrameRate::ALL {
        for sr in [44_100u32, 48_000, 96_000] {
            let origin = Timecode {
                hours: 1,
                minutes: 0,
                seconds: 0,
                frames: 0,
            }
            .to_frame_number(r)
            .unwrap();
            let frames = decode_stream(0, origin, 5, sr, r, 0.125);
            let j = skipped(&frames, origin, r);
            assert!(j <= 2, "{r:?} {sr}: skipped {j}");
            assert!(frames.len() as u32 >= r.nominal_fps() * 5 - 4, "{r:?} {sr}");
            for (k, f) in frames.iter().enumerate() {
                let idx = j + k as u64;
                assert_eq!(
                    f.timecode,
                    Timecode::from_frame_number(origin + idx, r),
                    "{r:?} {sr} #{k}"
                );
                assert_eq!(f.drop_frame, r.is_drop_frame());
                let expected = sample_at_frame(idx as i64 + 1, sr, r);
                assert!(
                    (f.end_sample as i64 - expected).abs() <= 1,
                    "{r:?} {sr} #{k}: {} vs {expected}",
                    f.end_sample
                );
            }
        }
    }
}

#[test]
fn no_drift_44100_dropframe_ten_minutes() {
    let r = FrameRate::F2997Df;
    let frames = decode_stream(0, 0, 600, 44_100, r, 0.125);
    let j = skipped(&frames, 0, r);
    assert!(j <= 2 && frames.len() >= 17_978);
    let last = frames.last().unwrap();
    let idx = j + frames.len() as u64 - 1;
    assert_eq!(last.timecode, Timecode::from_frame_number(idx, r));
    assert!((last.end_sample as i64 - sample_at_frame(idx as i64 + 1, 44_100, r)).abs() <= 1);
    // The frame right after 00:00:59:29 is 00:01:00:02.
    let n = names(&frames);
    let p = n.iter().position(|s| s == "00:00:59:29").unwrap();
    assert_eq!(n[p + 1], "00:01:00:02");
}

#[test]
fn decodes_across_midnight() {
    let r = FrameRate::F30;
    let n = names(&decode_stream(
        0,
        r.frames_per_day() - 10,
        1,
        48_000,
        r,
        0.125,
    ));
    let p = n.iter().position(|s| s == "23:59:59:29").unwrap();
    assert_eq!(&n[p + 1..p + 3], ["00:00:00:00", "00:00:00:01"]);
}

#[test]
fn decodes_preroll_before_zero() {
    // The first sample fed is position -48_000, so frame 00:00:00:00 ends at stream index 48_000 + 1_600.
    let frames = decode_stream(-48_000, 0, 2, 48_000, FrameRate::F30, 0.125);
    let n = names(&frames);
    let p = n.iter().position(|s| s == "00:00:00:00").unwrap();
    assert_eq!(n[p - 1], "23:59:59:29");
    assert!((frames[p].end_sample as i64 - 49_600).abs() <= 1);
}

#[test]
fn tolerates_inversion_low_level_and_chunking() {
    let (sr, r, origin) = (48_000u32, FrameRate::F25, 90_000u64);
    let baseline = key(&decode_stream(0, origin, 3, sr, r, 0.125));
    assert!(baseline.len() >= 71);

    let mut signal = vec![0.0f32; sr as usize * 3];
    render_ltc(&mut signal, 0, origin, sr, r, 0.125);

    let inverted: Vec<f32> = signal.iter().map(|s| -s).collect();
    assert_eq!(
        key(&LtcDecoder::new(sr).push(&inverted)),
        baseline,
        "inverted polarity"
    );

    // -40 dBFS
    assert_eq!(
        key(&decode_stream(0, origin, 3, sr, r, 0.01)),
        baseline,
        "low level"
    );

    let mut decoder = LtcDecoder::new(sr);
    let mut chunked = Vec::new();
    for piece in signal.chunks(64) {
        chunked.extend(decoder.push(piece));
    }
    assert_eq!(key(&chunked), baseline, "64-sample chunks");
}

#[test]
fn ignores_non_ltc_input() {
    let sr = 48_000u32;
    let silence = vec![0.0f32; sr as usize];
    assert!(LtcDecoder::new(sr).push(&silence).is_empty(), "silence");

    let dc = vec![0.5f32; sr as usize];
    assert!(LtcDecoder::new(sr).push(&dc).is_empty(), "dc");

    // White noise from a fixed-seed LCG.
    let mut state = 0x1234_5678u32;
    let noise: Vec<f32> = (0..sr)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        })
        .collect();
    assert!(LtcDecoder::new(sr).push(&noise).is_empty(), "noise");
}

#[test]
fn a_stream_that_starts_from_silence_decodes_cleanly_whatever_frame_it_starts_on() {
    let sr = 48_000u32;
    for r in FrameRate::ALL {
        for units in 0..10u8 {
            let origin = Timecode {
                hours: 1,
                minutes: 0,
                seconds: 0,
                frames: units,
            }
            .to_frame_number(r)
            .unwrap();
            // A quarter second of silence, then LTC starting exactly on a frame boundary.
            let mut signal = vec![0.0f32; sr as usize / 4];
            let mut ltc = vec![0.0f32; sr as usize * 2];
            render_ltc(&mut ltc, 0, origin, sr, r, 0.125);
            signal.extend(ltc);

            let frames = LtcDecoder::new(sr).push(&signal);
            assert!(frames.len() > 40, "{r:?} units {units}: {}", frames.len());
            let j = skipped(&frames, origin, r);
            assert!(
                j <= 2,
                "{r:?} units {units}: first frame is {}",
                frames[0].timecode
            );
            for (k, f) in frames.iter().enumerate() {
                let expected = Timecode::from_frame_number(origin + j + k as u64, r);
                assert_eq!(f.timecode, expected, "{r:?} units {units}, frame {k}");
            }
        }
    }
}
