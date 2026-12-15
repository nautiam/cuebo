//! Decoding LTC audio back into timecode frames.
//!
//! The decoder does not need to know the frame rate or the signal polarity. It watches for
//! level transitions and measures the distance between them: one bit-length apart means a 0,
//! two half-bit-lengths apart mean a 1. Bits are shifted into an 80-bit register, and a frame
//! is reported each time the register ends with the sync word.

use crate::ltc::word::{timecode_from_word, LTC_BITS, LTC_SYNC};
use crate::Timecode;

/// One decoded LTC frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodedFrame {
    pub timecode: Timecode,
    pub drop_frame: bool,
    /// Index (counted from the first sample ever pushed) of the first sample after the
    /// transition that ends this frame, i.e. the first sample of the next frame.
    pub end_sample: u64,
}

/// How many recent transition intervals are kept to estimate the bit length.
/// Long enough to always contain a 0 bit: the longest run of 1s in a word is the 12 in the sync word.
const INTERVAL_HISTORY: usize = 32;
/// An interval shorter than this fraction of the bit length is a half bit.
const SHORT_INTERVAL_RATIO: f32 = 0.75;
/// An interval this many times longer than every interval in the history restarts bit collection.
const RECALIBRATE_RATIO: f32 = 1.5;
/// A sample must exceed this fraction of the recent peak level to count as a level change.
const HYSTERESIS_RATIO: f32 = 0.2;
/// Signals below this level are treated as silence.
const MIN_LEVEL: f32 = 1e-4;
/// Time constant of the peak follower, in seconds.
const PEAK_DECAY_SECONDS: f32 = 0.05;

pub struct LtcDecoder {
    samples_seen: u64,
    peak: f32,
    peak_decay: f32,
    /// Current signal level: `Some(true)` is high. `None` until the first sample above the threshold.
    level: Option<bool>,
    last_transition: Option<u64>,
    intervals: [u32; INTERVAL_HISTORY],
    interval_index: usize,
    /// A half bit has been seen and its second half is expected next.
    half_bit_pending: bool,
    /// The most recent 80 bits; bit 79 is the newest.
    register: u128,
    bits_seen: u64,
}

fn sync_pattern() -> u128 {
    LTC_SYNC
        .iter()
        .enumerate()
        .fold(0, |acc, (i, bit)| acc | ((*bit as u128) << i))
}

impl LtcDecoder {
    pub fn new(sample_rate: u32) -> Self {
        LtcDecoder {
            samples_seen: 0,
            peak: 0.0,
            peak_decay: (-1.0 / (PEAK_DECAY_SECONDS * sample_rate as f32)).exp(),
            level: None,
            last_transition: None,
            intervals: [0; INTERVAL_HISTORY],
            interval_index: 0,
            half_bit_pending: false,
            register: 0,
            bits_seen: 0,
        }
    }

    /// Feeds more audio and returns the frames completed by it.
    pub fn push(&mut self, samples: &[f32]) -> Vec<DecodedFrame> {
        let mut frames = Vec::new();
        for &sample in samples {
            let index = self.samples_seen;
            self.samples_seen += 1;

            self.peak = sample.abs().max(self.peak * self.peak_decay);
            let threshold = (self.peak * HYSTERESIS_RATIO).max(MIN_LEVEL);
            let new_level = if sample > threshold {
                true
            } else if sample < -threshold {
                false
            } else {
                continue;
            };

            match self.level {
                None => self.level = Some(new_level),
                Some(level) if level != new_level => {
                    self.level = Some(new_level);
                    if let Some(frame) = self.on_transition(index) {
                        frames.push(frame);
                    }
                }
                Some(_) => {}
            }
        }
        frames
    }

    fn on_transition(&mut self, index: u64) -> Option<DecodedFrame> {
        let previous = self.last_transition.replace(index)?;
        let interval = (index - previous).min(u32::MAX as u64) as u32;

        // Until the first full-length interval arrives, the two halves of a 1 bit look like two
        // bits. An interval clearly longer than anything seen so far shows that happened (or that
        // the signal was interrupted): the bits collected until now cannot be trusted.
        let longest_so_far = *self.intervals.iter().max().unwrap_or(&0);
        if interval as f32 > longest_so_far as f32 * RECALIBRATE_RATIO {
            self.bits_seen = 0;
            self.half_bit_pending = false;
        }

        self.intervals[self.interval_index] = interval;
        self.interval_index = (self.interval_index + 1) % INTERVAL_HISTORY;
        let bit_length = *self.intervals.iter().max().unwrap_or(&interval) as f32;

        if (interval as f32) < bit_length * SHORT_INTERVAL_RATIO {
            if !self.half_bit_pending {
                self.half_bit_pending = true;
                return None;
            }
            self.half_bit_pending = false;
            self.push_bit(true, index)
        } else {
            // A full-length interval while waiting for a second half bit means we were out of
            // step; dropping the pending half realigns us.
            self.half_bit_pending = false;
            self.push_bit(false, index)
        }
    }

    fn push_bit(&mut self, bit: bool, index: u64) -> Option<DecodedFrame> {
        self.register = (self.register >> 1) | ((bit as u128) << (LTC_BITS - 1));
        self.bits_seen += 1;
        if self.bits_seen < LTC_BITS as u64 || self.register >> (LTC_BITS - 16) != sync_pattern() {
            return None;
        }

        let mut word = [false; LTC_BITS];
        for (i, slot) in word.iter_mut().enumerate() {
            *slot = (self.register >> i) & 1 == 1;
        }
        let (timecode, drop_frame) = timecode_from_word(&word);
        if !is_plausible(&word, timecode) {
            return None;
        }
        Some(DecodedFrame {
            timecode,
            drop_frame,
            end_sample: index,
        })
    }
}

/// Rejects words whose BCD digits or field values cannot be a timecode, which is how
/// a chance sync pattern in noise shows up.
fn is_plausible(word: &[bool; LTC_BITS], tc: Timecode) -> bool {
    let digit = |start: usize| (0..4).fold(0u8, |acc, i| acc | ((word[start + i] as u8) << i));
    [0usize, 16, 32, 48].iter().all(|&start| digit(start) <= 9)
        && tc.hours < 24
        && tc.minutes < 60
        && tc.seconds < 60
        && tc.frames < 30
}
