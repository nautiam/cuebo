//! SMPTE timecode math and wire formats (LTC, MIDI timecode, Art-Net timecode).
//!
//! This crate is pure: it performs no I/O and depends only on `std`.

pub mod artnet;
pub mod ltc;
pub mod mtc;
pub mod rate;
pub mod smpte;

pub use rate::FrameRate;
pub use smpte::{frame_at_sample, sample_at_frame, wrap_frame, Timecode, TimecodeError};
