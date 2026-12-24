//! Cuebo's playback core: the music of a track in memory, played to a device with LTC locked
//! to it sample by sample, and the position that MIDI timecode and Art-Net follow.

#[doc(hidden)]
pub mod block_stream;
pub mod chase;
mod core;
#[cfg(feature = "audio")]
mod device;
pub mod device_watch;
mod engine;
pub mod export;
pub mod inputs;
mod ltc_out;
mod media;
mod meter;
#[doc(hidden)]
pub mod outputs;
mod pcm_cache;
mod priority;
mod route;
mod silent;
mod slot_follow;
mod stream;
mod timemap;
mod udp;
mod units;

pub use core::{
    Command, Core, EndAction, LoadedTrack, Music, Replaced, SlotMix, Snapshot, Status, Wrap,
    MAX_WRAPS,
};
pub use cuebo_media::FileStamp;
pub use engine::system_devices;
pub use engine::{
    AuxFailure, AuxSpec, AuxState, ChaseMode, ChaseSetup, DeviceInfo, DeviceRef, Driver, Engine,
    EngineEvent, EngineStatus, InProblem, Levels, Loader, LoopRange, LtcSlot, LtcSlotState,
    LtcSlotStatus, MediaProblem, MediaReason, MusicSlotState, MusicSlotStatus, OpenDevice,
    OutputState, Problem, ReadFile, Resume, SlotLevels, TimecodeInStatus, TrackSpec,
    TransportState, MAX_LTC_SLOTS, RESYNC_FRAMES,
};
pub use inputs::{
    ltc_input_devices, mtc_input_ports, open_artnet, open_ltc, open_mtc, InputDeviceInfo,
    VIRTUAL_INPUT_NAME,
};
pub use ltc_out::{ltc_out, LtcCommand, LtcControl, LtcFeed, LtcNext, LtcRenderer, LtcTrack};
pub use media::{
    load_media, music_channels, CacheFault, Media, MediaError, MediaInfo, MusicLayout,
    MAX_TRACK_SECONDS, MEMORY_TRACK_SECONDS,
};
pub use outputs::artnet::{ArtnetConfig, ArtnetSchedule, ArtnetTarget, PacketSink};
pub use outputs::mtc::{MidiSink, MtcConfig, MtcSchedule, VIRTUAL_PORT_NAME};
pub use outputs::net::{interfaces, InterfaceInfo};
pub use outputs::osc::{
    osc_send_addresses, OscDestination, OscEvent, OscOutState, OscOutStatus, OscSink,
    MAX_OSC_DESTINATIONS, MAX_OSC_OFFSET_MS, MAX_OSC_PACKET,
};
pub use outputs::own::from_own_socket;
pub use route::{default_routing, ChannelSource, MAX_CHANNELS};
pub use slot_follow::{follow, FollowConfig, FollowReading, FollowStats, FollowTap, Follower};
pub use stream::{Preparing, StreamConfig};
pub use timemap::{Anchor, InEffect, Smoother, TimeMap};
pub use udp::UdpReader;
pub use units::{to_engine, to_track};
