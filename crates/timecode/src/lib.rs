//! SMPTE timecode math and wire formats (LTC, MIDI timecode, Art-Net timecode).
//!
//! This crate is pure: it performs no I/O and depends only on `std`.

pub mod artnet;
pub mod artnet_in;
pub mod ltc;
pub mod mtc;
pub mod mtc_in;
pub mod rate;
pub mod smpte;

pub use artnet_in::{parse_artnet_timecode, parse_artnet_timecode_from, ArtnetTimecode};
pub use mtc_in::{MtcEvent, MtcReader, MTC_CYCLE_DELAY_QUARTERS};
pub use rate::FrameRate;
pub use smpte::{frame_at_sample, sample_at_frame, wrap_frame, Timecode, TimecodeError};
