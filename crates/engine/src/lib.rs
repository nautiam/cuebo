//! Cuebo's playback core: the music of a track in memory, played to a device with LTC locked
//! to it sample by sample, and the position that MIDI timecode and Art-Net follow.

mod core;
#[cfg(feature = "audio")]
mod device;
mod engine;
mod media;
mod route;
mod silent;
mod timemap;
mod units;

pub use core::{Command, Core, LoadedTrack, Snapshot, Status};
pub use engine::{
    DeviceInfo, Engine, EngineEvent, EngineStatus, Levels, Loader, OpenDevice, OutputState,
    Problem, TrackSpec, TransportState,
};
pub use media::{load_media, Media, MediaError, MediaInfo, MAX_TRACK_SECONDS};
pub use route::{default_routing, ChannelSource, MAX_CHANNELS};
pub use timemap::{Anchor, Smoother, TimeMap};
pub use units::{to_engine, to_track};

/// The seam between the engine and its output devices, public so that tests can fake one.
#[doc(hidden)]
pub mod outputs {
    pub use crate::engine::{Devices, Health, Opened, Renderer};
}
