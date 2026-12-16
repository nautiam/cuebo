//! Linear timecode (LTC): the 80-bit frame word, rendering it as audio, and decoding it back.

pub mod decode;
pub mod render;
pub mod scan;
pub mod word;

pub use decode::{DecodedFrame, LtcDecoder};
pub use render::{dbfs_to_amplitude, render_ltc, DEFAULT_LTC_LEVEL_DBFS};
pub use scan::{suggest_offset, ChannelLtc, LtcRun, LtcScanner, MeasuredRate, OffsetSuggestion};
pub use word::{ltc_word, timecode_from_word, LTC_BITS, LTC_SYNC};
