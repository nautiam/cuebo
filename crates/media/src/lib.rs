//! Decodes audio files and computes the waveform peaks the timeline draws.

mod channels;
mod decode;
mod elst;
mod ltc;
mod peaks;
mod stamp;
mod window;

pub use channels::{music_channels, MusicLayout};
pub use decode::{
    decode, decode_frames, probe, CacheFault, FramesSink, MediaError, MediaInfo, Probe,
};
pub use elst::{audio_edit, Edit};
pub use ltc::{scan_ltc, LtcHint, LtcReport, GIVE_UP_SECONDS, HINT_SECONDS};
pub use peaks::{analyze, Peaks, PEAK_BUCKET_FRAMES};
pub use stamp::FileStamp;
pub use window::{
    check_window, read_window, WindowError, WindowReader, MAX_WINDOW_FRAMES, PREROLL_FRAMES,
};
