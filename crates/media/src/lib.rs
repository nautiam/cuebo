//! Decodes audio files and computes the waveform peaks the timeline draws.

mod channels;
mod decode;
mod peaks;

pub use channels::{music_channels, MusicLayout};
pub use decode::{decode, MediaError, MediaInfo};
pub use peaks::{analyze, Peaks, PEAK_BUCKET_FRAMES};
