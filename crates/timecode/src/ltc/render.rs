//! Rendering LTC as audio samples.
//!
//! The signal is biphase-mark: the level flips at every bit boundary, and flips once more in
//! the middle of a bit whose value is 1. Because every word holds an even number of zeros
//! (see [`ltc_word`]), the number of flips per frame is even, so every frame starts at the same
//! level. That makes the waveform a pure function of the sample position: no state is carried
//! between calls, and rendering stays locked to the audio it is mixed with by construction.

use crate::ltc::word::{ltc_word, LTC_BITS};
use crate::{frame_at_sample, sample_at_frame, wrap_frame, FrameRate, Timecode};

pub const DEFAULT_LTC_LEVEL_DBFS: f32 = -18.0;

const HALF_BITS: usize = LTC_BITS * 2;

/// Converts a level in dBFS to a linear amplitude.
pub fn dbfs_to_amplitude(dbfs: f32) -> f32 {
    10f32.powf(dbfs / 20.0)
}

/// For each of the 160 half-bits of a frame: `true` when the signal is at `+amplitude`.
fn half_bit_levels(word: &[bool; LTC_BITS]) -> [bool; HALF_BITS] {
    let mut levels = [true; HALF_BITS];
    let mut level = true;
    for (h, slot) in levels.iter_mut().enumerate().skip(1) {
        let bit_boundary = h % 2 == 0;
        if bit_boundary || word[h / 2] {
            level = !level;
        }
        *slot = level;
    }
    levels
}

/// Writes LTC into `out`. `out[i]` is the sample at position `first_sample + i`, where
/// position 0 is the instant frame `origin_frame` (counted from 00:00:00:00) begins.
/// Positions before 0 render the frames before `origin_frame`, wrapping at 24 hours.
///
/// Pure and allocation-free: safe to call from a real-time audio callback.
pub fn render_ltc(
    out: &mut [f32],
    first_sample: i64,
    origin_frame: u64,
    sample_rate: u32,
    rate: FrameRate,
    amplitude: f32,
) {
    let (num, den) = rate.exact();
    let num = num as i64;
    // One frame lasts `frame_len / num` samples.
    let frame_len = den as i64 * sample_rate as i64;
    let origin = (origin_frame % rate.frames_per_day()) as i64;

    let mut i = 0;
    while i < out.len() {
        let pos = first_sample + i as i64;
        let frame = frame_at_sample(pos, sample_rate, rate);
        let word = ltc_word(
            Timecode::from_frame_number(wrap_frame(origin + frame, rate), rate),
            rate,
        );
        let levels = half_bit_levels(&word);

        let next_frame_start = sample_at_frame(frame + 1, sample_rate, rate);
        let end = out.len().min(i + (next_frame_start - pos) as usize);

        // How far `pos` is into the frame, in units of 1/num sample.
        let mut into_frame = (pos as i128 * num as i128 - frame as i128 * frame_len as i128) as i64;
        for sample in &mut out[i..end] {
            let half_bit = (into_frame * HALF_BITS as i64 / frame_len) as usize;
            *sample = if levels[half_bit] {
                amplitude
            } else {
                -amplitude
            };
            into_frame += num;
        }
        i = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sample_at_frame, FrameRate};

    const A: f32 = 0.5;

    fn render(first: i64, origin: u64, n: usize, sr: u32, r: FrameRate) -> Vec<f32> {
        let mut v = vec![0.0; n];
        render_ltc(&mut v, first, origin, sr, r, A);
        v
    }

    #[test]
    fn amplitude_helper() {
        assert!((dbfs_to_amplitude(-18.0) - 0.125_892_54).abs() < 1e-6);
        assert!((dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS) - 0.125_892_54).abs() < 1e-6);
    }

    #[test]
    fn only_two_levels() {
        assert!(render(0, 0, 48_000, 48_000, FrameRate::F30)
            .iter()
            .all(|s| *s == A || *s == -A));
    }

    #[test]
    fn bit_shapes_at_48k_30fps() {
        // 20 samples per bit. Frame 00:00:00:00: bits 0..=26 are 0, bit 27 is 1.
        let v = render(0, 0, 1_600, 48_000, FrameRate::F30);
        assert!(v[0..20].iter().all(|s| *s == A)); // bit 0 = 0: no mid-bit transition
        assert!(v[20..40].iter().all(|s| *s == -A)); // bit 1
        assert!(v[540..550].iter().all(|s| *s == -A)); // bit 27 = 1: first half
        assert!(v[550..560].iter().all(|s| *s == A)); // second half
    }

    #[test]
    fn every_frame_starts_positive() {
        for r in FrameRate::ALL {
            let v = render(0, 12_345, 48_000 * 10, 48_000, r);
            for f in 1..(r.nominal_fps() as i64 * 9) {
                let s = sample_at_frame(f, 48_000, r) as usize;
                assert_eq!(v[s], A, "{r:?} frame {f}");
                assert_eq!(v[s - 1], -A, "{r:?} frame {f}");
            }
        }
    }

    #[test]
    fn chunking_does_not_change_output() {
        let whole = render(0, 108_000, 20_000, 44_100, FrameRate::F2997Df);
        for chunk in [1usize, 7, 256, 1_023] {
            let mut pieces = Vec::new();
            let mut pos = 0;
            while pos < whole.len() {
                let n = chunk.min(whole.len() - pos);
                pieces.extend(render(pos as i64, 108_000, n, 44_100, FrameRate::F2997Df));
                pos += n;
            }
            assert_eq!(pieces, whole, "chunk {chunk}");
        }
    }

    #[test]
    fn negative_position_matches_earlier_origin() {
        assert_eq!(
            render(-1_600, 108_000, 1_600, 48_000, FrameRate::F30),
            render(0, 107_999, 1_600, 48_000, FrameRate::F30)
        );
        // Origin 00:00:00:00: pre-roll lands on the last frame of the day.
        assert_eq!(
            render(-1_600, 0, 1_600, 48_000, FrameRate::F30),
            render(0, 2_591_999, 1_600, 48_000, FrameRate::F30)
        );
    }
}
