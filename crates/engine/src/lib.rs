//! Cuebo's playback core: the music of a track in memory, played to a device with LTC locked
//! to it sample by sample, and the position that MIDI timecode and Art-Net follow.

mod media;
mod units;

pub use media::{load_media, Media, MediaError, MediaInfo, MAX_TRACK_SECONDS};
pub use units::{to_engine, to_track};
