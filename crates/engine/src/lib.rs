//! Cuebo's playback core: the music of a track in memory, played to a device with LTC locked
//! to it sample by sample, and the position that MIDI timecode and Art-Net follow.

mod core;
mod media;
mod route;
mod units;

pub use core::{Command, Core, LoadedTrack, Snapshot, Status};
pub use media::{load_media, Media, MediaError, MediaInfo, MAX_TRACK_SECONDS};
pub use route::{default_routing, ChannelSource, MAX_CHANNELS};
pub use units::{to_engine, to_track};
