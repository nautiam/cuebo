//! MIDI timecode (MTC) messages.
//!
//! While running, MTC sends four quarter-frame messages per frame. Eight of them (two frames)
//! carry one complete timecode, a nibble at a time: frames low/high, seconds low/high,
//! minutes low/high, hours low, then hours high together with the rate code. On a locate or
//! a stop, a single full-frame SysEx message carries the whole timecode at once.

use crate::{wrap_frame, FrameRate, Timecode};

const QUARTER_FRAME_STATUS: u8 = 0xF1;
const QUARTER_FRAMES_PER_FRAME: i128 = 4;
const PIECES_PER_CYCLE: u64 = 8;
const FRAMES_PER_CYCLE: u64 = 2;

/// The two-bit rate code used by both quarter-frame and full-frame messages.
pub fn mtc_rate_code(rate: FrameRate) -> u8 {
    match rate {
        FrameRate::F24 => 0,
        FrameRate::F25 => 1,
        FrameRate::F2997Df => 2,
        FrameRate::F30 => 3,
    }
}

/// Quarter-frame message number `piece` (0..=7) for `tc`: `[0xF1, (piece << 4) | nibble]`.
pub fn mtc_quarter_frame(tc: Timecode, rate: FrameRate, piece: u8) -> [u8; 2] {
    let piece = piece & 0x07;
    let nibble = match piece {
        0 => tc.frames & 0x0F,
        1 => tc.frames >> 4,
        2 => tc.seconds & 0x0F,
        3 => tc.seconds >> 4,
        4 => tc.minutes & 0x0F,
        5 => tc.minutes >> 4,
        6 => tc.hours & 0x0F,
        _ => (mtc_rate_code(rate) << 1) | (tc.hours >> 4),
    };
    [QUARTER_FRAME_STATUS, (piece << 4) | (nibble & 0x0F)]
}

/// Full-frame SysEx message: `F0 7F 7F 01 01 hr mn sc fr F7`, with the rate code in the hours byte.
pub fn mtc_full_frame(tc: Timecode, rate: FrameRate) -> [u8; 10] {
    [
        0xF0,
        0x7F,
        0x7F,
        0x01,
        0x01,
        (mtc_rate_code(rate) << 5) | (tc.hours & 0x1F),
        tc.minutes & 0x3F,
        tc.seconds & 0x3F,
        tc.frames & 0x1F,
        0xF7,
    ]
}

/// The quarter-frame index that contains sample position `sample`, where quarter frame 0
/// starts at sample 0. Negative positions give negative indices (floor division).
pub fn quarter_frame_at_sample(sample: i64, sample_rate: u32, rate: FrameRate) -> i64 {
    let (num, den) = rate.exact();
    (sample as i128 * num as i128 * QUARTER_FRAMES_PER_FRAME)
        .div_euclid(den as i128 * sample_rate as i128) as i64
}

/// The message to send for quarter frame `q`, where `q = 0` falls on the start of `origin_frame`.
/// All eight pieces of a cycle carry the timecode of the frame the cycle started on.
pub fn mtc_message_for_quarter(q: u64, origin_frame: u64, rate: FrameRate) -> [u8; 2] {
    let cycle = q / PIECES_PER_CYCLE;
    let piece = (q % PIECES_PER_CYCLE) as u8;
    let origin = (origin_frame % rate.frames_per_day()) as i64;
    let frame = wrap_frame(
        origin + (cycle % rate.frames_per_day() * FRAMES_PER_CYCLE) as i64,
        rate,
    );
    mtc_quarter_frame(Timecode::from_frame_number(frame, rate), rate, piece)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FrameRate, Timecode};

    fn tc(h: u8, m: u8, s: u8, f: u8) -> Timecode {
        Timecode {
            hours: h,
            minutes: m,
            seconds: s,
            frames: f,
        }
    }

    #[test]
    fn rate_codes() {
        let codes: Vec<u8> = FrameRate::ALL.iter().map(|r| mtc_rate_code(*r)).collect();
        assert_eq!(codes, [0, 1, 2, 3]);
    }

    #[test]
    fn full_frame_bytes() {
        assert_eq!(
            mtc_full_frame(tc(1, 2, 3, 4), FrameRate::F25),
            [0xF0, 0x7F, 0x7F, 0x01, 0x01, 0x21, 0x02, 0x03, 0x04, 0xF7]
        );
        assert_eq!(
            mtc_full_frame(tc(23, 59, 59, 29), FrameRate::F2997Df)[5],
            0x57
        );
        assert_eq!(mtc_full_frame(tc(23, 0, 0, 0), FrameRate::F30)[5], 0x77);
        assert_eq!(mtc_full_frame(tc(23, 0, 0, 0), FrameRate::F24)[5], 0x17);
    }

    #[test]
    fn quarter_frame_pieces() {
        let t = tc(21, 43, 58, 27); // 0x15, 0x2B, 0x3A, 0x1B
        let got: Vec<u8> = (0..8)
            .map(|p| mtc_quarter_frame(t, FrameRate::F30, p)[1])
            .collect();
        assert_eq!(got, [0x0B, 0x11, 0x2A, 0x33, 0x4B, 0x52, 0x65, 0x77]);
        assert_eq!(mtc_quarter_frame(t, FrameRate::F30, 0)[0], 0xF1);
    }

    #[test]
    fn sequence_advances_two_frames_per_cycle() {
        let r = FrameRate::F30;
        let origin = 108_000; // 01:00:00:00
        assert_eq!(mtc_message_for_quarter(0, origin, r), [0xF1, 0x00]);
        assert_eq!(mtc_message_for_quarter(6, origin, r), [0xF1, 0x61]);
        assert_eq!(mtc_message_for_quarter(7, origin, r), [0xF1, 0x76]);
        assert_eq!(mtc_message_for_quarter(8, origin, r), [0xF1, 0x02]);
        assert_eq!(mtc_message_for_quarter(16, origin, r), [0xF1, 0x04]);
    }

    #[test]
    fn sequence_wraps_at_24h() {
        let r = FrameRate::F25;
        assert_eq!(
            mtc_message_for_quarter(8, r.frames_per_day() - 2, r),
            [0xF1, 0x00]
        );
        assert_eq!(
            mtc_message_for_quarter(14, r.frames_per_day() - 2, r),
            [0xF1, 0x60]
        );
    }

    #[test]
    fn quarter_frame_clock() {
        assert_eq!(quarter_frame_at_sample(0, 48_000, FrameRate::F30), 0);
        assert_eq!(quarter_frame_at_sample(399, 48_000, FrameRate::F30), 0);
        assert_eq!(quarter_frame_at_sample(400, 48_000, FrameRate::F30), 1);
        assert_eq!(quarter_frame_at_sample(48_000, 48_000, FrameRate::F25), 100);
        assert_eq!(quarter_frame_at_sample(-1, 48_000, FrameRate::F30), -1);
    }
}
