//! Decodes audio files and computes the waveform peaks the timeline draws.

mod decode;
mod peaks;

pub use decode::{decode, MediaError, MediaInfo};
pub use peaks::{analyze, Peaks, PEAK_BUCKET_FRAMES};
