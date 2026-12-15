//! Linear timecode (LTC): the 80-bit frame word, rendering it as audio, and decoding it back.

pub mod word;

pub use word::{ltc_word, timecode_from_word, LTC_BITS, LTC_SYNC};
