//! Decodes audio files and computes the waveform peaks the timeline draws.

mod channels;
mod decode;
mod ltc;
mod peaks;
mod window;

pub use channels::{music_channels, MusicLayout};
pub use decode::{decode, decode_frames, probe, FramesSink, MediaError, MediaInfo, Probe};
pub use ltc::{scan_ltc, LtcHint, LtcReport, GIVE_UP_SECONDS, HINT_SECONDS};
pub use peaks::{analyze, Peaks, PEAK_BUCKET_FRAMES};
pub use window::{
    check_window, read_window, WindowError, WindowReader, MAX_WINDOW_FRAMES, PREROLL_FRAMES,
};
