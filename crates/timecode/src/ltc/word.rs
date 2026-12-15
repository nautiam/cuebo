//! The 80-bit word carried by one LTC frame.
//!
//! Bits are numbered in transmission order. Fields are BCD, least significant bit first:
//!
//! | bits   | field          | bits   | field          |
//! |--------|----------------|--------|----------------|
//! | 0-3    | frame units    | 32-35  | minute units   |
//! | 8-9    | frame tens     | 40-42  | minute tens    |
//! | 10     | drop-frame     | 48-51  | hour units     |
//! | 16-19  | second units   | 56-57  | hour tens      |
//! | 24-26  | second tens    | 64-79  | sync word      |
//!
//! User bits and the remaining flags are left at zero, except the phase-correction bit.

use crate::{FrameRate, Timecode};

pub const LTC_BITS: usize = 80;

/// Bits 64..80: `0011 1111 1111 1101`.
pub const LTC_SYNC: [bool; 16] = [
    false, false, true, true, true, true, true, true, true, true, true, true, true, true, false,
    true,
];

const SYNC_START: usize = 64;

/// The bit that is set or cleared so that every word holds an even number of zeros,
/// which makes every frame start with the same signal polarity.
fn phase_correction_bit(rate: FrameRate) -> usize {
    match rate {
        FrameRate::F25 => 59,
        FrameRate::F24 | FrameRate::F2997Df | FrameRate::F30 => 27,
    }
}

fn put(word: &mut [bool; LTC_BITS], start: usize, width: usize, value: u8) {
    for i in 0..width {
        word[start + i] = (value >> i) & 1 == 1;
    }
}

fn get(word: &[bool; LTC_BITS], start: usize, width: usize) -> u8 {
    (0..width).fold(0, |acc, i| acc | ((word[start + i] as u8) << i))
}

/// Builds the LTC word for `tc`. The drop-frame flag follows `rate`.
pub fn ltc_word(tc: Timecode, rate: FrameRate) -> [bool; LTC_BITS] {
    let mut word = [false; LTC_BITS];
    put(&mut word, 0, 4, tc.frames % 10);
    put(&mut word, 8, 2, tc.frames / 10);
    word[10] = rate.is_drop_frame();
    put(&mut word, 16, 4, tc.seconds % 10);
    put(&mut word, 24, 3, tc.seconds / 10);
    put(&mut word, 32, 4, tc.minutes % 10);
    put(&mut word, 40, 3, tc.minutes / 10);
    put(&mut word, 48, 4, tc.hours % 10);
    put(&mut word, 56, 2, tc.hours / 10);
    word[SYNC_START..].copy_from_slice(&LTC_SYNC);

    let zeros = word.iter().filter(|bit| !**bit).count();
    if zeros % 2 == 1 {
        word[phase_correction_bit(rate)] = true;
    }
    word
}

/// Reads the timecode and the drop-frame flag back out of a word.
pub fn timecode_from_word(word: &[bool; LTC_BITS]) -> (Timecode, bool) {
    let tc = Timecode {
        hours: get(word, 56, 2) * 10 + get(word, 48, 4),
        minutes: get(word, 40, 3) * 10 + get(word, 32, 4),
        seconds: get(word, 24, 3) * 10 + get(word, 16, 4),
        frames: get(word, 8, 2) * 10 + get(word, 0, 4),
    };
    (tc, word[10])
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

    fn ones(word: &[bool; 80]) -> Vec<usize> {
        (0..80).filter(|&i| word[i]).collect()
    }

    const SYNC_ONES: [usize; 13] = [66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 79];

    #[test]
    fn zero_timecode_at_30() {
        let w = ltc_word(tc(0, 0, 0, 0), FrameRate::F30);
        let mut expect = vec![27];
        expect.extend(SYNC_ONES);
        assert_eq!(ones(&w), expect);
    }

    #[test]
    fn fields_at_30() {
        let w = ltc_word(tc(1, 2, 3, 4), FrameRate::F30);
        // 4 frames -> bit 2; 3 seconds -> bits 16, 17; 2 minutes -> bit 33; 1 hour -> bit 48.
        // 5 data ones + 13 sync ones = 18 ones -> 62 zeros, already even -> bit 27 stays 0.
        let mut expect = vec![2, 16, 17, 33, 48];
        expect.extend(SYNC_ONES);
        assert_eq!(ones(&w), expect);
    }

    #[test]
    fn drop_frame_flag_and_tens() {
        let w = ltc_word(tc(23, 59, 59, 29), FrameRate::F2997Df);
        for bit in [0, 3, 9, 10, 16, 19, 24, 26, 32, 35, 40, 42, 48, 49, 57] {
            assert!(w[bit], "bit {bit}");
        }
        assert!(!w[8] && !w[25] && !w[41] && !w[56]);
    }

    #[test]
    fn polarity_bit_position_depends_on_rate() {
        assert!(ltc_word(tc(0, 0, 0, 0), FrameRate::F25)[59]);
        assert!(!ltc_word(tc(0, 0, 0, 0), FrameRate::F25)[27]);
        assert!(ltc_word(tc(0, 0, 0, 0), FrameRate::F24)[27]);
        assert!(!ltc_word(tc(0, 0, 0, 0), FrameRate::F24)[59]);
    }

    #[test]
    fn every_word_has_even_zero_count_and_round_trips() {
        for r in FrameRate::ALL {
            let mut n = 0;
            while n < r.frames_per_day() {
                let t = Timecode::from_frame_number(n, r);
                let w = ltc_word(t, r);
                assert_eq!(w.iter().filter(|b| !**b).count() % 2, 0);
                assert_eq!(&w[64..], &LTC_SYNC);
                assert_eq!(timecode_from_word(&w), (t, r.is_drop_frame()));
                n += 1_013;
            }
        }
    }
}
