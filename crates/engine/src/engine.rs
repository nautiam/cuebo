//! The handle the app holds. Commands go through a control thread to the audio side in order;
//! music is decoded on threads of its own; what the transport does comes back as events.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::ops::Deref;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use thread_priority::{set_current_thread_priority, ThreadPriority};
use timecode::artnet::ARTNET_PORT;
use timecode::ltc::dbfs_to_amplitude;
use timecode::FrameRate;

use cuebo_media::FileStamp;

use crate::block_stream::{BlockSource, BlockStream, Streams, Window};
use crate::chase::{ChaseConfig, ChaseState, Chaser, InputProblem, TimecodeSample, TimecodeSource};
use crate::core::{
    fit_loop, round_back, Command, Core, EndAction, LoadedTrack, Music, SlotMix, Snapshot, Status,
    MAX_OUTPUT_DELAY_MS, MAX_TAPS, SILENT_DB,
};
use crate::device_watch::{
    self, with_no_ids, DeviceNames, DeviceWatch, Found, Kind, Listed, WATCH_EVERY,
};
use crate::ltc_out::{
    ltc_out, LtcCommand, LtcControl, LtcFeed, LtcNext, LtcRenderer, LtcTrack, MUSIC_PART,
};
use crate::media::{load_media, CacheFault, Media, MediaError, MediaInfo};
use crate::meter::Meter;
use crate::outputs::artnet::{self, ArtnetConfig, PacketSink};
use crate::outputs::mtc::{self, MidiSink, MtcConfig};
use crate::outputs::net;
use crate::outputs::osc::{
    self, Counts, OscDestination, OscEvent, OscOutState, OscOutStatus, OscSink, OscTrack,
    SharedSink, MAX_OSC_DESTINATIONS, MAX_OSC_OFFSET_MS, MAX_OSC_PACKET,
};
use crate::outputs::sender::{Feed, TimecodeSender};
use crate::pcm_cache::{self, Build, CacheKey, Evicted, PcmCache};
use crate::route::{ChannelSource, MAX_CHANNELS};
use crate::silent::{Silent, HEARD_AFTER, SILENT_CHANNELS, SILENT_RATE};
use crate::slot_follow::{
    first_need, follow, plan_output_delay, DelayPlan, FollowConfig, FollowStats, FollowTap, Need,
};
use crate::stream::{Preparing, StreamConfig};
use crate::timemap::{Anchor, SeqCell, Smoother, TimeMap};
use crate::units::{to_engine, to_track};

/// A file in slot 2 or 3: always played from a cache, so its length never matters.
#[derive(Clone, Debug, PartialEq)]
pub struct AuxSpec {
    pub path: PathBuf,
    pub mix: SlotMix,
}

/// How the music of slot 2 or 3 is coming along.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AuxState {
    #[default]
    Empty,
    Preparing {
        progress: f32,
    },
    Ready,
    /// The track plays without it.
    Failed(AuxFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuxFailure {
    /// No audio in the file, or none it can play.
    NoAudio,
    Unreadable,
    Damaged,
    DiskFull,
    TooLong,
    NotStarted,
}

fn aux_failure(error: &MediaError) -> AuxFailure {
    match error {
        MediaError::Unsupported(_) | MediaError::NoAudio => AuxFailure::NoAudio,
        MediaError::Io(_) | MediaError::Cache(..) => AuxFailure::Unreadable,
        MediaError::Decode(_) | MediaError::Cancelled => AuxFailure::Damaged,
        MediaError::CacheDiskFull => AuxFailure::DiskFull,
        MediaError::TooLong { .. } | MediaError::NoLength { .. } => AuxFailure::TooLong,
    }
}

/// A track as the app describes it; positions in samples of the track's own rate.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackSpec {
    pub id: String,
    pub media: Option<PathBuf>,
    pub sample_rate: u32,
    pub frames: u64,
    pub pre_roll_samples: u64,
    pub rate: FrameRate,
    pub offset_frames: u64,
    /// Channels of the file that carry LTC, left out of the music.
    pub ltc_channels: Vec<u16>,
    pub main_gain_db: f64,
    pub aux: [Option<AuxSpec>; 2],
}

impl TrackSpec {
    fn source(&self) -> Option<Source> {
        let path = self.media.clone()?;
        let mut ltc = self.ltc_channels.clone();
        ltc.sort_unstable();
        ltc.dedup();
        Some(Source { path, ltc })
    }
}

/// What a decode depends on: the same file with other LTC channels is other music.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    path: PathBuf,
    ltc: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransportState {
    pub seq: u64,
    pub status: Status,
    pub track_id: Option<String>,
    /// While playing, the sample being heard; otherwise where the transport stands.
    pub position_samples: i64,
    pub sample_rate: u32,
    pub driver: Driver,
    /// The loop the core applied, A and B in samples of the track, B not included.
    pub loop_range: Option<(u64, u64)>,
    /// While playing, when `position_samples` reaches the ear from slot 1's device, in
    /// milliseconds since the Unix epoch on the system clock.
    pub heard_at_unix_ms: Option<f64>,
    /// A Play waits for the track's music: it plays once that is prepared, unless paused.
    pub play_pending: bool,
}

/// A–B on one track, in samples of the track; B is not played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopRange {
    pub track_id: String,
    /// The track's when it was asked for: its file may have another by the time it is loaded.
    pub sample_rate: u32,
    pub start_sample: u64,
    pub end_sample: u64,
}

/// Who moves the transport: the app's commands, or timecode coming in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    App,
    Chase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChaseMode {
    /// Timecode in is only shown.
    Follow,
    /// The transport plays, seeks and pauses with it.
    Chase,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InProblem {
    InputDevice,
    PortInUse,
    RateMismatch,
    OtherTrack { track_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimecodeInStatus {
    pub state: ChaseState,
    /// The frame coming in now, since midnight at its own rate.
    pub timecode: Option<u64>,
    pub problem: Option<InProblem>,
    /// The input device open now, under its name in the list.
    pub device: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    pub volume_db: f32,
    pub ltc_level_db: f32,
    pub ltc_muted: bool,
}

/// The peak of each output channel of one slot since the last reading.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotLevels {
    /// 1 is the music device, 2 and 3 the LTC slots.
    pub slot: u8,
    /// False on the silent clock, and for a slot whose device is not open.
    pub live: bool,
    /// Linear, one per output channel; 0 where nothing sounded.
    pub peaks: Vec<f32>,
}

/// A device as the engine asks for it: by the backend's id where there is one, else by label.
/// No PartialEq: each site picks the comparison it needs.
#[derive(Clone, Debug)]
pub struct DeviceRef {
    pub id: Option<String>,
    pub label: String,
    /// The trimmed device name the label was made from, for the passes by name. Read back from
    /// a label, a name that itself ends in "(…)" loses that part, as `parts` reads it.
    pub base: String,
}

impl DeviceRef {
    fn of(device: &OpenDevice) -> DeviceRef {
        DeviceRef {
            id: device.id.clone(),
            ..DeviceRef::from(device.name.as_str())
        }
    }
}

/// One device: by id where both have one, else by label.
fn same(a: &DeviceRef, b: &DeviceRef) -> bool {
    match (&a.id, &b.id) {
        (Some(a), Some(b)) => a == b,
        _ => a.label == b.label,
    }
}

impl From<&str> for DeviceRef {
    fn from(label: &str) -> Self {
        DeviceRef {
            id: None,
            label: label.to_string(),
            base: device_watch::parts(label).0.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    /// The backend's id with its host, "alsa:hw:CARD=X,DEV=0"; None where it would not last.
    pub id: Option<String>,
    pub channels: u16,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDevice {
    pub name: String,
    pub id: Option<String>,
    pub channels: u16,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NoDevice,
    DeviceOpen(String),
    DeviceLost(String),
    Media(MediaProblem),
    /// Not the track's: the cache could not be kept under its cap. Play goes on.
    Cache(String),
}

/// The message stays for logs and the tooltip; the page words its notice by `reason`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaProblem {
    pub message: String,
    pub reason: Option<MediaReason>,
    pub limit_seconds: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaReason {
    NoAudio,
    DiskFull,
    TooLong,
    NoLength,
    CacheRead,
    CacheTooLarge,
    CacheWrite,
}

impl MediaProblem {
    pub fn plain(message: impl Into<String>) -> MediaProblem {
        MediaProblem {
            message: message.into(),
            reason: None,
            limit_seconds: None,
        }
    }
}

impl From<&MediaError> for MediaProblem {
    fn from(error: &MediaError) -> MediaProblem {
        let (reason, limit_seconds) = match error {
            MediaError::NoAudio => (Some(MediaReason::NoAudio), None),
            MediaError::CacheDiskFull => (Some(MediaReason::DiskFull), None),
            MediaError::TooLong { limit_seconds } => {
                (Some(MediaReason::TooLong), Some(*limit_seconds))
            }
            MediaError::NoLength { limit_seconds } => {
                (Some(MediaReason::NoLength), Some(*limit_seconds))
            }
            MediaError::Cache(fault, _) => (
                Some(match fault {
                    CacheFault::Read => MediaReason::CacheRead,
                    CacheFault::TooLarge => MediaReason::CacheTooLarge,
                    CacheFault::Write => MediaReason::CacheWrite,
                }),
                None,
            ),
            MediaError::Io(_)
            | MediaError::Unsupported(_)
            | MediaError::Decode(_)
            | MediaError::Cancelled => (None, None),
        };
        MediaProblem {
            message: error.to_string(),
            reason,
            limit_seconds,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputState {
    Off,
    Running,
    Failed(String),
}

/// Slots 2 and 3: devices that play only LTC, timed by the music device.
pub const MAX_LTC_SLOTS: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LtcSlot {
    pub device: String,
    /// The backend's stored id, where Settings has one.
    pub device_id: Option<String>,
    /// Anything but `Ltc` is silent: these devices play no music.
    pub routes: Vec<ChannelSource>,
    /// Positive: the LTC is heard later.
    pub delay_ms: i32,
    /// Asked for in Settings, not played yet: the slot still plays only LTC.
    pub music: bool,
}

impl LtcSlot {
    fn device_ref(&self) -> DeviceRef {
        DeviceRef {
            id: self.device_id.clone(),
            ..DeviceRef::from(self.device.as_str())
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LtcSlotState {
    #[default]
    Off,
    Running,
    /// Not in the device list: looked for again every second.
    Lost,
    /// Listed but it would not open: tried again every second.
    Failed,
    /// The music device's own channels play its LTC.
    SameAsMusic,
    /// Set to the device slot 1 was chosen on, which is not there: slot 1's stand-in plays its
    /// LTC, as SameAsMusic, while that device is looked for.
    WithMusicInstead,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LtcSlotStatus {
    pub state: LtcSlotState,
    pub device: Option<OpenDevice>,
    /// From the last time it was open.
    pub last_channels: Option<u16>,
    /// Its music waits for the next stop: the delay slot 1 has now is not enough for it.
    pub behind: bool,
    /// Its music turned on while playing: silent until the lead has held for a moment.
    pub joining: bool,
    /// Open on another device than the one it is set to.
    pub stand_in: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MusicSlotState {
    /// On the chosen device, or on System default's.
    #[default]
    Running,
    /// The chosen device is not listed; Cuebo waits for it.
    NotConnected,
    /// Found while playing, opened, not called back yet: the music is still silent.
    Connecting,
    /// Listed but it would not open: tried again every second.
    Failed,
    /// System default, and the system has no output device.
    NoDevice,
}

/// Slot 1, the music device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicSlotStatus {
    pub state: MusicSlotState,
    /// The name Cuebo waits for; None is System default.
    pub wanted: Option<String>,
    pub last_channels: Option<u16>,
    /// Running on another device than the one chosen.
    pub stand_in: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineStatus {
    /// None: the silent clock.
    pub device: Option<OpenDevice>,
    pub problem: Option<Problem>,
    /// The track's own problem, also while a device problem is the one in `problem`.
    pub media_problem: Option<Problem>,
    /// The cache's problem, also while another one is the one in `problem`.
    pub cache_problem: Option<Problem>,
    pub mtc: OutputState,
    pub artnet: OutputState,
    pub virtual_midi: bool,
    pub timecode_in: Option<TimecodeInStatus>,
    /// One for each OSC destination.
    pub osc: Vec<OscOutStatus>,
    /// `MAX_LTC_SLOTS` of them.
    pub ltc_slots: Vec<LtcSlotStatus>,
    /// Renders played as silence because the music was not read in time, since the engine started.
    pub underruns: u64,
    pub preparing: Option<Preparing>,
    pub music_slot: MusicSlotStatus,
    /// Slots 2 and 3 of the current track.
    pub aux: [AuxState; 2],
    /// What was read for the current track: its music, then slots 2 and 3. None until the read
    /// begins, and for a file the disk could not be asked about.
    pub files: [Option<ReadFile>; 3],
    /// The music read ahead for the next track.
    pub next_file: Option<ReadFile>,
    /// How much later slot 1 plays so that the music slots keep up with it.
    pub output_delay_ms: u32,
}

/// A file, as the engine holds it: the app draws and measures this version of it.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadFile {
    pub path: PathBuf,
    pub stamp: FileStamp,
}

// A status goes out only when it changes, so its size costs little.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum EngineEvent {
    Transport(TransportState),
    Status(EngineStatus),
}

/// Decodes a file for the engine's rate; the flag asks it to give up.
/// The `&[u16]` are the channels to leave out of the music.
pub type Loader = Arc<
    dyn Fn(&Path, &[u16], u32, &AtomicBool) -> Result<(Media, MediaInfo), MediaError> + Send + Sync,
>;

const CONTROL_TICK: Duration = Duration::from_millis(10);
/// The longest one command waits for the disk, for all its files together: one the disk has not
/// told of by then is taken not to have changed.
const DISK_WAIT: Duration = Duration::from_millis(200);
/// The longest a long track's load waits for the blocks at its start.
const HEAD_WAIT: Duration = Duration::from_secs(5);
/// The longest the control thread holds a seek or a loop for its blocks; an SSD takes a few ms.
const SEEK_WAIT: Duration = Duration::from_millis(250);
/// The control thread's wait for a next track's head, read from a cache already open.
const SHARE_WAIT: Duration = Duration::from_millis(250);
/// A block of the current track that failed this many times in a row is told to the user.
const FAULT_TRIES: u32 = 3;
/// How long a failed output sends without a failure before it shows running: one that fails on and
/// off would flash its alert.
const SENDS_WELL: Duration = Duration::from_secs(5);
const PLAYING_REPORT: Duration = Duration::from_millis(50);
const COMMAND_QUEUE: usize = 1024;
/// Tracks the audio side may hand back at once; loads beyond it wait on the control thread.
const RETURN_QUEUE: usize = 64;
/// Taps going back from slot 1: at most one in flight for each slot, and room to spare.
const TAP_RETURNS: usize = 8;
/// How long a pause before closing an output may take to be heard.
const HALT_WAIT: Duration = Duration::from_millis(100);
const HALT_STALL: Duration = Duration::from_millis(50);
/// A device that has not asked for audio for this long is taken as gone.
const DEVICE_SILENCE: Duration = Duration::from_secs(2);
/// A device found while playing that has not called back by then is let go. Some take a few
/// hundred ms to start, Bluetooth among them; the silent clock runs meanwhile.
const ATTACH_WAIT: Duration = DEVICE_SILENCE;
/// Calling back with no latency told by then, it comes in without one.
const LATENCY_WAIT: Duration = Duration::from_millis(200);
const MIN_LTC_DELAY_MS: i32 = -250;
const MAX_LTC_DELAY_MS: i32 = 250;
/// Over what a music slot needs, with one callback of slot 1 on top.
const MUSIC_MARGIN: Duration = Duration::from_millis(20);
const DELAY_HYSTERESIS: Duration = Duration::from_millis(5);
/// A music slot measures what it needs over this long while stopped.
const NEED_WINDOW: Duration = Duration::from_secs(1);
const BEHIND_LEAD: Duration = Duration::from_millis(3);
const BEHIND_AFTER: Duration = Duration::from_millis(500);
const BEHIND_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(1);
/// Joining while playing, a slot fades in once it has had this much to spare for `JOIN_AFTER`.
const JOIN_LEAD: Duration = Duration::from_millis(5);
const JOIN_AFTER: Duration = Duration::from_secs(1);
const JOIN_GIVE_UP: Duration = Duration::from_secs(3);
/// Music turned off fades first; its follower and tap go once the fade is over.
const MUSIC_DETACH: Duration = Duration::from_millis(50);
/// What the tap holds besides the delays: slot 1's latency and two of its callbacks.
const TAP_RING: Duration = Duration::from_secs(2);
/// A gap this long between two ticks means the control thread itself was held up.
const CONTROL_STALL: Duration = Duration::from_millis(500);
/// Chasing, the transport is seeked again once this far off for `RESYNC_AFTER`.
pub const RESYNC_FRAMES: f64 = 2.0;
const RESYNC_AFTER: Duration = Duration::from_millis(500);
/// A seek the chase sent is not judged until it has had time to be heard.
const CHASE_SETTLE: Duration = Duration::from_millis(150);
/// A chase waiting for its music plays again every `CHASE_SETTLE`: the device is tried less often.
const CHASE_DEVICE_RETRY: Duration = Duration::from_secs(1);
/// First guess at how long after a seek is sent its sample is heard: the silent clock's lead.
const CHASE_LEAD: f64 = 0.05;
const MAX_CHASE_LEAD: f64 = 0.5;
/// Once the lead is learnt, the chase seeks again if it was this far off.
const LEARNT_RESEEK_FRAMES: f64 = 0.5;
/// This many resyncs within `RELEARN_WINDOW` say the learnt lead is wrong: it is learnt again.
const RELEARN_RESYNCS: usize = 3;
const RELEARN_WINDOW: Duration = Duration::from_secs(10);

/// What new settings do to a timecode output that may be running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Nothing,
    /// Same place, new offset: the sender relocates, the port stays.
    Refeed,
    Reopen,
}

/// Saving settings again must not touch a running output: other programs may be connected
/// to its port, and a new feed restarts what it sends.
fn output_change<K: PartialEq>(
    running: bool,
    old: Option<(bool, K, i32)>,
    new: (bool, K, i32),
) -> Change {
    match old {
        Some((true, place, offset)) if running && new.0 && place == new.1 => {
            if offset == new.2 {
                Change::Nothing
            } else {
                Change::Refeed
            }
        }
        _ => Change::Reopen,
    }
}

fn artnet_change(running: bool, old: Option<&ArtnetConfig>, new: &ArtnetConfig) -> Change {
    let key = |config: &ArtnetConfig| {
        let place = (config.interface.clone(), config.target);
        (config.enabled, place, config.offset_frames)
    };
    output_change(running, old.map(key), key(new))
}

fn mtc_change(running: bool, old: Option<&MtcConfig>, new: &MtcConfig) -> Change {
    let key = |config: &MtcConfig| (config.enabled, config.port.clone(), config.offset_frames);
    output_change(running, old.map(key), key(new))
}

/// Finds a device that stopped asking for audio.
struct Watchdog {
    callbacks: u64,
    moved_at: Instant,
    ticked_at: Instant,
}

impl Watchdog {
    fn new(now: Instant) -> Self {
        Watchdog {
            callbacks: 0,
            moved_at: now,
            ticked_at: now,
        }
    }

    fn check(&mut self, callbacks: u64, now: Instant) -> bool {
        let stalled = now.saturating_duration_since(self.ticked_at) > CONTROL_STALL;
        self.ticked_at = now;
        if callbacks != self.callbacks || stalled {
            self.callbacks = callbacks;
            self.moved_at = now;
            return false;
        }
        now.saturating_duration_since(self.moved_at) >= DEVICE_SILENCE
    }
}

/// What the audio side publishes after every render, read without locks.
pub(crate) struct Shared {
    pub(crate) map: Arc<TimeMap>,
    snapshot: SeqCell<14>,
    /// Taps freed on the audio thread for want of room to send them back: a bug if not 0.
    tap_overflows: AtomicU64,
    /// Taps the core writes, after the last render.
    live_taps: AtomicU64,
}

/// A Loop sent with a span: for the track numbered `loads`, applied once the audio side has taken
/// `commands` commands.
#[derive(Clone, Copy)]
struct LoopSent {
    loads: u64,
    commands: u64,
    span: (i64, i64),
}

/// The transport as the audio side left it, with how many loads and commands it has applied.
#[derive(Clone, Copy)]
struct Applied {
    snapshot: Snapshot,
    loads: u64,
    commands: u64,
    /// Changes queued so far: the end of a track queues one without a command.
    records: u64,
    /// When the end of the last render before this snapshot is heard. Read with it: the map's
    /// can be a render later (#74). Read only from the published state: a recorded change's is
    /// the render before it.
    until: u64,
}

impl Shared {
    fn new() -> Shared {
        Shared {
            map: Arc::default(),
            snapshot: SeqCell::new([0; 14]),
            tap_overflows: AtomicU64::new(0),
            live_taps: AtomicU64::new(0),
        }
    }

    fn publish(&self, applied: Applied) {
        let Applied {
            snapshot,
            loads,
            commands,
            records,
            until,
        } = applied;
        let status = match snapshot.status {
            Status::Stopped => 0,
            Status::Playing => 1,
            Status::Paused => 2,
        };
        let (looping, a, b) = snapshot
            .loop_span
            .map_or((0, 0, 0), |(a, b)| (1, a as u64, b as u64));
        self.snapshot.write([
            snapshot.seq,
            status,
            snapshot.position as u64,
            snapshot.generation,
            snapshot.advances,
            loads,
            commands,
            looping,
            a,
            b,
            snapshot.output_delay as u64,
            u64::from(snapshot.drained),
            records,
            until,
        ]);
    }

    fn read(&self) -> Applied {
        let [seq, status, position, generation, advances, loads, commands, looping, a, b, delay, drained, records, until] =
            self.snapshot.read();
        let status = match status {
            1 => Status::Playing,
            2 => Status::Paused,
            _ => Status::Stopped,
        };
        Applied {
            snapshot: Snapshot {
                seq,
                status,
                position: position as i64,
                generation,
                advances,
                loop_span: (looping == 1).then_some((a as i64, b as i64)),
                output_delay: delay as usize,
                drained: drained == 1,
            },
            loads,
            commands,
            records,
            until,
        }
    }
}

/// The audio side, run by the device callback or the silent clock.
pub struct Renderer {
    core: Core,
    commands: HeapCons<Command>,
    returns: HeapProd<Arc<LoadedTrack>>,
    /// Every state a command or the end leads to, so none is missed between two reports.
    changes: HeapProd<Applied>,
    tap_returns: HeapProd<Box<FollowTap>>,
    shared: Arc<Shared>,
    /// The number of the track playing: every Load and Next numbers the track it carries.
    loads: u64,
    numbered: u64,
    /// The number of the next track, if one is set.
    pending: Option<u64>,
    applied: u64,
    records: u64,
    until: u64,
}

impl Renderer {
    /// `heard_at`: when the first frame of `out` reaches the listener, in nanoseconds from the
    /// engine's epoch.
    pub fn render(&mut self, out: &mut [f32], heard_at: u64) {
        let (line, line_loads) = (self.core.snapshot(), self.loads);
        while let Some(command) = self.commands.try_pop() {
            self.applied += 1;
            match &command {
                Command::Load { .. } => {
                    self.numbered += 1;
                    self.loads = self.numbered;
                    self.pending = None;
                }
                Command::Next { track, .. } => {
                    self.numbered += 1;
                    self.pending = track.as_ref().map(|_| self.numbered);
                }
                _ => {}
            }
            // Meant for the track before a switch the control side has not seen yet.
            if matches!(
                command,
                Command::Loop { loads, .. } | Command::SlotMix { loads, .. } if loads != self.loads
            ) {
                continue;
            }
            let command = match command {
                Command::Tap { slot, tap } if slot >= MAX_TAPS => {
                    if let Some(tap) = tap {
                        tap_back(&mut self.tap_returns, &self.shared, tap);
                    }
                    debug_assert!(false, "a tap for slot {slot}");
                    continue;
                }
                Command::Attach { loads, track } if loads != self.loads => {
                    let _ = self.returns.try_push(track);
                    continue;
                }
                command => command,
            };
            let transport = !matches!(command, Command::Routing(_) | Command::Gains { .. });
            // Room is kept for every track sent, so no track is freed here.
            for old in self.core.apply(command).into_iter().flatten() {
                let _ = self.returns.try_push(old);
            }
            for tap in self.core.take_released_taps() {
                tap_back(&mut self.tap_returns, &self.shared, tap);
            }
            if transport {
                self.record();
            }
        }
        self.core.settle_delay();
        let wire = heard_at;
        let advances = self.core.snapshot().advances;
        self.core.land_seek(wire);
        let before = self.core.snapshot();
        // A landing past the end goes on into the next track before anything is published.
        let landed_on = before.advances != advances;
        if landed_on {
            self.loads = self.pending.take().unwrap_or(self.loads);
        }
        let rate = u64::from(self.core.engine_rate().max(1));
        // What is rendered now is heard the output delay later.
        let heard_at = wire + before.output_delay as u64 * 1_000_000_000 / rate;
        // A loop set behind the playhead does not stop it.
        let loop_end = |at: Snapshot| at.loop_span.map(|(_, b)| b).filter(|&b| at.position < b);
        if line.status == Status::Playing && before.generation != line.generation {
            // Where the line ends: what comes after it does not say, nor does the time since the
            // buffer before when the device stood.
            self.shared.map.publish_in_loop(
                Anchor {
                    position: line.position,
                    at_nanos: heard_at,
                    playing: true,
                    generation: line.generation,
                    loads: line_loads,
                },
                loop_end(line),
            );
        }
        self.shared.map.publish_in_loop(
            Anchor {
                position: before.position,
                at_nanos: heard_at,
                playing: before.status == Status::Playing,
                generation: before.generation,
                loads: self.loads,
            },
            loop_end(before),
        );
        self.core.render_heard(out, wire);
        if let Some(old) = self.core.take_released() {
            let _ = self.returns.try_push(old);
        }
        let after = self.core.snapshot();
        if after.advances != before.advances {
            self.loads = self.pending.take().unwrap_or(self.loads);
        }
        // Each jump inside the buffer has its anchor, read by its time (`TimeMap::read_at`); a
        // switch's or a stop's is published as the next buffer's would be, only at its own frame.
        // One end and one `loads` for all: a buffer has loop jumps or a switch, never both; a
        // stop or hold comes last.
        let loop_end = after.loop_span.map(|(_, b)| b);
        for wrap in self.core.wraps() {
            let anchor = Anchor {
                position: wrap.position,
                at_nanos: heard_at + wrap.frames as u64 * 1_000_000_000 / rate,
                playing: wrap.playing,
                generation: wrap.generation,
                loads: self.loads,
            };
            if !wrap.playing {
                // Stopped at the end, past a loop it may have played behind.
                self.shared.map.publish_in_loop(anchor, None);
            } else if wrap.next_track {
                self.shared.map.publish_in_loop(anchor, loop_end);
            } else {
                self.shared.map.publish_wrap(anchor, loop_end);
            }
        }
        // After the jumps: a reader told this buffer rendered must find their anchors (#67).
        let frames = (out.len() / self.core.channels().max(1)) as u64;
        self.until = heard_at + frames * 1_000_000_000 / rate;
        self.shared.map.rendered_until(self.until);
        if landed_on || after.status != before.status || after.advances != before.advances {
            self.record();
        }
        self.shared.publish(self.applied_now());
        self.shared
            .live_taps
            .store(self.core.live_taps() as u64, Ordering::Relaxed);
    }

    fn applied_now(&self) -> Applied {
        Applied {
            snapshot: self.core.snapshot(),
            loads: self.loads,
            commands: self.applied,
            records: self.records,
            until: self.until,
        }
    }

    fn record(&mut self) {
        self.records += 1;
        // When full the control thread is far behind and reports the latest state instead.
        let _ = self.changes.try_push(self.applied_now());
    }
}

/// How a device stream is doing, told by its callbacks.
#[derive(Default)]
pub struct Health {
    callbacks: AtomicU64,
    xruns: AtomicU64,
    lost: Mutex<Option<String>>,
    // 0: not told yet.
    latency_nanos: AtomicU64,
    block_frames: AtomicU64,
    latency_guessed: AtomicBool,
    invalidated: Mutex<Option<String>>,
}

impl Health {
    pub fn callback(&self) {
        self.callbacks.fetch_add(1, Ordering::Relaxed);
    }

    pub fn xrun(&self) {
        self.xruns.fetch_add(1, Ordering::Relaxed);
    }

    /// How long after a callback its first frame is heard, and how many frames it asked for.
    pub fn note_latency(&self, nanos: u64, frames: usize) {
        self.note(nanos, frames, false);
    }

    /// The device told nothing: one buffer is the guess.
    pub fn note_guessed_latency(&self, nanos: u64, frames: usize) {
        self.note(nanos, frames, true);
    }

    fn note(&self, nanos: u64, frames: usize, guessed: bool) {
        if nanos == 0 || frames == 0 {
            return;
        }
        self.latency_nanos.store(nanos, Ordering::Relaxed);
        self.block_frames.store(frames as u64, Ordering::Relaxed);
        self.latency_guessed.store(guessed, Ordering::Relaxed);
    }

    pub fn latency_reported(&self) -> bool {
        !self.latency_guessed.load(Ordering::Relaxed)
    }

    pub fn latency(&self) -> Option<(u64, usize)> {
        let nanos = self.latency_nanos.load(Ordering::Relaxed);
        let frames = self.block_frames.load(Ordering::Relaxed);
        (nanos > 0 && frames > 0).then_some((nanos, frames as usize))
    }

    /// The device is gone; the first reason given is kept.
    pub fn lose(&self, why: String) {
        lock(&self.lost).get_or_insert(why);
    }

    pub fn callbacks(&self) -> u64 {
        self.callbacks.load(Ordering::Relaxed)
    }

    pub fn xruns(&self) -> u64 {
        self.xruns.load(Ordering::Relaxed)
    }

    fn lost(&self) -> Option<String> {
        lock(&self.lost).clone()
    }

    /// The stream must be opened again: its config changed, or the system default moved.
    pub fn invalidate(&self, why: String) {
        lock(&self.invalidated).get_or_insert(why);
    }

    fn invalidated(&self) -> Option<String> {
        lock(&self.invalidated).clone()
    }
}

/// A device playing: dropping `stream` closes it.
pub struct Opened {
    pub info: OpenDevice,
    pub health: Arc<Health>,
    pub stream: Box<dyn Any>,
}

/// Where the sound can go. `make` builds the audio side once the rate and channel count are
/// known, and the device runs it.
pub trait Devices: Send + Sync {
    fn list(&self) -> Vec<DeviceInfo>;
    /// `None` is the system default.
    fn open(
        &self,
        device: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem>;

    fn open_ltc(
        &self,
        device: &DeviceRef,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
        let _ = (epoch, make);
        Err(no_device_named(&device.label))
    }

    /// Names and ids only, for the device watch; it never opens or reads configs.
    fn outputs(&self) -> Vec<(String, Option<String>)> {
        self.list()
            .into_iter()
            .map(|device| (device.name, None))
            .collect()
    }

    /// `outputs` with each one's stored id.
    fn outputs_with_ids(&self) -> Vec<Listed> {
        with_no_ids(self.outputs())
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        Vec::new()
    }

    fn default_output(&self) -> Option<String> {
        self.list()
            .into_iter()
            .find(|device| device.is_default)
            .map(|device| device.name)
    }
}

#[cfg(not(feature = "audio"))]
struct NoDevices;

#[cfg(not(feature = "audio"))]
impl Devices for NoDevices {
    fn list(&self) -> Vec<DeviceInfo> {
        Vec::new()
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        _: Instant,
        _: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        Err(Problem::NoDevice)
    }
}

struct Names(Arc<dyn Devices>);

impl DeviceNames for Names {
    fn outputs(&self) -> Vec<(String, Option<String>)> {
        self.0.outputs()
    }

    fn outputs_with_ids(&self) -> Vec<Listed> {
        self.0.outputs_with_ids()
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        self.0.inputs()
    }

    fn default_output(&self) -> Option<String> {
        self.0.default_output()
    }
}

const NOT_NAMED: &str = "no output device is named";

/// The error a [`Devices`] returns for a name it does not list, so the engine waits for it.
pub fn no_device_named(name: &str) -> Problem {
    Problem::DeviceOpen(format!("{NOT_NAMED} {name}"))
}

/// An open that failed because the device is not there, so listing it again tells nothing.
fn not_listed(problem: &Problem) -> bool {
    match problem {
        Problem::NoDevice => true,
        Problem::DeviceOpen(why) => why.starts_with(NOT_NAMED),
        _ => false,
    }
}

/// The machine's own devices, or none without the `audio` feature.
pub fn system_devices() -> Arc<dyn Devices> {
    #[cfg(feature = "audio")]
    return Arc::new(crate::device::Cpal);
    #[cfg(not(feature = "audio"))]
    return Arc::new(NoDevices);
}

/// The control thread's ends of the queues to one audio side.
struct Link {
    shared: Arc<Shared>,
    meter: Arc<Meter>,
    commands: HeapProd<Command>,
    returns: HeapCons<Arc<LoadedTrack>>,
    changes: HeapCons<Applied>,
    tap_returns: HeapCons<Box<FollowTap>>,
}

impl Link {
    /// The core starts with `delay_nanos` of output delay, and the snapshot says so before
    /// its first callback: a new link is no change of the delay.
    fn new(rate: u32, channels: usize, delay_nanos: u64) -> (Link, Renderer) {
        let shared = Arc::new(Shared::new());
        let (commands, audio_commands) = HeapRb::<Command>::new(COMMAND_QUEUE).split();
        let (audio_returns, returns) = HeapRb::<Arc<LoadedTrack>>::new(RETURN_QUEUE).split();
        let (audio_changes, changes) = HeapRb::<Applied>::new(COMMAND_QUEUE).split();
        let (audio_taps, tap_returns) = HeapRb::<Box<FollowTap>>::new(TAP_RETURNS).split();
        let meter = Arc::new(Meter::new(channels.max(1)));
        let mut core = Core::new(rate, channels).with_output_delay(delay_frames(delay_nanos, rate));
        core.set_meter(meter.clone());
        shared.publish(Applied {
            snapshot: core.snapshot(),
            loads: 0,
            commands: 0,
            records: 0,
            until: u64::MAX,
        });
        let renderer = Renderer {
            core,
            commands: audio_commands,
            returns: audio_returns,
            changes: audio_changes,
            tap_returns: audio_taps,
            shared: shared.clone(),
            loads: 0,
            numbered: 0,
            pending: None,
            applied: 0,
            records: 0,
            until: u64::MAX,
        };
        let link = Link {
            shared,
            meter,
            commands,
            returns,
            changes,
            tap_returns,
        };
        (link, renderer)
    }
}

fn tap_back(returns: &mut HeapProd<Box<FollowTap>>, shared: &Shared, tap: Box<FollowTap>) {
    if returns.try_push(tap).is_err() {
        shared.tap_overflows.fetch_add(1, Ordering::Relaxed);
        debug_assert!(false, "no room to send a tap back");
    }
}

/// What the audio side may hand back always has room to go.
fn has_room(command: &Command, outstanding: usize, taps_outstanding: usize) -> bool {
    match command {
        Command::Load { track: Some(_), .. }
        | Command::Next { track: Some(_), .. }
        | Command::Retime { .. }
        | Command::Attach { .. } => outstanding < RETURN_QUEUE,
        Command::Tap { tap: Some(_), .. } => taps_outstanding < TAP_RETURNS,
        _ => true,
    }
}

fn max_chase_lead(delay_nanos: u64) -> f64 {
    MAX_CHASE_LEAD + delay_nanos as f64 / 1e9
}

/// Where a run on came from, for a core to land back on: only one heard running has a past; a
/// seek asked or a chase has none.
fn past_of(run: Option<(i64, bool)>, came: i64) -> Option<i64> {
    run.is_some_and(|(_, ran)| ran).then_some(came)
}

/// When a chase's seek taken `lead` ahead of `now` is heard.
fn chase_heard(now: Instant, lead: f64) -> Instant {
    now + Duration::from_secs_f64(lead.max(0.0))
}

/// What to show next, when it is not what is `shown`. `well_since`: since when a sender shown
/// failed has not failed.
fn next_shown<T: Send + 'static>(
    sender: Option<&TimecodeSender<T>>,
    shown: &OutputState,
    well_since: &mut Option<Instant>,
) -> Option<OutputState> {
    let state = match sender?.failed() {
        Some(why) => {
            *well_since = None;
            OutputState::Failed(why)
        }
        None if *shown == OutputState::Running => return None,
        None if well_since.get_or_insert_with(Instant::now).elapsed() < SENDS_WELL => return None,
        None => OutputState::Running,
    };
    (state != *shown).then_some(state)
}

/// A failing sender is kept to come back on its own: the same settings saved again reopen it.
fn sending<T: Send + 'static>(sender: Option<&TimecodeSender<T>>) -> bool {
    sender.is_some_and(|sender| sender.failed().is_none())
}

/// The music is heard later or sooner by as much as the delay moved.
fn shifted_lead(lead: f64, from_nanos: u64, to_nanos: u64) -> f64 {
    let moved = (to_nanos as f64 - from_nanos as f64) / 1e9;
    (lead + moved).clamp(0.0, max_chase_lead(to_nanos))
}

fn delay_frames(nanos: u64, rate: u32) -> usize {
    (u128::from(nanos) * u128::from(rate) / 1_000_000_000) as usize
}

enum Output {
    Silent(Silent),
    Device(Opened),
}

/// Slot 1's device found while the transport runs, open beside the clock that runs: that one
/// keeps the time of every output until this one calls back.
struct Incoming {
    device: Opened,
    link: Link,
    rate: u32,
    since: Instant,
    /// LTC slots let go for it, to open again if it is let go.
    freed: Vec<usize>,
}

/// An LTC device playing: dropping it closes the stream.
struct LtcOut {
    opened: Opened,
    control: LtcControl,
    meter: Arc<Meter>,
    watch: Watchdog,
    music: Option<MusicLink>,
    routes: [ChannelSource; MAX_CHANNELS],
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum MusicPhase {
    /// Quiet: it sounds from the next Play.
    Ready,
    /// Opened or turned on while playing, muted until it has room.
    Joining {
        since: Instant,
        good_since: Option<Instant>,
    },
    In,
    /// Muted until the next stop.
    Behind,
}

/// A slot's follower of slot 1, and what the control thread makes of it.
struct MusicLink {
    stats: Arc<FollowStats>,
    /// The tap's frames skipped on a full ring: its holes are no fault of the slot.
    dropped: Arc<AtomicU64>,
    dropped_seen: u64,
    restarts_seen: u64,
    restart_times: VecDeque<Instant>,
    phase: MusicPhase,
    /// Its need was known when the delay was last planned, while quiet.
    planned: bool,
    /// What the follower was last told.
    on: bool,
    /// When it was last told to fade out.
    muted_at: Option<Instant>,
    low_since: Option<Instant>,
    /// While behind and playing, each clean reading's least lead, over the last `BEHIND_AFTER`.
    dips: VecDeque<(Instant, f64)>,
    /// The least lead, in nanoseconds, since it began, under the applied delay it began with.
    window: Option<(Instant, f64, u64)>,
    off_at: Option<Instant>,
}

impl MusicLink {
    fn new(stats: Arc<FollowStats>, dropped: Arc<AtomicU64>, phase: MusicPhase) -> MusicLink {
        MusicLink {
            stats,
            dropped,
            dropped_seen: 0,
            restarts_seen: 0,
            restart_times: VecDeque::with_capacity(BEHIND_RESTARTS),
            planned: false,
            on: matches!(phase, MusicPhase::Ready | MusicPhase::In),
            phase,
            muted_at: None,
            low_since: None,
            dips: VecDeque::new(),
            window: None,
            off_at: None,
        }
    }

    /// A tick while playing: whether its lead, holes and restarts put it behind, or let it in.
    fn playing_tick(
        &mut self,
        now: Instant,
        lead: Option<f64>,
        hole: bool,
        restarts: u64,
        own_fault: bool,
        delay_ready: bool,
    ) {
        if own_fault {
            for _ in 0..restarts.min(BEHIND_RESTARTS as u64) {
                if self.restart_times.len() == BEHIND_RESTARTS {
                    self.restart_times.pop_front();
                }
                self.restart_times.push_back(now);
            }
        }
        while self
            .restart_times
            .front()
            .is_some_and(|at| now >= *at + RESTART_WINDOW)
        {
            self.restart_times.pop_front();
        }
        let hole = own_fault && hole && restarts > 0;
        match lead {
            Some(lead) if lead < BEHIND_LEAD.as_nanos() as f64 => {
                self.low_since.get_or_insert(now);
            }
            Some(_) => self.low_since = None,
            None => {}
        }
        let was = self.phase;
        self.phase = match self.phase {
            MusicPhase::Ready if self.planned && delay_ready => MusicPhase::In,
            MusicPhase::Ready => MusicPhase::Joining {
                since: now,
                good_since: None,
            },
            MusicPhase::In
                if hole
                    || self.restart_times.len() >= BEHIND_RESTARTS
                    || self.low_since.is_some_and(|at| now >= at + BEHIND_AFTER) =>
            {
                MusicPhase::Behind
            }
            MusicPhase::Joining { since, good_since } => {
                let good_since = match lead {
                    Some(lead) if lead >= JOIN_LEAD.as_nanos() as f64 => {
                        Some(good_since.unwrap_or(now))
                    }
                    Some(_) => None,
                    None => good_since,
                };
                if good_since.is_some_and(|at| now >= at + JOIN_AFTER) {
                    MusicPhase::In
                } else if now >= since + JOIN_GIVE_UP {
                    MusicPhase::Behind
                } else {
                    MusicPhase::Joining { since, good_since }
                }
            }
            phase => phase,
        };
        // What it went through to get in is not held against it once in.
        if self.phase == MusicPhase::In && was != MusicPhase::In {
            self.restart_times.clear();
            self.low_since = None;
        }
    }

    fn muted(&mut self, now: Instant) {
        self.on = false;
        self.muted_at = Some(now);
    }

    /// Cut before its fade-out is heard, the music clicks; a slow device renders the fade up
    /// to two of its callbacks later.
    fn detach_due(&self, now: Instant, block: Duration) -> bool {
        self.off_at.is_some()
            && !self.on
            && self
                .muted_at
                .is_some_and(|at| now >= at + MUSIC_DETACH + 2 * block)
    }

    /// While behind and playing: the delay it needs, in nanoseconds, once readings of its own
    /// fault span `BEHIND_AFTER`, from the best lead over that time.
    fn behind_need(
        &mut self,
        now: Instant,
        lead: Option<f64>,
        own_fault: bool,
        applied: f64,
    ) -> Option<f64> {
        // Short of room, its ring runs dry at every tick: holes are what it measures, so only
        // the tap's own drops are left out.
        if let Some(lead) = lead.filter(|_| own_fault) {
            // A span with no reading of its own in it is not one dip.
            if self
                .dips
                .back()
                .is_some_and(|(at, _)| now >= *at + BEHIND_AFTER)
            {
                self.dips.clear();
            }
            self.dips.push_back((now, lead));
        }
        let lasting = self
            .dips
            .front()
            .zip(self.dips.back())
            .is_some_and(|((first, _), (last, _))| *last >= *first + BEHIND_AFTER);
        while self
            .dips
            .get(1)
            .is_some_and(|(at, _)| now >= *at + BEHIND_AFTER)
        {
            self.dips.pop_front();
        }
        lasting.then(|| {
            let best = self
                .dips
                .iter()
                .map(|(_, lead)| *lead)
                .fold(f64::MIN, f64::max);
            applied - best
        })
    }

    fn wants_on(&self) -> bool {
        self.off_at.is_none() && matches!(self.phase, MusicPhase::Ready | MusicPhase::In)
    }
}

/// The delay a music slot needs, kept while it and slot 1 stay on their devices.
#[derive(Clone, Debug)]
struct KeptNeed {
    nanos: f64,
    /// Slot 1's device and its reported latency when the need was last set.
    music: Option<String>,
    latency_1: u64,
    delay_ms: i32,
}

/// More delay than planned only adds lead.
fn delay_in_place(applied: usize, planned: usize) -> bool {
    applied >= planned
}

/// `first` is the need from the reported latencies, with slot 1's latency.
fn keep_need(
    need: &mut Option<KeptNeed>,
    first: Option<(f64, u64)>,
    music: &Option<String>,
    delay_ms: i32,
) {
    // First, so that a `first` already under the new delay is not moved by it again.
    if let Some(kept) = need {
        // Heard later, the slot has that much more of slot 1 to spare.
        kept.nanos -= f64::from(delay_ms - kept.delay_ms) * 1e6;
        kept.delay_ms = delay_ms;
    }
    if let Some((first, latency_1)) = first {
        match need {
            None => {
                *need = Some(KeptNeed {
                    nanos: first,
                    music: music.clone(),
                    latency_1,
                    delay_ms,
                });
            }
            // What it measured was against the old device's latency.
            Some(kept) if kept.music != *music => {
                let moved = kept.latency_1 as f64 - latency_1 as f64;
                kept.nanos = (kept.nanos + moved).max(first);
                kept.music.clone_from(music);
                kept.latency_1 = latency_1;
            }
            Some(_) => {}
        }
    }
}

#[derive(Default)]
struct Slot {
    wanted: Option<LtcSlot>,
    out: Option<LtcOut>,
    state: LtcSlotState,
    last_channels: Option<u16>,
    invalidated_at: Option<Instant>,
    /// A full command queue dropped something: configure again on the next tick.
    unsent: bool,
    need: Option<KeptNeed>,
    /// With the music instead, a twin the watch offered: not to be offered again.
    turned_down: Option<DeviceRef>,
}

impl Slot {
    fn plays_music(&self) -> bool {
        // With no music route it plays nothing, so it must not delay everything else; routes
        // saved for a device with more channels than this one are not heard either.
        let channels = self
            .out
            .as_ref()
            .map(|out| usize::from(out.opened.info.channels))
            .or(self.last_channels.map(usize::from))
            .unwrap_or(MAX_CHANNELS);
        self.wanted.as_ref().is_some_and(|wanted| {
            wanted.music
                && wanted
                    .routes
                    .iter()
                    .take(channels)
                    .copied()
                    .any(carries_music)
        }) && !self.with_music()
    }

    fn with_music(&self) -> bool {
        matches!(
            self.state,
            LtcSlotState::SameAsMusic | LtcSlotState::WithMusicInstead
        )
    }

    fn behind(&self) -> bool {
        self.out
            .as_ref()
            .and_then(|out| out.music.as_ref())
            .is_some_and(|music| music.phase == MusicPhase::Behind && music.off_at.is_none())
    }

    fn joining(&self) -> bool {
        self.out
            .as_ref()
            .and_then(|out| out.music.as_ref())
            .is_some_and(|music| {
                matches!(music.phase, MusicPhase::Joining { .. }) && music.off_at.is_none()
            })
    }
}

fn carries_music(route: ChannelSource) -> bool {
    matches!(
        route,
        ChannelSource::Left | ChannelSource::Right | ChannelSource::Mono
    )
}

fn ltc_routes(routes: &[ChannelSource], music: bool) -> [ChannelSource; MAX_CHANNELS] {
    let mut map = [ChannelSource::Mute; MAX_CHANNELS];
    for (slot, route) in map.iter_mut().zip(routes) {
        let kept = match route {
            ChannelSource::Ltc => true,
            ChannelSource::Left | ChannelSource::Right | ChannelSource::Mono => music,
            _ => false,
        };
        if kept {
            *slot = *route;
        }
    }
    map
}

/// One callback of the device, once it reports one.
fn block_period(opened: &Opened) -> Duration {
    let rate = u64::from(opened.info.sample_rate.max(1));
    let frames = opened
        .health
        .latency()
        .map_or(0, |(_, frames)| frames as u64);
    Duration::from_nanos(frames * 1_000_000_000 / rate)
}

/// Sent again on a later tick when the queue is full.
fn tell_music(out: &mut LtcOut, now: Instant) {
    if let Some(music) = &mut out.music {
        let on = music.wants_on();
        if on != music.on && out.control.send(LtcCommand::Music(on)) {
            if on {
                music.on = true;
            } else {
                music.muted(now);
            }
        }
    }
}

fn valid_delay_ms(delay: i32) -> i32 {
    if (MIN_LTC_DELAY_MS..=MAX_LTC_DELAY_MS).contains(&delay) {
        delay
    } else {
        0
    }
}

/// Rounded up, so a new core built with it at the same rate applies the same frames.
fn frames_nanos(frames: usize, rate: u32) -> u64 {
    (frames as u128 * 1_000_000_000).div_ceil(u128::from(rate.max(1))) as u64
}

/// Where an edited track goes on once it is loaded again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resume {
    pub position_samples: i64,
    pub play: bool,
}

enum Message {
    Load(u64, Option<TrackSpec>, Option<Box<(TrackSpec, EndAction)>>),
    /// The resume with its seek's number.
    Edit(
        u64,
        TrackSpec,
        Option<Box<(TrackSpec, EndAction)>>,
        Option<(Resume, u64)>,
    ),
    Play(u64),
    /// When it was pressed.
    Pause(u64, Instant),
    /// With the seek's number, to tell whether a newer one is queued.
    Seek(u64, i64, u64),
    ReturnToStart(u64, bool),
    Routing([ChannelSource; MAX_CHANNELS]),
    Levels(Levels),
    SetDevice(Option<DeviceRef>, Sender<()>),
    Next(Option<TrackSpec>, EndAction),
    Mtc(MtcConfig, Option<Box<dyn MidiSink>>),
    MidiPorts(Vec<String>),
    Artnet(ArtnetConfig, Option<Box<dyn PacketSink>>),
    Osc(OscSetup, Option<Box<dyn OscSink>>),
    OscEvents(String, Vec<OscEvent>),
    OscState(Option<Vec<u8>>),
    TimecodeIn(Option<ChaseSetup>),
    ChaseSettings(ChaseConfig, ChaseMode),
    CloseTimecodeIn(Sender<()>),
    StopChasing,
    Loop(Option<LoopRange>),
    SlotMix(String, [SlotMix; 3], u64),
    OutputDelay(u64),
    Tracks(Vec<TrackSpec>),
    LtcSlots(Vec<Option<LtcSlot>>),
    DeviceFound(Found),
    Preparing {
        id: u64,
        progress: f32,
    },
    Loaded {
        id: u64,
        result: Result<(Music, MediaInfo), MediaError>,
    },
    Shutdown,
}

struct OscSetup {
    enabled: bool,
    muted: bool,
    destinations: Vec<OscDestination>,
}

struct OscOut {
    sender: TimecodeSender<OscTrack>,
    sink: SharedSink,
    counts: Arc<[Counts]>,
    opened: Vec<bool>,
}

pub type ChaseSetup = (Box<dyn TimecodeSource>, ChaseConfig, ChaseMode);

struct Public {
    state: Mutex<TransportState>,
    status: Mutex<EngineStatus>,
    meters: Mutex<Vec<SlotMeter>>,
    caches: Mutex<Caches>,
    streams: Arc<Streams>,
    /// May change while the engine runs.
    cache_cap: AtomicU64,
    /// Why the cache is over its cap, from the last eviction; gone after one that works.
    trouble: Mutex<Option<String>>,
    /// Counts changes of `trouble`, for the control thread to see at a glance.
    troubled: AtomicU64,
    /// Seeks sent: one that waits gives up once a newer one is queued.
    seeks: AtomicU64,
    /// The same for slot mixes, which come one after another while an offset is dragged.
    slot_mixes: AtomicU64,
    /// Slot 1's core's taps, as the control thread last saw them.
    live_taps: AtomicU64,
    retired_maps: AtomicU64,
    /// The silent clock's longest wake past its tick, in nanoseconds, since the engine started.
    silent_late_ns: Arc<AtomicU64>,
}

/// The caches eviction leaves.
#[derive(Default)]
struct Caches {
    /// Open for a track. One is never made again while open, which Windows would refuse anyway.
    held: Vec<Weak<PcmCache>>,
    /// A loading thread is opening or making these.
    pending: Vec<PathBuf>,
    /// The next track's, which may not be open yet: its source, as finding the key reads the
    /// disk, which the control thread must not.
    wanted: Vec<(Source, u32)>,
}

enum Claim<'a> {
    Held(Arc<PcmCache>),
    /// This thread opens or makes it.
    Free(Pending<'a>),
}

enum Reading {
    Own(Arc<Meter>),
    /// The slot plays on the music device: it reads what slot 1 reads.
    Music,
    /// Not open: this many channels, all silent.
    Closed(usize),
}

struct SlotMeter {
    slot: u8,
    live: bool,
    reading: Reading,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Engine {
    messages: Sender<Message>,
    public: Arc<Public>,
    devices: Arc<dyn Devices>,
    stream: StreamConfig,
    control: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts on the silent clock.
    pub fn start(events: impl Fn(EngineEvent) + Send + 'static) -> Engine {
        Engine::start_with(Arc::new(load_media), events)
    }

    pub fn start_with(loader: Loader, events: impl Fn(EngineEvent) + Send + 'static) -> Engine {
        Engine::start_with_devices(
            loader,
            system_devices(),
            StreamConfig::in_memory_only(),
            events,
        )
    }

    pub fn start_with_devices(
        loader: Loader,
        devices: Arc<dyn Devices>,
        stream: StreamConfig,
        events: impl Fn(EngineEvent) + Send + 'static,
    ) -> Engine {
        let (messages, inbox) = mpsc::channel();
        let public = Arc::new(Public::new(stream.cache_cap_bytes));
        let status = lock(&public.status).clone();
        let parts = Parts {
            loader,
            events: Box::new(events),
            messages: messages.clone(),
            inbox,
            public: public.clone(),
            devices: devices.clone(),
            status,
            stream: stream.clone(),
        };
        // Built on its own thread: a device stream may not move between threads.
        let control = thread::Builder::new()
            .name("cuebo-control".into())
            .spawn(move || Control::new(parts).run());
        let control = match control {
            Ok(control) => Some(control),
            Err(error) => {
                lock(&public.status).problem = Some(Problem::DeviceOpen(format!(
                    "the engine could not start: {error}"
                )));
                None
            }
        };
        Engine {
            messages,
            public,
            devices,
            stream,
            control,
        }
    }

    fn send(&self, message: Message) {
        // Fails only once the control thread is gone, when there is nothing left to tell.
        let _ = self.messages.send(message);
    }

    /// Clears the next track, as `load_with_next` with none.
    pub fn load(&self, seq: u64, track: Option<TrackSpec>) {
        self.load_with_next(seq, track, None);
    }

    /// Loads `track` with the track to go on to: its cache is kept from the start of the load,
    /// where a `set_next` after it could come too late. A stop is no next track.
    pub fn load_with_next(
        &self,
        seq: u64,
        track: Option<TrackSpec>,
        next: Option<(TrackSpec, EndAction)>,
    ) {
        self.send(Message::Load(seq, track, next.map(Box::new)));
    }

    /// The track the app has loaded, changed: retimed where it plays when only its timecode is
    /// new, else loaded again as `load_with_next`, at `resume`. Once the engine has moved on to
    /// the next track it changes nothing: the app has yet to hear of the move.
    pub fn edit(
        &self,
        seq: u64,
        track: TrackSpec,
        next: Option<(TrackSpec, EndAction)>,
        resume: Option<Resume>,
    ) {
        let number = match resume {
            Some(_) => self.public.seeks.fetch_add(1, Ordering::Relaxed) + 1,
            None => 0,
        };
        self.send(Message::Edit(
            seq,
            track,
            next.map(Box::new),
            resume.map(|resume| (resume, number)),
        ));
    }

    pub fn play(&self, seq: u64) {
        self.send(Message::Play(seq));
    }

    pub fn pause(&self, seq: u64) {
        self.send(Message::Pause(seq, Instant::now()));
    }

    /// Loops the track it names whenever that track is current; `None` or a new range ends the
    /// last one. Refused while chasing.
    pub fn set_loop(&self, range: Option<LoopRange>) {
        self.send(Message::Loop(range));
    }

    /// Volumes and offsets of the three slots of the track `track_id`, the main one first,
    /// if it is the current one; the music goes on.
    pub fn set_slot_mix(&self, track_id: &str, mix: [SlotMix; 3]) {
        let number = self.public.slot_mixes.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(Message::SlotMix(track_id.into(), mix, number));
    }

    /// Slot 1 played this much later; it takes effect once nothing is sounding. Kept until
    /// the next `set_ltc_slots`, which hands the delay back to the planner.
    #[doc(hidden)]
    pub fn set_output_delay(&self, delay: Duration) {
        self.send(Message::OutputDelay(delay.as_nanos() as u64));
    }

    pub fn seek(&self, seq: u64, position_samples: i64) {
        let number = self.public.seeks.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(Message::Seek(seq, position_samples, number));
    }

    /// The track to go on to at the end of the current one; a plain `load` clears it.
    pub fn set_next(&self, next: Option<TrackSpec>, end: EndAction) {
        self.send(Message::Next(next, end));
    }

    pub fn set_return_to_start(&self, seq: u64, enabled: bool) {
        self.send(Message::ReturnToStart(seq, enabled));
    }

    /// Missing channels are muted, channels past the last one the engine drives are dropped.
    pub fn set_routing(&self, map: &[ChannelSource]) {
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        for (slot, &route) in routes.iter_mut().zip(map) {
            *slot = route;
        }
        self.send(Message::Routing(routes));
    }

    pub fn set_levels(&self, levels: Levels) {
        self.send(Message::Levels(levels));
    }

    pub fn devices(&self) -> Vec<DeviceInfo> {
        let mut devices = self.devices.list();
        // A device that is open may list no channels at all, as a busy ALSA pcm does.
        if let Some(open) = self.status().device {
            for device in devices.iter_mut().filter(|device| device.name == open.name) {
                device.channels = open.channels;
            }
        }
        devices
    }

    /// `None`: the system's default. Returns once the device is open, or the engine is back
    /// on the silent clock.
    pub fn set_device(&self, name: Option<&str>) {
        self.set_device_ref(name.map(DeviceRef::from));
    }

    /// As `set_device`, by id where `device` has one.
    pub fn set_device_ref(&self, device: Option<DeviceRef>) {
        let (done, wait) = mpsc::channel();
        self.send(Message::SetDevice(device, done));
        let _ = wait.recv();
    }

    pub fn set_mtc(&self, config: MtcConfig) {
        self.send(Message::Mtc(config, None));
    }

    pub fn set_artnet(&self, config: ArtnetConfig) {
        self.send(Message::Artnet(config, None));
    }

    /// MTC to `sink` instead of a MIDI port.
    #[doc(hidden)]
    pub fn set_mtc_with(&self, config: MtcConfig, sink: Box<dyn MidiSink>) {
        self.send(Message::Mtc(config, Some(sink)));
    }

    /// Art-Net to `sink` instead of the network.
    #[doc(hidden)]
    pub fn set_artnet_with(&self, config: ArtnetConfig, sink: Box<dyn PacketSink>) {
        self.send(Message::Artnet(config, Some(sink)));
    }

    /// Sent at once to every destination, and again when they open anew or OSC is unmuted.
    pub fn set_osc_state(&self, packet: Option<Vec<u8>>) {
        self.send(Message::OscState(packet));
    }

    /// The OSC of one track's cues, in the track's own samples; replaces what it had.
    pub fn set_osc_events(&self, track_id: &str, events: Vec<OscEvent>) {
        self.send(Message::OscEvents(track_id.to_string(), events));
    }

    /// At most `MAX_OSC_DESTINATIONS`; an event names its destination by index.
    pub fn set_osc(&self, enabled: bool, muted: bool, destinations: Vec<OscDestination>) {
        let setup = OscSetup {
            enabled,
            muted,
            destinations,
        };
        self.send(Message::Osc(setup, None));
    }

    /// OSC to `sink` instead of the network.
    #[doc(hidden)]
    pub fn set_osc_with(
        &self,
        enabled: bool,
        muted: bool,
        destinations: Vec<OscDestination>,
        sink: Box<dyn OscSink>,
    ) {
        let setup = OscSetup {
            enabled,
            muted,
            destinations,
        };
        self.send(Message::Osc(setup, Some(sink)));
    }

    /// `None` turns timecode in off.
    pub fn set_timecode_in(&self, setup: Option<ChaseSetup>) {
        self.send(Message::TimecodeIn(setup));
    }

    /// A new mode or config for the open source, which stays open.
    pub fn set_chase(&self, config: ChaseConfig, mode: ChaseMode) {
        self.send(Message::ChaseSettings(config, mode));
    }

    /// Turns timecode in off and returns once its source is closed, so its port can be opened again.
    pub fn close_timecode_in(&self) {
        let (done, wait) = mpsc::channel();
        self.send(Message::CloseTimecodeIn(done));
        let _ = wait.recv();
    }

    /// Back to Follow: what Play, Pause and Seek do while chasing.
    pub fn stop_chasing(&self) {
        self.send(Message::StopChasing);
    }

    /// The show's tracks, to tell which one timecode coming in belongs to.
    pub fn set_tracks(&self, tracks: Vec<TrackSpec>) {
        self.send(Message::Tracks(tracks));
    }

    /// Real MIDI output ports, by name.
    /// Index 0 is slot 2; `None` turns a slot off. Past `MAX_LTC_SLOTS` is ignored.
    pub fn set_ltc_slots(&self, slots: Vec<Option<LtcSlot>>) {
        self.send(Message::LtcSlots(slots));
    }

    pub fn midi_ports(&self) -> Vec<String> {
        mtc::port_names()
    }

    /// `ports` were just listed: an MTC output that lost its port is opened on it again.
    pub fn midi_ports_listed(&self, ports: Vec<String>) {
        self.send(Message::MidiPorts(ports));
    }

    pub fn state(&self) -> TransportState {
        lock(&self.public.state).clone()
    }

    /// Allocates: call it from a control thread, never from audio.
    pub fn take_levels(&self) -> Vec<SlotLevels> {
        let meters = lock(&self.public.meters);
        let mut music = Vec::new();
        let mut levels = Vec::with_capacity(meters.len());
        for meter in meters.iter() {
            let peaks = match &meter.reading {
                Reading::Own(own) => own.take(),
                Reading::Music => music.clone(),
                Reading::Closed(channels) => vec![0.0; *channels],
            };
            if meter.slot == 1 {
                music.clone_from(&peaks);
            }
            levels.push(SlotLevels {
                slot: meter.slot,
                live: meter.live,
                peaks,
            });
        }
        levels
    }

    pub fn status(&self) -> EngineStatus {
        lock(&self.public.status).clone()
    }

    /// Rings slot 1 writes for the music slots: one a slot no longer reads is a leak.
    #[doc(hidden)]
    pub fn live_taps(&self) -> usize {
        self.public.live_taps.load(Ordering::Relaxed) as usize
    }

    /// How late the silent clock woke at worst: what it rendered then is heard that much early.
    #[doc(hidden)]
    pub fn silent_clock_worst_late(&self) -> Duration {
        Duration::from_nanos(self.public.silent_late_ns.load(Ordering::Relaxed))
    }

    /// Old clocks held for the LTC slots that followed them: one never let go is a leak.
    #[doc(hidden)]
    pub fn retired_maps(&self) -> usize {
        self.public.retired_maps.load(Ordering::Relaxed) as usize
    }

    /// Removes every cache but those of the tracks held. Gives the bytes removed.
    pub fn clear_cache(&self) -> std::io::Result<u64> {
        self.evict(0)
    }

    /// From now on; caches over the new cap go at once, least used first, never a track held.
    pub fn set_cache_cap(&self, bytes: u64) -> std::io::Result<u64> {
        self.public.cache_cap.store(bytes, Ordering::Relaxed);
        self.evict(bytes)
    }

    fn evict(&self, cap_bytes: u64) -> std::io::Result<u64> {
        if !self.stream.has_cache() {
            return Ok(0);
        }
        self.public.trim(&self.stream.cache_dir, cap_bytes)
    }
}

impl Public {
    fn new(cache_cap: u64) -> Public {
        let status = EngineStatus {
            device: None,
            problem: None,
            media_problem: None,
            cache_problem: None,
            mtc: OutputState::Off,
            artnet: OutputState::Off,
            virtual_midi: cfg!(all(unix, feature = "audio")),
            timecode_in: None,
            osc: Vec::new(),
            ltc_slots: vec![LtcSlotStatus::default(); MAX_LTC_SLOTS],
            underruns: 0,
            preparing: None,
            music_slot: MusicSlotStatus::default(),
            aux: Default::default(),
            files: Default::default(),
            next_file: None,
            output_delay_ms: 0,
        };
        Public {
            state: Mutex::new(TransportState {
                seq: 0,
                status: Status::Stopped,
                track_id: None,
                position_samples: 0,
                sample_rate: SILENT_RATE,
                driver: Driver::App,
                loop_range: None,
                heard_at_unix_ms: None,
                play_pending: false,
            }),
            status: Mutex::new(status),
            meters: Mutex::default(),
            caches: Mutex::default(),
            streams: Arc::default(),
            cache_cap: AtomicU64::new(cache_cap),
            trouble: Mutex::default(),
            troubled: AtomicU64::new(0),
            seeks: AtomicU64::new(0),
            slot_mixes: AtomicU64::new(0),
            live_taps: AtomicU64::new(0),
            retired_maps: AtomicU64::new(0),
            silent_late_ns: Arc::default(),
        }
    }

    /// Waits while another thread opens or makes the same cache, so that it is made once.
    fn claim(&self, path: &Path, cancel: &AtomicBool) -> Result<Claim<'_>, MediaError> {
        loop {
            {
                let mut caches = lock(&self.caches);
                caches.held.retain(|cache| cache.strong_count() > 0);
                let mut held = caches.held.iter().filter_map(Weak::upgrade);
                if let Some(cache) = held.find(|cache| cache.path() == path) {
                    return Ok(Claim::Held(cache));
                }
                if !caches.pending.iter().any(|pending| pending == path) {
                    caches.pending.push(path.to_path_buf());
                    let path = path.to_path_buf();
                    return Ok(Claim::Free(Pending { public: self, path }));
                }
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(MediaError::Cancelled);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn hold(&self, cache: PcmCache) -> Arc<PcmCache> {
        let cache = Arc::new(cache);
        lock(&self.caches).held.push(Arc::downgrade(&cache));
        cache
    }

    fn want(self: &Arc<Self>, source: Source, rate: u32) -> Wanted {
        lock(&self.caches).wanted.push((source.clone(), rate));
        Wanted {
            public: self.clone(),
            source,
            rate,
        }
    }

    fn evict(&self, dir: &Path, cap_bytes: u64) -> std::io::Result<Evicted> {
        let (held, mut kept, wanted) = {
            let caches = lock(&self.caches);
            let held: Vec<Arc<PcmCache>> = caches.held.iter().filter_map(Weak::upgrade).collect();
            (held, caches.pending.clone(), caches.wanted.clone())
        };
        kept.extend(wanted.iter().filter_map(|(source, rate)| {
            let key = CacheKey::of(&source.path, &source.ltc, *rate).ok()?;
            Some(dir.join(key.file_name()))
        }));
        let keep: Vec<&Path> = held
            .iter()
            .map(|cache| cache.path())
            .chain(kept.iter().map(PathBuf::as_path))
            .collect();
        pcm_cache::evict(dir, cap_bytes, &keep)
    }

    fn trim(&self, dir: &Path, cap_bytes: u64) -> std::io::Result<u64> {
        let evicted = self.evict(dir, cap_bytes);
        let trouble = match &evicted {
            Ok(Evicted { stuck: 0, .. }) => None,
            Ok(Evicted { stuck, .. }) => Some(format!(
                "some cache files could not be removed ({stuck}); the cache may be over its cap"
            )),
            Err(error) => Some(format!(
                "the cache folder could not be read ({error}); the cache may be over its cap"
            )),
        };
        let mut kept = lock(&self.trouble);
        if *kept != trouble {
            *kept = trouble;
            self.troubled.fetch_add(1, Ordering::Relaxed);
        }
        evicted.and_then(Evicted::into_result)
    }
}

fn forget(paths: &mut Vec<PathBuf>, path: &Path) {
    if let Some(at) = paths.iter().position(|kept| kept == path) {
        paths.swap_remove(at);
    }
}

struct Pending<'a> {
    public: &'a Public,
    path: PathBuf,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        forget(&mut lock(&self.public.caches).pending, &self.path);
    }
}

struct Wanted {
    public: Arc<Public>,
    source: Source,
    rate: u32,
}

impl Drop for Wanted {
    fn drop(&mut self) {
        let wanted = &mut lock(&self.public.caches).wanted;
        if let Some(at) = wanted
            .iter()
            .position(|(source, rate)| *source == self.source && *rate == self.rate)
        {
            wanted.swap_remove(at);
        }
    }
}

#[derive(Clone)]
struct Caching {
    config: StreamConfig,
    public: Arc<Public>,
    /// Something plays: a cache is written slower, so that the disk still serves the music.
    playing: Arc<AtomicBool>,
}

/// The music of `source`: in memory, or for a long track from a cache made the first time.
fn load_music(
    loader: &Loader,
    source: &Source,
    rate: u32,
    cancel: &AtomicBool,
    caching: &Caching,
    progress: &mut (dyn FnMut(f32) + Send),
) -> Result<(Music, MediaInfo), MediaError> {
    let config = &caching.config;
    let mut unsized_file = false;
    if config.has_cache() {
        if let Ok(probe) = cuebo_media::probe(&source.path) {
            unsized_file = probe.frames.is_none();
            let limit = config.in_memory_max_seconds * f64::from(probe.sample_rate);
            if let Some(frames) = probe.frames.filter(|&frames| frames as f64 > limit) {
                return stream_probed(source, &probe, frames, rate, cancel, caching, progress);
            }
        }
    }
    // Only a length known up front can go to a cache, so such a file stays within memory.
    let unsized_refusal = || MediaError::NoLength {
        limit_seconds: config.in_memory_max_seconds.round() as u64,
    };
    let (media, info) = at_decode_priority(|| loader(&source.path, &source.ltc, rate, cancel))
        .map_err(|error| match error {
            MediaError::TooLong { .. } if unsized_file => unsized_refusal(),
            error => error,
        })?;
    let seconds = media.left.len() as f64 / f64::from(rate.max(1));
    if unsized_file && seconds > config.in_memory_max_seconds {
        return Err(unsized_refusal());
    }
    Ok((media.into(), info))
}

fn stream_probed(
    source: &Source,
    probe: &cuebo_media::Probe,
    frames: u64,
    rate: u32,
    cancel: &AtomicBool,
    caching: &Caching,
    progress: &mut (dyn FnMut(f32) + Send),
) -> Result<(Music, MediaInfo), MediaError> {
    let config = &caching.config;
    // Before any room is made for it: that would remove other caches for nothing.
    let max = config.max_track_seconds * f64::from(probe.sample_rate);
    if frames as f64 > max {
        return Err(MediaError::TooLong {
            limit_seconds: config.max_track_seconds.round() as u64,
        });
    }
    let info = MediaInfo {
        sample_rate: probe.sample_rate,
        channels: probe.channels,
        frames,
    };
    let at_rate = frames as f64 * f64::from(rate) / f64::from(probe.sample_rate.max(1));
    let stream = stream_music(source, rate, at_rate as u64, cancel, caching, progress)?;
    Ok((Music::Stream(Arc::new(stream)), info))
}

/// The music of slot 2 or 3: from a cache whatever its length, so a video never sits in memory.
fn load_aux(
    loader: &Loader,
    source: &Source,
    rate: u32,
    cancel: &AtomicBool,
    caching: &Caching,
    progress: &mut (dyn FnMut(f32) + Send),
) -> Result<(Music, MediaInfo), MediaError> {
    if !caching.config.has_cache() {
        return load_music(loader, source, rate, cancel, caching, progress);
    }
    let probe = cuebo_media::probe(&source.path)?;
    match probe.frames {
        Some(frames) => stream_probed(source, &probe, frames, rate, cancel, caching, progress),
        None => load_music(loader, source, rate, cancel, caching, progress),
    }
}

/// Waits for the blocks at `position`, at most `SEEK_WAIT`; false when they did not come.
/// Gives up early on a newer seek; a stream that keeps failing is given up alone.
/// One wait for them all, as long as for one.
fn wait_for_all_blocks<S: Deref<Target = BlockStream>>(
    targets: &[(S, i64)],
    newer: impl Fn() -> bool,
) -> bool {
    let until = Instant::now() + SEEK_WAIT;
    let failing = |stream: &BlockStream| {
        stream
            .fault()
            .is_some_and(|(tries, _)| tries >= FAULT_TRIES)
    };
    let mut all = true;
    for (stream, position) in targets {
        while !stream.holds(*position) {
            if Instant::now() >= until || newer() {
                return false;
            }
            if failing(stream) {
                all = false;
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
    all
}

/// Runs `work` at the decode priority, on a thread of its own: a thread starts at the priority
/// of the one that starts it, so the readers of the music must start from a thread at normal
/// priority.
fn at_decode_priority<T: Send>(
    work: impl FnOnce() -> Result<T, MediaError> + Send,
) -> Result<T, MediaError> {
    thread::scope(|scope| {
        let worker = thread::Builder::new()
            .name("cuebo-decode".into())
            .spawn_scoped(scope, || {
                // A refusal leaves it at normal priority, which is no harm.
                let _ = set_current_thread_priority(decode_priority());
                work()
            })
            .map_err(|error| MediaError::Io(error.to_string()))?;
        worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

// Below normal, Windows leaves the thread waiting for its starvation boost, 2-4 s on a busy
// machine (#73).
#[cfg(windows)]
fn decode_priority() -> ThreadPriority {
    ThreadPriority::Os(thread_priority::windows::WinAPIThreadPriority::Normal.into())
}

#[cfg(not(windows))]
fn decode_priority() -> ThreadPriority {
    ThreadPriority::Min
}

/// `frames` at the engine's rate, for the room the cache needs.
fn stream_music(
    source: &Source,
    rate: u32,
    frames: u64,
    cancel: &AtomicBool,
    caching: &Caching,
    progress: &mut (dyn FnMut(f32) + Send),
) -> Result<BlockStream, MediaError> {
    let (config, public) = (&caching.config, &caching.public);
    let key = CacheKey::of(&source.path, &source.ltc, rate)?;
    let path = config.cache_dir.join(key.file_name());
    let cache = match public.claim(&path, cancel)? {
        Claim::Held(cache) => cache,
        Claim::Free(_pending) => match pcm_cache::open(&config.cache_dir, &key) {
            Some(cache) => public.hold(cache),
            None => {
                let (dir, cap) = (&config.cache_dir, public.cache_cap.load(Ordering::Relaxed));
                // Errors are kept for the status by `trim`, here and below.
                let _ = public.trim(dir, cap.saturating_sub(pcm_cache::bytes_for(frames)));
                let building = public.streams.building();
                let build = |progress: &mut (dyn FnMut(f32) + Send)| {
                    at_decode_priority(|| {
                        let run = Build {
                            cancel,
                            throttled: &caching.playing,
                            progress,
                        };
                        pcm_cache::build(config, &key, run)
                    })
                };
                let made = match build(progress) {
                    // Room the least used caches can give, under the cap or not.
                    Err(MediaError::CacheDiskFull) => {
                        let _ = public.trim(dir, 0);
                        build(progress)
                    }
                    made => made,
                };
                let cache = public.hold(made?);
                drop(building);
                let _ = public.trim(dir, cap);
                cache
            }
        },
    };
    let window = Window::new(config, rate);
    let source: Arc<dyn BlockSource> = cache;
    let stream = BlockStream::start(source, window, public.streams.clone())
        .map_err(|error| MediaError::Io(error.to_string()))?;
    with_head(stream, cancel)
}

/// The first render must find the head; a disk slower than this plays silence until it comes.
fn with_head(stream: BlockStream, cancel: &AtomicBool) -> Result<BlockStream, MediaError> {
    let until = Instant::now() + HEAD_WAIT;
    while !stream.ready(0) && Instant::now() < until {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        if let Some((_, error)) = stream.fault().filter(|(tries, _)| *tries >= FAULT_TRIES) {
            return Err(unreadable(&error));
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(stream)
}

fn unreadable(error: &str) -> MediaError {
    MediaError::Cache(
        CacheFault::Read,
        format!("the cache could not be read: {error}"),
    )
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Message::Shutdown);
        if let Some(control) = self.control.take() {
            let _ = control.join();
        }
    }
}

fn gains(levels: Levels) -> (f32, f32) {
    let music = if f64::from(levels.volume_db) > SILENT_DB {
        10f32.powf(levels.volume_db.min(0.0) / 20.0)
    } else {
        0.0
    };
    let ltc = if levels.ltc_muted || !levels.ltc_level_db.is_finite() {
        0.0
    } else {
        dbfs_to_amplitude(levels.ltc_level_db.min(0.0))
    };
    (music, ltc)
}

/// As the core's track: it plays only with music and a length.
fn plays(music: bool, view: Option<&View>) -> bool {
    music && view.is_some_and(|view| view.frames.0 > 0)
}

/// Same track and music, so only its timecode may differ.
fn same_music(a: &TrackSpec, b: &TrackSpec) -> bool {
    a.frames == b.frames && same_but_length(a, b)
}

fn same_but_length(a: &TrackSpec, b: &TrackSpec) -> bool {
    a.id == b.id
        && a.media == b.media
        && a.ltc_channels == b.ltc_channels
        && a.sample_rate == b.sample_rate
        && a.pre_roll_samples == b.pre_roll_samples
        && aux_paths(a) == aux_paths(b)
}

fn same_file(a: Option<&TrackSpec>, b: Option<&TrackSpec>) -> bool {
    a.zip(b)
        .is_some_and(|(a, b)| a.id == b.id && a.source() == b.source())
}

fn aux_paths(spec: &TrackSpec) -> [Option<&Path>; 2] {
    spec.aux
        .each_ref()
        .map(|aux| aux.as_ref().map(|aux| aux.path.as_path()))
}

/// The music of slot 2 or 3 of a track.
struct Aux {
    path: PathBuf,
    engine_rate: u32,
    file: FileRead,
    state: AuxState,
    music: Option<Music>,
    loading: Option<Loading>,
}

impl Aux {
    fn new(path: PathBuf, engine_rate: u32) -> Aux {
        Aux {
            path,
            engine_rate,
            file: FileRead::default(),
            state: AuxState::Preparing { progress: 0.0 },
            music: None,
            loading: None,
        }
    }

    fn held(&self) -> Held {
        let source = Source {
            path: self.path.clone(),
            ltc: Vec::new(),
        };
        (source, self.engine_rate, self.file.clone())
    }

    fn waits(&self) -> bool {
        self.music.is_none() && self.loading.is_none() && !matches!(self.state, AuxState::Failed(_))
    }
}

impl Drop for Aux {
    fn drop(&mut self) {
        if let Some(loading) = &self.loading {
            loading.cancel.store(true, Ordering::Relaxed);
        }
    }
}

type AuxSlots = [Option<Aux>; 2];

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuxOf {
    Current,
    Next,
    Spare,
}

fn aux_music(slots: &AuxSlots) -> [Option<Music>; 2] {
    slots
        .each_ref()
        .map(|aux| aux.as_ref().and_then(|aux| aux.music.clone()))
}

/// Slots for `spec`, taking from `pool` those of the same file and rate.
fn aux_slots(spec: &TrackSpec, rate: u32, pool: &mut Vec<Aux>) -> AuxSlots {
    spec.aux.each_ref().map(|wanted| {
        let path = &wanted.as_ref()?.path;
        let found = pool
            .iter()
            .position(|aux| aux.path == *path && aux.engine_rate == rate);
        Some(match found {
            Some(at) => pool.swap_remove(at),
            None => Aux::new(path.clone(), rate),
        })
    })
}

/// Offsets in engine samples, as the audio side takes them.
fn engine_mix(spec: &TrackSpec, engine_rate: u32) -> [SlotMix; 3] {
    let mut mix = [SlotMix::default(); 3];
    mix[0].gain_db = spec.main_gain_db;
    for (slot, aux) in mix[1..].iter_mut().zip(&spec.aux) {
        if let Some(aux) = aux {
            *slot = SlotMix {
                offset_samples: to_engine(aux.mix.offset_samples, spec.sample_rate, engine_rate),
                ..aux.mix
            };
        }
    }
    mix
}

/// A loop or pin of the music in engine samples, for a slot `offset` later.
fn aux_span(span: Option<(i64, i64)>, offset: i64) -> Option<(i64, i64)> {
    span.map(|(a, b)| ((a - offset).max(0), (b - offset).max(0)))
        .filter(|(a, b)| b > a)
}

/// What the control thread needs to report positions of a track the audio side holds.
struct View {
    id: String,
    rate: u32,
    /// Engine and track samples of the ends, kept as pairs so they come back exact.
    pre_roll: (i64, i64),
    frames: (i64, i64),
}

#[derive(Clone, Copy)]
struct Unheard {
    loads: u64,
    at: Instant,
    position: i64,
    moving: bool,
    /// From sent to heard on the core it runs on.
    lead: Duration,
    /// Where the line heard so far runs up to: until the core is first heard, the playhead is
    /// told on it back from there. None past a seek or a chase, which nothing heard ran into.
    ran: Option<(Instant, i64)>,
    /// When the core it runs on is first heard.
    first: Instant,
    /// Where the line was as it began to run on: back past A it goes round only from the loop.
    came: i64,
}

/// The file as it was right before it was read, set by the thread that reads it; `None` inside
/// when it could not be asked, as one that was missing.
type FileRead = Arc<OnceLock<Option<CacheKey>>>;

/// A file the engine holds the music of, or reads, at an engine rate.
type Held = (Source, u32, FileRead);

type Look = Box<dyn Fn(&Source, u32) -> Option<CacheKey> + Send>;

/// Asks about files on a thread of its own: a drive that hangs must not hold Pause or Play.
struct Disk {
    asks: Sender<(Source, u32)>,
    answers: Receiver<Option<CacheKey>>,
    /// Given up on, and not answered yet: nothing more is asked until it is.
    late: bool,
    /// How much longer this command may wait.
    left: Duration,
    /// The files asked about, the one that had its turn the longest ago first.
    turns: Vec<FileRead>,
}

impl Disk {
    fn new(look: Look) -> Disk {
        let (asks, asked) = mpsc::channel::<(Source, u32)>();
        let (answer, answers) = mpsc::channel();
        // Without the thread no file is ever taken for changed.
        let _ = thread::Builder::new()
            .name("cuebo-disk".into())
            .spawn(move || {
                for (source, rate) in asked {
                    let _ = answer.send(look(&source, rate));
                }
            });
        Disk {
            asks,
            answers,
            late: false,
            left: DISK_WAIT,
            turns: Vec::new(),
        }
    }

    fn new_command(&mut self) {
        self.left = DISK_WAIT;
    }

    fn look(&mut self, source: &Source, rate: u32) -> Option<CacheKey> {
        // Too late, that answer is thrown away.
        if self.late && self.answers.try_recv().is_err() {
            return None;
        }
        self.late = false;
        if self.left.is_zero() {
            return None;
        }
        self.asks.send((source.clone(), rate)).ok()?;
        let asked = Instant::now();
        let answer = self.answers.recv_timeout(self.left);
        self.left = self.left.saturating_sub(asked.elapsed());
        self.late = answer.is_err();
        answer.ok()?
    }

    /// A file that cannot be asked is no other file: the music kept of it plays on.
    fn changed(&mut self, (source, rate, read): &Held) -> bool {
        let Some(then) = read.get() else {
            return false;
        };
        let left = self.left;
        let now = self.look(source, *rate);
        // One cut short by those before it keeps its turn; one that had the whole wait does not,
        // or a file that always takes longer would hide the others.
        if self.left < left && (!self.late || left == DISK_WAIT) {
            self.turns.retain(|one| !Arc::ptr_eq(one, read));
            self.turns.push(read.clone());
        }
        now.is_some_and(|now| then.as_ref() != Some(&now))
    }

    /// Those of `held` that changed. A slow drive tells of a few in one command: the others come
    /// first in the next.
    fn all_changed(&mut self, mut held: Vec<Held>) -> Vec<FileRead> {
        self.turns.retain(|one| Arc::strong_count(one) > 1);
        // One not seen before was read since: it comes last.
        for (_, _, read) in &held {
            if !self.turns.iter().any(|one| Arc::ptr_eq(one, read)) {
                self.turns.push(read.clone());
            }
        }
        held.sort_by_key(|(_, _, read)| self.turns.iter().position(|one| Arc::ptr_eq(one, read)));
        held.retain(|one| self.changed(one));
        held.into_iter().map(|(_, _, read)| read).collect()
    }
}

fn told(path: &Path, read: &FileRead) -> Option<ReadFile> {
    let key = read.get()?.as_ref()?;
    Some(ReadFile {
        path: path.to_path_buf(),
        stamp: key.stamp(),
    })
}

fn read_file(
    source: &Source,
    cached: Option<&Cached>,
    loading: Option<&Loading>,
) -> Option<ReadFile> {
    let cached = cached.filter(|cached| cached.source == *source);
    let loading = loading.filter(|loading| loading.source == *source);
    let read = cached
        .map(|cached| &cached.file)
        .or(loading.map(|loading| &loading.file))?;
    told(&source.path, read)
}

struct Loading {
    id: u64,
    source: Source,
    engine_rate: u32,
    file: FileRead,
    cancel: Arc<AtomicBool>,
}

impl Loading {
    fn held(&self) -> Held {
        (self.source.clone(), self.engine_rate, self.file.clone())
    }
}

#[derive(Clone)]
struct Cached {
    source: Source,
    engine_rate: u32,
    file: FileRead,
    file_rate: u32,
    media: Music,
}

impl Cached {
    fn held(&self) -> Held {
        (self.source.clone(), self.engine_rate, self.file.clone())
    }

    /// The same music for another track: a stream gets a playhead of its own.
    fn share(&self) -> Option<Cached> {
        let media = match &self.media {
            Music::Memory(media) => Music::Memory(media.clone()),
            Music::Stream(stream) => {
                let fork = stream.fork().ok()?;
                // The switch may come at once; its blocks are read in a few ms.
                let until = Instant::now() + SHARE_WAIT;
                while !fork.ready(0) && Instant::now() < until {
                    thread::sleep(Duration::from_millis(1));
                }
                Music::Stream(Arc::new(fork))
            }
        };
        Some(Cached {
            media,
            ..self.clone()
        })
    }
}

/// The track the app set to follow the current one.
struct NextTrack {
    spec: TrackSpec,
    end: EndAction,
    /// Its cache, kept while another is made.
    kept: Option<Wanted>,
    cached: Option<Cached>,
    loading: Option<Loading>,
    problem: Option<Problem>,
    /// The number of its first Next since the current track's load: the senders switch there.
    from: Option<u64>,
    aux: AuxSlots,
    /// Its music was dropped for another rate: the core runs on into it while it comes.
    again: bool,
}

/// A next track cleared or replaced, and the commands sent by then: until the audio side takes
/// those, it may still move on to it, so the senders are told it stands.
struct ClearedNext {
    spec: TrackSpec,
    from: u64,
    end: EndAction,
    sent: u64,
}

/// A Next sent with a track, kept until the audio side has moved past its number.
struct SentNext {
    number: u64,
    spec: TrackSpec,
    end: EndAction,
    music: Option<SentMusic>,
    aux: [bool; 2],
    coming: bool,
}

impl SentNext {
    /// The core waits at its start: told to, or with no music to play, nor any it knows to come.
    fn stands(&self) -> bool {
        self.end != EndAction::PlayNext || (self.music.is_none() && !self.coming)
    }

    /// The very music `next` has now, not another read of its file.
    fn plays(&self, next: &NextTrack) -> bool {
        let sent = self.music.as_ref().map(|music| &music.media);
        match (sent, next.cached.as_ref().map(|cached| &cached.media)) {
            (Some(WeakMusic::Memory(a)), Some(Music::Memory(b))) => a.as_ptr() == Arc::as_ptr(b),
            (Some(WeakMusic::Stream(a)), Some(Music::Stream(b))) => a.as_ptr() == Arc::as_ptr(b),
            _ => false,
        }
    }
}

/// A Next's music, not kept alive by it: the audio side holds it once it moves on.
struct SentMusic {
    source: Source,
    engine_rate: u32,
    file: FileRead,
    file_rate: u32,
    media: WeakMusic,
}

enum WeakMusic {
    Memory(Weak<Media>),
    Stream(Weak<BlockStream>),
}

impl SentMusic {
    fn of(cached: &Cached) -> SentMusic {
        let media = match &cached.media {
            Music::Memory(media) => WeakMusic::Memory(Arc::downgrade(media)),
            Music::Stream(stream) => WeakMusic::Stream(Arc::downgrade(stream)),
        };
        SentMusic {
            source: cached.source.clone(),
            engine_rate: cached.engine_rate,
            file: cached.file.clone(),
            file_rate: cached.file_rate,
            media,
        }
    }

    fn upgrade(&self) -> Option<Cached> {
        let media = match &self.media {
            WeakMusic::Memory(media) => Music::Memory(media.upgrade()?),
            WeakMusic::Stream(stream) => Music::Stream(stream.upgrade()?),
        };
        Some(Cached {
            source: self.source.clone(),
            engine_rate: self.engine_rate,
            file: self.file.clone(),
            file_rate: self.file_rate,
            media,
        })
    }
}

/// Timecode coming in, and what the transport does about it.
struct Chase {
    source: Box<dyn TimecodeSource>,
    chaser: Chaser,
    mode: ChaseMode,
    samples: Vec<TimecodeSample>,
    /// Since when the transport has been more than `RESYNC_FRAMES` off.
    off_since: Option<Instant>,
    /// When the chase last moved the transport.
    moved: Option<Instant>,
    /// Seconds from sending a seek to hearing its sample, learnt from one of its own seeks.
    lead: f64,
    learnt: bool,
    /// Its last seek, while nothing else has moved the transport since.
    probe: Option<Probe>,
    resyncs: VecDeque<Instant>,
    /// The track position the chase last paused the transport at.
    held: Option<i64>,
    device_tried: Option<Instant>,
    /// When the device last stood while playing, dropping what it missed or not: what it dropped
    /// leaves the music late, short of a resync.
    stood: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Probe {
    /// How many commands the core will have applied once it has this seek.
    applied_at: u64,
    lead: f64,
}

impl Chase {
    /// Kept in the chaser: what one poll takes, the next part of the tick still sees.
    fn take_in(&mut self) {
        self.source.poll(&mut self.samples);
        let now = Instant::now();
        for sample in self.samples.drain(..) {
            self.chaser.push_received(sample, now);
        }
    }

    /// What it learnt no longer holds: another output, or resyncs that keep coming.
    fn learn_again(&mut self) {
        self.learnt = false;
        self.probe = None;
        self.resyncs.clear();
    }

    fn new(source: Box<dyn TimecodeSource>, config: ChaseConfig, mode: ChaseMode) -> Chase {
        Chase {
            source,
            chaser: Chaser::new(config),
            mode,
            samples: Vec::new(),
            off_since: None,
            moved: None,
            lead: CHASE_LEAD,
            learnt: false,
            probe: None,
            resyncs: VecDeque::new(),
            held: None,
            device_tried: None,
            stood: None,
        }
    }

    /// In another track now: where it moved the one before says nothing of this one.
    fn moved_on(&mut self) {
        self.off_since = None;
        self.moved = None;
        self.probe = None;
        self.held = None;
        self.stood = None;
    }

    /// `heard_in`: how much later than the silent clock the music reaches the room.
    fn settled(&self, now: Instant, heard_in: Duration) -> bool {
        self.moved
            .is_none_or(|moved| now >= moved + CHASE_SETTLE + heard_in)
    }
}

/// How long a held chase waits after a seek. With no music sent, broken or still decoding,
/// nothing is heard: the delay is no reason to wait.
fn heard_after_seek(music_sent: bool, heard_in: Duration) -> Duration {
    if music_sent {
        heard_in
    } else {
        Duration::ZERO
    }
}

fn fps(rate: FrameRate) -> f64 {
    let (num, den) = rate.exact();
    num as f64 / den as f64
}

/// Where `frame` (at `rate`) falls in `spec`, in its samples; outside `0..frames` it is not
/// in the track. Within half a day either way, so midnight is crossed the short way.
fn track_samples(frame: f64, rate: FrameRate, spec: &TrackSpec) -> f64 {
    let day = rate.frames_per_day() as f64;
    let origin = spec.offset_frames as f64 * fps(rate) / fps(spec.rate);
    let mut into = (frame - origin).rem_euclid(day);
    if into >= day / 2.0 {
        into -= day;
    }
    into / fps(rate) * f64::from(spec.sample_rate)
}

fn in_track(samples: f64, spec: &TrackSpec) -> bool {
    (0.0..spec.frames as f64).contains(&samples)
}

struct Parts {
    loader: Loader,
    stream: StreamConfig,
    events: Box<dyn Fn(EngineEvent) + Send>,
    messages: Sender<Message>,
    inbox: Receiver<Message>,
    public: Arc<Public>,
    devices: Arc<dyn Devices>,
    status: EngineStatus,
}

struct Control {
    loader: Loader,
    disk: Disk,
    caching: Caching,
    /// The load whose cache is being made, and how far it is.
    preparing: Option<(u64, Preparing)>,
    events: Box<dyn Fn(EngineEvent) + Send>,
    messages: Sender<Message>,
    inbox: Receiver<Message>,
    public: Arc<Public>,
    devices: Arc<dyn Devices>,
    epoch: Instant,
    link: Link,
    output: Option<Output>,
    /// Slot 1's output delay wanted, kept in time so a core at another rate gets the same.
    output_delay_nanos: u64,
    /// The delay the core last said it applied: the chase moves with it.
    applied_delay_nanos: u64,
    delay_sent: usize,
    /// The core's delay as this tick read it.
    delay_seen: usize,
    /// Commands the core had applied in the state last reported.
    state_commands: u64,
    /// Changes the core had queued by the newest one told: mid-render, the snapshot may still be
    /// from before it.
    told_records: u64,
    /// Set from outside: the music slots no longer plan the delay.
    manual_delay: bool,
    backlog: VecDeque<Command>,
    /// Tracks sent that the audio side may still hand back.
    outstanding: usize,
    taps_outstanding: usize,
    commands_sent: u64,
    /// A new output says nothing until it has applied this many commands: what it says before
    /// is half set up.
    settled_at: u64,
    engine_rate: u32,
    smoother: Smoother,
    /// On the anchor heard now, not the newest rendered: the position told is the one heard.
    heard: Smoother,
    generation_start: i64,
    floor: (u64, i64),
    /// The track and position last reported before an attach: the new line can start up to a
    /// block behind it.
    attach_floor: Option<(Option<String>, i64)>,
    /// The load a running install sent, when its first block is heard, and from where: the line
    /// until the new core applies it.
    unheard: Option<Unheard>,
    /// Commands sent when `unheard` last took in what was sent: past them it says nothing.
    line_sent: u64,
    /// `unheard` is told as it is, as turned by what was sent since the install.
    line_told: bool,
    /// The commands the state last told on `unheard` stood for.
    told_on_line: u64,
    /// Told paused when the transport was last held: a new core stands paused, not stopped.
    told_paused: bool,
    /// The load a new core holds paused: its music coming in loads it again.
    paused_load: Option<u64>,
    /// Commands sent up to the last that moves the transport.
    transport_sent: u64,
    /// The same for the last seek.
    seek_sent: u64,
    /// The load that a seek for the track before moved off its start, told there until the core
    /// has applied these commands: the app is not told of a move with no new seq.
    put_back: Option<(u64, u64)>,
    /// When the position last reported reaches the ear, while playing.
    reported_heard: Option<Instant>,
    /// Seq of the last transport command sent to the audio side.
    sent_seq: u64,
    spec: Option<TrackSpec>,
    view: Option<Arc<View>>,
    /// The view of every track sent, by its number, until the audio side has moved past it.
    views: VecDeque<(u64, Option<Arc<View>>)>,
    /// Loads and Nexts sent; each numbers the track it carries.
    tracks_sent: u64,
    /// The number of the track taken as current: its last load, or the next switched to.
    current: u64,
    /// The number of the last load the app asked for: not one sent to bring a track its music.
    loaded: u64,
    next: Option<NextTrack>,
    cleared_next: Option<ClearedNext>,
    nexts: VecDeque<SentNext>,
    /// The last seek of the current track, as (load number, engine, track) samples.
    seek: Option<(u64, i64, i64)>,
    loading: Option<Loading>,
    /// A dropped next track's cache, left to finish: a load of it or the next Next takes it.
    background: Option<Loading>,
    /// How far it was, shown again once a track takes it.
    background_progress: Option<f32>,
    load_ids: u64,
    waiting_play: Option<u64>,
    /// The current track went to the audio side with music it can play.
    music_sent: bool,
    came_on_coming: bool,
    cache: Option<Cached>,
    aux: AuxSlots,
    /// Slots of a next track dropped by a load, for the load to take.
    spare_aux: Vec<Aux>,
    /// The music of a next track that was dropped, for a next track on the same file.
    spare: Option<Cached>,
    /// What the user asked for with `set_device`; `Some(None)` is the default device.
    chosen: Option<Option<DeviceRef>>,
    /// Slot 1 has run on `chosen` since it was chosen.
    chosen_ran: bool,
    /// The device slot 1 last ran on: the one the default was then.
    ran_on: Option<DeviceRef>,
    /// Routing belongs to the device it was set for (`None`: the silent clock).
    routes: Option<(Option<String>, [ChannelSource; MAX_CHANNELS])>,
    gains: Option<(f32, f32)>,
    return_to_start: bool,
    device_problem: Option<Problem>,
    media_problem: Option<Problem>,
    mtc: Option<TimecodeSender>,
    mtc_config: Option<MtcConfig>,
    mtc_state: OutputState,
    mtc_well_since: Option<Instant>,
    artnet: Option<TimecodeSender>,
    artnet_config: Option<ArtnetConfig>,
    artnet_state: OutputState,
    artnet_well_since: Option<Instant>,
    osc: Option<OscOut>,
    osc_enabled: bool,
    osc_muted: Arc<AtomicBool>,
    osc_destinations: Vec<OscDestination>,
    osc_offsets: Arc<[i32]>,
    osc_events: HashMap<String, Arc<[OscEvent]>>,
    no_osc_events: Arc<[OscEvent]>,
    osc_state: Option<Vec<u8>>,
    /// Sent and missed, as last published.
    osc_counted: u64,
    troubled: u64,
    /// The problem a fault of the current stream set, taken back once the cache reads again.
    fault_told: Option<Problem>,
    /// The number of the last seek handled.
    seek_number: u64,
    status: EngineStatus,
    chase: Option<Chase>,
    /// When slot 1 last took a device: its latency comes with its first callback.
    device_taken: Option<Instant>,
    timecode_in: Option<TimecodeInStatus>,
    driver: Driver,
    loop_range: Option<LoopRange>,
    /// A Load applied before the Loop we sent reads as no loop; the sent span is told until the
    /// Loop applies (#66).
    loop_sent: Option<LoopSent>,
    /// The show's tracks, from `set_tracks`.
    tracks: Vec<TrackSpec>,
    watch: Watchdog,
    ltc_slots: [Slot; MAX_LTC_SLOTS],
    device_watch: Option<DeviceWatch>,
    /// What the watch was last asked for; None sends it again.
    watch_sent: Option<device_watch::Wanted>,
    music_slot: MusicSlotStatus,
    incoming: Option<Incoming>,
    /// Running on, the outputs keep the old core's clock until the new one plays.
    clock_after: Option<Arc<TimeMap>>,
    /// The senders are fed a clock that runs on where the one before is.
    feeding_run_on: bool,
    invalidated_at: Option<Instant>,
    /// Run on after a loss: the new core counts as playing until it has applied these commands.
    run_until: Option<u64>,
    /// When a run on in silence sends its RunOn: its first sound is heard later than its lead.
    run_on_due: Option<Instant>,
    /// What the last transport command sent asks for: a core that stalled may not have it yet.
    plays_on: bool,
    /// The operator's last seek: the commands sent with it, its load, and where.
    asked_seek: Option<(u64, u64, i64)>,
    /// Maps an LTC slot followed before its new clock: freed here, never on its callback.
    retired_maps: Vec<Arc<TimeMap>>,
    /// Starts as the state the engine starts in, which is no change to report.
    reported: Option<TransportState>,
    next_report: Instant,
}

impl Control {
    fn new(parts: Parts) -> Control {
        let epoch = Instant::now();
        let reported = Some(lock(&parts.public.state).clone());
        let (link, _) = Link::new(SILENT_RATE, SILENT_CHANNELS, 0);
        let caching = Caching {
            config: parts.stream,
            public: parts.public.clone(),
            playing: Arc::default(),
        };
        let look = |source: &Source, rate| CacheKey::of(&source.path, &source.ltc, rate).ok();
        let mut control = Control {
            loader: parts.loader,
            disk: Disk::new(Box::new(look)),
            caching,
            preparing: None,
            events: parts.events,
            messages: parts.messages,
            inbox: parts.inbox,
            public: parts.public,
            devices: parts.devices,
            epoch,
            link,
            output: None,
            backlog: VecDeque::new(),
            outstanding: 0,
            taps_outstanding: 0,
            commands_sent: 0,
            settled_at: 0,
            output_delay_nanos: 0,
            applied_delay_nanos: 0,
            delay_sent: 0,
            delay_seen: 0,
            state_commands: 0,
            told_records: 0,
            manual_delay: false,
            engine_rate: SILENT_RATE,
            smoother: Smoother::new(SILENT_RATE),
            heard: Smoother::new(SILENT_RATE),
            generation_start: 0,
            floor: (u64::MAX, 0),
            attach_floor: None,
            unheard: None,
            line_sent: 0,
            told_on_line: 0,
            line_told: false,
            told_paused: false,
            paused_load: None,
            transport_sent: 0,
            seek_sent: 0,
            put_back: None,
            reported_heard: None,
            sent_seq: 0,
            spec: None,
            view: None,
            views: VecDeque::new(),
            tracks_sent: 0,
            current: 0,
            loaded: 0,
            next: None,
            cleared_next: None,
            nexts: VecDeque::new(),
            seek: None,
            loading: None,
            background: None,
            background_progress: None,
            load_ids: 0,
            waiting_play: None,
            music_sent: false,
            came_on_coming: false,
            cache: None,
            aux: [None, None],
            spare_aux: Vec::new(),
            spare: None,
            chosen: None,
            chosen_ran: false,
            ran_on: None,
            routes: None,
            gains: None,
            return_to_start: false,
            device_problem: None,
            media_problem: None,
            mtc: None,
            mtc_config: None,
            artnet: None,
            artnet_config: None,
            artnet_state: OutputState::Off,
            artnet_well_since: None,
            mtc_state: OutputState::Off,
            mtc_well_since: None,
            osc: None,
            osc_enabled: false,
            osc_muted: Arc::default(),
            osc_destinations: Vec::new(),
            osc_offsets: Arc::new([]),
            osc_events: HashMap::new(),
            no_osc_events: Arc::new([]),
            osc_state: None,
            osc_counted: 0,
            troubled: 0,
            fault_told: None,
            seek_number: 0,
            status: parts.status,
            chase: None,
            device_taken: None,
            timecode_in: None,
            driver: Driver::App,
            loop_range: None,
            loop_sent: None,
            tracks: Vec::new(),
            watch: Watchdog::new(epoch),
            ltc_slots: Default::default(),
            device_watch: None,
            watch_sent: None,
            music_slot: MusicSlotStatus::default(),
            incoming: None,
            clock_after: None,
            feeding_run_on: false,
            invalidated_at: None,
            run_until: None,
            run_on_due: None,
            plays_on: false,
            asked_seek: None,
            retired_maps: Vec::new(),
            reported,
            next_report: epoch,
        };
        let messages = control.messages.clone();
        let names = Arc::new(Names(control.devices.clone()));
        control.device_watch = DeviceWatch::start(names, WATCH_EVERY, move |found| {
            let _ = messages.send(Message::DeviceFound(found));
        })
        .ok();
        control.start_silent(None);
        control.publish_status();
        control
    }

    fn run(&mut self) {
        let mut next_tick = Instant::now();
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(wait) {
                Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next_tick {
                self.tick();
                next_tick = Instant::now() + CONTROL_TICK;
            }
        }
        self.shut_down();
    }

    fn shut_down(&mut self) {
        self.cancel_loading();
        // After the next track is dropped: that leaves its build in the background.
        self.drop_next();
        self.cancel_background();
        self.spare = None;
        self.mtc = None;
        self.hold();
        for slot in &mut self.ltc_slots {
            slot.out = None;
        }
        self.close_output();
    }

    fn handle(&mut self, message: Message) {
        self.disk.new_command();
        self.obey(message);
    }

    fn obey(&mut self, message: Message) {
        // Even one dropped while chasing: a wait gives up while a newer seek is queued.
        if let Message::Seek(_, _, number) = message {
            self.seek_number = self.seek_number.max(number);
        }
        match message {
            Message::Play(seq) | Message::Pause(seq, _) | Message::Seek(seq, _, _)
                if self.driver == Driver::Chase =>
            {
                self.stop_chasing();
                // Answered without moving the transport.
                self.sent_seq = seq;
                let enabled = self.return_to_start;
                self.send(Command::ReturnToStart { seq, enabled });
            }
            Message::Load(seq, spec, next) => {
                self.load(seq, spec, next.map(|next| *next), true, false);
            }
            Message::Edit(seq, spec, next, resume) => {
                let number = resume.map_or(0, |(_, number)| number);
                self.edit(seq, spec, next.map(|next| *next), resume);
                // Even when nothing was sought: no wait may stand on it.
                self.seek_number = self.seek_number.max(number);
            }
            Message::Play(seq) => {
                self.follow_standing();
                self.reopen_chosen();
                if self.run_on_due.is_some() {
                    // Playing already: the run on it waits for starts "b" on the line.
                    self.sent_seq = seq;
                } else if self.loading.is_some() {
                    self.waiting_play = Some(seq);
                } else {
                    self.sent_seq = seq;
                    let follows = self.open_unheard();
                    let stood = self
                        .unheard
                        .is_some_and(|line| line.loads == self.current && !line.moving);
                    self.turn_unheard(None, Some(true));
                    self.send(Command::Play { seq });
                    self.land_on_line_off(stood);
                    self.line_took_all(follows);
                }
            }
            Message::Pause(seq, pressed) => {
                self.waiting_play = None;
                self.sent_seq = seq;
                let follows = self.open_unheard();
                // Heard on past the press, it stops where the core takes it, not back there.
                let rendered = match self.link.shared.map.heard_rendered_until() {
                    u64::MAX => None,
                    nanos => Some(self.epoch + Duration::from_nanos(nanos)),
                };
                let heard = self
                    .unheard
                    .map(|line| (pressed + line.lead).max(rendered.unwrap_or(pressed)));
                self.turn_unheard_at(None, Some(false), heard);
                self.send(Command::Pause { seq });
                self.land_pause_on_line();
                self.line_took_all(follows);
            }
            Message::Seek(seq, position, _) => {
                self.follow_standing();
                self.sent_seq = seq;
                let follows = self.open_unheard();
                self.turn_unheard(Some(position), None);
                self.seek_to(position);
                // Not sent for a seek a newer one replaced: its landing would play unwaited blocks.
                if !self.newer_seek_queued() {
                    self.land_on_line_off(true);
                }
                self.line_took_all(follows);
                let sent = self.commands_sent + self.backlog.len() as u64;
                self.asked_seek = Some((sent, self.current, position));
            }
            Message::ReturnToStart(seq, enabled) => {
                self.sent_seq = seq;
                self.return_to_start = enabled;
                self.send(Command::ReturnToStart { seq, enabled });
            }
            Message::Routing(routes) => {
                self.routes = Some((self.output_name(), routes));
                self.send(Command::Routing(routes));
            }
            Message::Levels(levels) => {
                let (music, ltc) = gains(levels);
                self.gains = Some((music, ltc));
                self.send(Command::Gains { music, ltc });
                for slot in &mut self.ltc_slots {
                    if let Some(out) = &mut slot.out {
                        slot.unsent |= !out.control.send(LtcCommand::Gain(ltc));
                    }
                }
            }
            Message::SetDevice(device, done) => {
                self.chosen = Some(device.clone());
                self.chosen_ran = false;
                self.music_slot.wanted = device.as_ref().map(|device| device.label.clone());
                self.reopen(Some(device));
                let _ = done.send(());
            }
            Message::Next(spec, end) => {
                self.set_next(spec, end);
                self.publish_status();
            }
            Message::Mtc(config, sink) => self.set_mtc(config, sink),
            Message::MidiPorts(ports) => self.midi_ports_listed(&ports),
            Message::Artnet(config, sink) => self.set_artnet(config, sink),
            Message::Osc(setup, sink) => self.set_osc(setup, sink),
            Message::OscEvents(track_id, events) => self.set_osc_events(track_id, events),
            Message::OscState(packet) => {
                self.osc_state = packet.filter(|packet| packet.len() <= MAX_OSC_PACKET);
                self.send_osc_state();
            }
            Message::TimecodeIn(setup) => {
                self.stop_chasing();
                self.chase = setup.map(|(source, config, mode)| Chase::new(source, config, mode));
                if let Some(chase) = &mut self.chase {
                    chase.lead = shifted_lead(chase.lead, 0, self.applied_delay_nanos);
                }
                self.set_driver(match self.chase.as_ref().map(|chase| chase.mode) {
                    Some(ChaseMode::Chase) => Driver::Chase,
                    _ => Driver::App,
                });
                if self.driver == Driver::Chase {
                    self.end_loop();
                }
                self.timecode_in = self.chase.as_ref().map(|chase| TimecodeInStatus {
                    state: ChaseState::NoSignal,
                    timecode: None,
                    problem: None,
                    device: chase.source.opened_device(),
                });
                self.publish_status();
            }
            Message::ChaseSettings(config, mode) => {
                let Some(chase) = &mut self.chase else {
                    return;
                };
                chase.chaser.set_config(config);
                match mode {
                    ChaseMode::Follow => self.stop_chasing(),
                    ChaseMode::Chase => {
                        chase.mode = mode;
                        self.set_driver(Driver::Chase);
                        self.end_loop();
                    }
                }
            }
            Message::CloseTimecodeIn(done) => {
                self.stop_chasing();
                self.chase = None;
                self.timecode_in = None;
                self.publish_status();
                let _ = done.send(());
            }
            Message::StopChasing => self.stop_chasing(),
            Message::Loop(range) => {
                if self.driver != Driver::Chase {
                    self.loop_range = range;
                    self.send_loop(true);
                }
            }
            Message::SlotMix(track_id, mix, number) => self.set_slot_mix(&track_id, mix, number),
            Message::OutputDelay(nanos) => {
                self.output_delay_nanos = nanos.min(u64::from(MAX_OUTPUT_DELAY_MS) * 1_000_000);
                self.manual_delay = true;
            }
            Message::Tracks(tracks) => self.tracks = tracks,
            Message::LtcSlots(slots) => self.set_ltc_slots(slots),
            Message::DeviceFound(found) => self.device_found(found),
            Message::Preparing { id, progress } => self.prepared(id, progress),
            Message::Loaded { id, result } => {
                self.loaded(id, result);
                self.publish_status();
            }
            Message::Shutdown => {}
        }
    }

    fn set_mtc(&mut self, config: MtcConfig, sink: Option<Box<dyn MidiSink>>) {
        let change = match sink {
            Some(_) => Change::Reopen,
            None => mtc_change(
                sending(self.mtc.as_ref()),
                self.mtc_config.as_ref(),
                &config,
            ),
        };
        self.mtc_config = Some(config);
        match change {
            Change::Nothing => {}
            Change::Refeed => self.feed_mtc(),
            Change::Reopen => self.open_mtc(sink),
        }
    }

    fn open_mtc(&mut self, sink: Option<Box<dyn MidiSink>>) {
        self.mtc = None;
        self.mtc_state = OutputState::Off;
        let config = self.mtc_config.as_ref();
        if let Some(config) = config.filter(|config| config.enabled) {
            let sink = match sink {
                Some(sink) => Ok(sink),
                None => mtc::open_port(config.port.as_deref()),
            };
            let started = sink.and_then(|sink| {
                mtc::start_sender(sink, self.epoch).map_err(|error| error.to_string())
            });
            match started {
                Ok(sender) => {
                    self.mtc = Some(sender);
                    self.mtc_state = OutputState::Running;
                    self.feed_mtc();
                }
                Err(why) => self.mtc_state = OutputState::Failed(why),
            }
        }
        self.publish_status();
    }

    /// A lost port shows only once a send fails, so one that sends nothing now is opened again too.
    fn midi_ports_listed(&mut self, ports: &[String]) {
        let config = self.mtc_config.as_ref();
        // Opening the virtual port again would cut off the programs connected to it.
        let Some(port) = config.and_then(|config| config.port.as_ref()) else {
            return;
        };
        let listed = ports.contains(port);
        let now = self.epoch.elapsed().as_nanos() as u64;
        let in_use = self.playing()
            || self.plays_on_line()
            // After a pause, what the output delay holds back is still sent.
            || self.link.shared.map.in_effect(now).anchor.playing
            // A chase moves the outputs on a track it cannot play too.
            || self.chased_from(Instant::now(), Duration::ZERO).is_some();
        if !in_use || (listed && !sending(self.mtc.as_ref())) {
            self.open_mtc(None);
        }
    }

    fn set_artnet(&mut self, config: ArtnetConfig, sink: Option<Box<dyn PacketSink>>) {
        let change = match sink {
            Some(_) => Change::Reopen,
            None => artnet_change(
                sending(self.artnet.as_ref()),
                self.artnet_config.as_ref(),
                &config,
            ),
        };
        self.artnet_config = Some(config.clone());
        match change {
            Change::Nothing => return,
            Change::Refeed => {
                self.feed_artnet();
                return;
            }
            Change::Reopen => {}
        }
        self.artnet = None;
        self.artnet_state = OutputState::Off;
        let connected = match sink {
            Some(sink) if config.enabled => artnet::start_sender(sink, self.epoch)
                .map(Some)
                .map_err(|error| error.to_string()),
            _ => artnet::connect(&config, &net::interfaces(), ARTNET_PORT, self.epoch),
        };
        match connected {
            Ok(Some(sender)) => {
                self.artnet = Some(sender);
                self.artnet_state = OutputState::Running;
                self.feed_artnet();
            }
            Ok(None) => {}
            Err(why) => self.artnet_state = OutputState::Failed(why),
        }
        self.publish_status();
    }

    fn set_osc(&mut self, mut setup: OscSetup, sink: Option<Box<dyn OscSink>>) {
        setup.destinations.truncate(MAX_OSC_DESTINATIONS);
        for destination in &mut setup.destinations {
            destination.offset_ms = destination
                .offset_ms
                .clamp(-MAX_OSC_OFFSET_MS, MAX_OSC_OFFSET_MS);
        }
        let unmuted = self.osc_muted.swap(setup.muted, Ordering::Relaxed) && !setup.muted;
        let place = |destinations: &[OscDestination]| -> Vec<_> {
            (destinations.iter())
                .map(|to| (to.target, to.interface))
                .collect()
        };
        // Saving the settings again must not restart what is being sent.
        let same_place = self.osc.is_some()
            && setup.enabled
            && sink.is_none()
            && place(&self.osc_destinations) == place(&setup.destinations);
        let offsets: Vec<i32> = setup.destinations.iter().map(|to| to.offset_ms).collect();
        let moved = *self.osc_offsets != *offsets;
        if moved {
            self.osc_offsets = offsets.into();
        }
        let (old, new) = (place(&self.osc_destinations), place(&setup.destinations));
        // Each still the one it was, or one not known before: its cues are still its own.
        let same_order = old.len() == new.len()
            && (old.iter().zip(&new)).all(|(was, to)| was == to || !old.contains(to));
        self.osc_destinations = setup.destinations;
        self.osc_enabled = setup.enabled;
        if same_place {
            if moved {
                self.feed_osc();
            }
            if unmuted {
                self.send_osc_state();
            }
            return;
        }
        if !setup.enabled || !same_order {
            self.osc = None;
        }
        if setup.enabled && !self.osc_destinations.is_empty() {
            let (sink, opened): (Box<dyn OscSink>, Vec<bool>) = match sink {
                Some(sink) => (sink, vec![true; self.osc_destinations.len()]),
                None => {
                    let udp = osc::connect(&self.osc_destinations);
                    let opened = udp.opened();
                    (Box::new(udp), opened)
                }
            };
            // The sender goes on: a cue waiting for its offset goes to the new address.
            if let Some(out) = &mut self.osc {
                let mut sending = lock(&out.sink);
                let old = std::mem::replace(&mut *sending, sink);
                for count in out.counts.iter() {
                    count.sent.store(0, Ordering::Relaxed);
                    count.missed.store(0, Ordering::Relaxed);
                }
                drop(sending);
                drop(old);
                out.opened = opened;
                if moved {
                    self.feed_osc();
                }
                self.send_osc_state();
                self.osc_counted = 0;
                self.publish_status();
                return;
            }
            let counts: Arc<[Counts]> = opened.iter().map(|_| Counts::default()).collect();
            let muted = self.osc_muted.clone();
            let sink: SharedSink = Arc::new(Mutex::new(sink));
            if let Ok(sender) = osc::start_sender(sink.clone(), muted, counts.clone(), self.epoch) {
                self.osc = Some(OscOut {
                    sender,
                    sink,
                    counts,
                    opened,
                });
                self.feed_osc();
                self.send_osc_state();
            }
        }
        self.osc_counted = 0;
        self.publish_status();
    }

    fn send_osc_state(&self) {
        let (Some(out), Some(packet)) = (&self.osc, &self.osc_state) else {
            return;
        };
        if self.osc_muted.load(Ordering::Relaxed) {
            return;
        }
        for dest in 0..out.counts.len() {
            osc::send_counted(&out.sink, &out.counts, dest as u8, packet);
        }
    }

    fn osc_status(&self) -> Vec<OscOutStatus> {
        let status = |state| OscOutStatus {
            state,
            sent: 0,
            missed: 0,
        };
        (0..self.osc_destinations.len())
            .map(|index| match &self.osc {
                // Enabled with nothing running: the sender thread did not start.
                None if self.osc_enabled => status(OscOutState::Failed),
                None => status(OscOutState::Off),
                Some(out) => OscOutStatus {
                    state: if out.opened[index] {
                        OscOutState::Sending
                    } else {
                        OscOutState::Failed
                    },
                    sent: out.counts[index].sent.load(Ordering::Relaxed),
                    missed: out.counts[index].missed.load(Ordering::Relaxed),
                },
            })
            .collect()
    }

    fn osc_counted(&self) -> u64 {
        self.osc.as_ref().map_or(0, |out| {
            (out.counts.iter())
                .map(|count| {
                    count.sent.load(Ordering::Relaxed) + count.missed.load(Ordering::Relaxed)
                })
                .sum()
        })
    }

    fn set_osc_events(&mut self, track_id: String, mut events: Vec<OscEvent>) {
        events.retain(|event| event.bytes.len() <= MAX_OSC_PACKET);
        events.sort_by_key(|event| event.sample);
        let followed = self.spec.as_ref().is_some_and(|spec| spec.id == track_id)
            || (self.next.as_ref()).is_some_and(|next| next.spec.id == track_id);
        if events.is_empty() {
            self.osc_events.remove(&track_id);
        } else {
            self.osc_events.insert(track_id, events.into());
        }
        if followed {
            self.feed_osc();
        }
    }

    fn osc_track(&self, spec: &TrackSpec) -> OscTrack {
        let events = self.osc_events.get(&spec.id);
        OscTrack {
            id: spec.id.clone(),
            sample_rate: spec.sample_rate,
            end: spec.frames as i64,
            events: events.unwrap_or(&self.no_osc_events).clone(),
            offsets_ms: self.osc_offsets.clone(),
        }
    }

    fn feed_osc(&self) {
        if self.feeds_wait() {
            return;
        }
        if let Some(out) = &self.osc {
            out.sender
                .feed(self.feed_of(0, |spec| self.osc_track(spec)));
        }
    }

    /// Until the new core takes over, the senders follow the old clock: fed the new map, they
    /// would reset and wait for its first anchor. `follow_new_clock` feeds them all.
    fn feeds_wait(&self) -> bool {
        self.clock_after.is_some()
    }

    /// Tells the timecode and OSC senders which audio side and track to follow.
    fn feed_senders(&mut self) {
        self.feed_mtc();
        self.feed_artnet();
        self.feed_osc();
        self.feed_ltc();
    }

    fn feed_ltc(&mut self) {
        if self.feeds_wait() {
            return;
        }
        let feed = self.ltc_feed();
        for slot in &mut self.ltc_slots {
            if let Some(out) = &mut slot.out {
                slot.unsent |= !out.control.send(LtcCommand::Feed(feed));
            }
        }
    }

    fn ltc_track(&self, spec: &TrackSpec) -> LtcTrack {
        LtcTrack {
            rate: spec.rate,
            origin: spec.offset_frames,
            end: to_engine(spec.frames as i64, spec.sample_rate, self.engine_rate),
        }
    }

    fn ltc_feed(&self) -> LtcFeed {
        LtcFeed {
            engine_rate: self.engine_rate,
            track: self.spec.as_ref().map(|spec| self.ltc_track(spec)),
            loads: self.current,
            next: self.next_fed().map(|(spec, from, end)| {
                // Sent again, say once its music is ready, the core may still move on to it by an
                // earlier number, or run it under one already.
                let moved_on = self.link.shared.read().loads;
                let of_spec = |sent: &SentNext| sent.spec == *spec;
                let at = self
                    .nexts
                    .iter()
                    .position(|sent| sent.number == moved_on && of_spec(sent))
                    .or_else(|| self.nexts.iter().rposition(of_spec));
                let (from, last, end) = at.map_or((from, from, end), |at| {
                    let end = self.nexts[at].end;
                    let alike = |sent: &&SentNext| of_spec(sent) && sent.end == end;
                    let before = self.nexts.range(..=at).rev().take_while(alike).last();
                    let after = self.nexts.range(at..).take_while(alike).last();
                    let number = |sent: Option<&SentNext>| sent.map_or(from, |sent| sent.number);
                    (number(before), number(after), end)
                });
                let pre_roll = to_engine(
                    spec.pre_roll_samples as i64,
                    spec.sample_rate,
                    self.engine_rate,
                );
                LtcNext {
                    track: self.ltc_track(spec),
                    from,
                    last,
                    first: -pre_roll,
                    plays: end == EndAction::PlayNext,
                }
            }),
        }
    }

    fn set_ltc_slots(&mut self, slots: Vec<Option<LtcSlot>>) {
        // Let go while the slots open, then attached again: left alone it would wait for nothing.
        let attaching = self.incoming.as_ref().map(|incoming| match &self.chosen {
            Some(None) => None,
            _ => Some(DeviceRef::of(&incoming.device.info)),
        });
        self.cancel_attach();
        self.manual_delay = false;
        let mut slots = slots.into_iter();
        for index in 0..MAX_LTC_SLOTS {
            let wanted = slots.next().flatten();
            let slot = &mut self.ltc_slots[index];
            let same_device = match (&slot.wanted, &wanted) {
                (Some(old), Some(new)) => same(&old.device_ref(), &new.device_ref()),
                (old, new) => old.is_none() && new.is_none(),
            };
            if !same_device || !wanted.as_ref().is_some_and(|w| w.music) {
                slot.need = None;
            }
            slot.wanted = wanted;
            if same_device && slot.out.is_some() {
                self.sync_music(index, Instant::now());
                self.configure_ltc(index);
            } else {
                if !same_device {
                    self.close_ltc(index);
                    self.ltc_slots[index].last_channels = None;
                }
                self.open_ltc(index);
            }
        }
        if let Some(target) = attaching {
            self.attach(target);
        }
        self.publish_status();
    }

    fn open_ltc(&mut self, index: usize) {
        self.open_ltc_as(index, None);
    }

    /// `listed` is the device as the watch found it, when not the saved one.
    fn open_ltc_as(&mut self, index: usize, listed: Option<&DeviceRef>) {
        let music = self.output_ref();
        let Some(wanted) = self.ltc_slots[index].wanted.clone() else {
            self.close_ltc(index);
            self.ltc_slots[index].state = LtcSlotState::Off;
            return;
        };
        // No clock to follow: the next install, which brings one, opens the slot again.
        if self.output.is_none() {
            self.close_ltc(index);
            self.ltc_slots[index].state = LtcSlotState::Failed;
            return;
        }
        let device = wanted.device_ref();
        self.ltc_slots[index].turned_down = None;
        let incoming = self
            .incoming
            .as_ref()
            .map(|i| DeviceRef::of(&i.device.info));
        let on_music = [&music, &incoming]
            .into_iter()
            .flatten()
            .any(|music| same(music, &device));
        // Slot 1 runs on a stand-in for it: the slot tries its own, unless another holds it.
        let instead =
            music.is_some() && matches!(&self.chosen, Some(Some(chosen)) if same(chosen, &device));
        if on_music || self.slot_1_waits_for(&device) {
            self.leave_to_music(index, LtcSlotState::SameAsMusic);
            return;
        }
        if instead && self.held_by_another(index, &device) {
            self.leave_to_music(index, LtcSlotState::WithMusicInstead);
            return;
        }
        if self.ltc_slots[index].out.is_some() {
            return;
        }
        let now = Instant::now();
        let slot = &mut self.ltc_slots[index];
        let map = self.link.shared.map.clone();
        let mut made = None;
        let make = &mut |rate: u32, channels: usize| {
            let (control, mut renderer) = ltc_out(map.clone(), rate, channels);
            let meter = Arc::new(Meter::new(channels.max(1)));
            renderer.set_meter(meter.clone());
            made = Some((control, meter));
            renderer
        };
        let target = listed.unwrap_or(&device);
        let problem = match (self.devices.open_ltc(target, self.epoch, make), made) {
            (Ok(opened), Some((control, meter))) => {
                slot.last_channels = Some(opened.info.channels);
                slot.state = LtcSlotState::Running;
                slot.out = Some(LtcOut {
                    opened,
                    control,
                    meter,
                    watch: Watchdog::new(now),
                    music: None,
                    routes: [ChannelSource::Mute; MAX_CHANNELS],
                });
                self.sync_music(index, now);
                self.configure_ltc(index);
                return;
            }
            (Ok(_), None) => None,
            (Err(problem), _) => Some(problem),
        };
        let listed = self.listed(&device, problem.as_ref());
        if instead && !listed {
            self.leave_to_music(index, LtcSlotState::WithMusicInstead);
            return;
        }
        self.ltc_slots[index].state = if listed {
            LtcSlotState::Failed
        } else {
            LtcSlotState::Lost
        };
    }

    fn leave_to_music(&mut self, index: usize, state: LtcSlotState) {
        self.close_ltc(index);
        let slot = &mut self.ltc_slots[index];
        slot.state = state;
        slot.need = None;
    }

    /// Held by a slot, the device slot 1 waits for would never come back. On System default
    /// that is the one it ran on, even if the default moved meanwhile.
    fn slot_1_waits_for(&self, device: &DeviceRef) -> bool {
        self.chosen_ran
            && self.output_ref().is_none()
            && match &self.chosen {
                Some(Some(chosen)) => same(chosen, device),
                Some(None) => self.ran_on.as_ref().is_some_and(|ran| same(ran, device)),
                None => false,
            }
    }

    fn held_by_another(&self, index: usize, device: &DeviceRef) -> bool {
        self.ltc_slots.iter().enumerate().any(|(other, slot)| {
            other != index
                && slot
                    .out
                    .as_ref()
                    .is_some_and(|out| same(&DeviceRef::of(&out.opened.info), device))
        })
    }

    /// Whether `device` is listed as the watch would find it, beside the others waiting;
    /// `problem` is why it did not open.
    fn listed(&self, device: &DeviceRef, problem: Option<&Problem>) -> bool {
        if problem.is_some_and(not_listed) {
            return false;
        }
        let mut wanted = vec![device.clone()];
        wanted.extend(
            self.waiting_outputs()
                .into_iter()
                .filter(|other| !same(other, device)),
        );
        let outputs = self.devices.outputs_with_ids();
        device_watch::matches(&wanted, &self.devices_in_use(), &outputs)
            .iter()
            .any(|(found, _)| same(found, device))
    }

    fn waiting_outputs(&self) -> Vec<DeviceRef> {
        let mut wanted = Vec::new();
        if let (Some(Some(chosen)), true) = (&self.chosen, self.slot_1_waits()) {
            wanted.push(chosen.clone());
        }
        for slot in &self.ltc_slots {
            if matches!(
                slot.state,
                LtcSlotState::Lost | LtcSlotState::Failed | LtcSlotState::WithMusicInstead
            ) {
                wanted.extend(slot.wanted.as_ref().map(LtcSlot::device_ref));
            }
        }
        wanted
    }

    fn devices_in_use(&self) -> Vec<DeviceRef> {
        let ltc = self
            .ltc_slots
            .iter()
            .filter_map(|slot| slot.out.as_ref().map(|out| DeviceRef::of(&out.opened.info)));
        self.output_ref().into_iter().chain(ltc).collect()
    }

    fn configure_ltc(&mut self, index: usize) {
        // follow_new_clock feeds every slot once the new core takes over.
        let feed = (!self.feeds_wait()).then(|| self.ltc_feed());
        let gain = self.gains.map(|(_, ltc)| ltc);
        let slot = &mut self.ltc_slots[index];
        let (Some(wanted), Some(out)) = (&slot.wanted, &mut slot.out) else {
            return;
        };
        let delay = valid_delay_ms(wanted.delay_ms);
        let mut routes = ltc_routes(&wanted.routes, out.music.is_some());
        // Its fade-out is heard only on the channels it had: cut there, the music clicks.
        if out
            .music
            .as_ref()
            .is_some_and(|music| music.off_at.is_some())
        {
            for (route, sent) in routes.iter_mut().zip(out.routes) {
                if carries_music(sent) && !carries_music(*route) {
                    *route = sent;
                }
            }
        }
        out.routes = routes;
        let control = &mut out.control;
        let sent = control.send(LtcCommand::Routing(routes))
            & control.send(LtcCommand::DelayMs(delay))
            & gain.is_none_or(|gain| control.send(LtcCommand::Gain(gain)))
            & feed.is_none_or(|feed| control.send(LtcCommand::Feed(feed)));
        slot.unsent = !sent;
    }

    fn ltc_tick(&mut self) {
        let now = Instant::now();
        let live = self.link.shared.live_taps.load(Ordering::Relaxed);
        self.public.live_taps.store(live, Ordering::Relaxed);
        let music_phase = |slots: &[Slot; MAX_LTC_SLOTS]| {
            slots.each_ref().map(|slot| (slot.behind(), slot.joining()))
        };
        let phase_before = music_phase(&self.ltc_slots);
        let mut changed = false;
        for index in 0..MAX_LTC_SLOTS {
            let slot = &mut self.ltc_slots[index];
            if let Some(out) = &mut slot.out {
                while out.control.take_returned().is_some() {}
                let health = &out.opened.health;
                let again = slot.invalidated_at.is_some_and(|at| now < at + WATCH_EVERY);
                if health.invalidated().is_some() && !again {
                    slot.invalidated_at = Some(now);
                    let device = DeviceRef::of(&out.opened.info);
                    self.close_ltc(index);
                    self.open_ltc_as(index, Some(&device));
                    changed = true;
                } else if health.invalidated().is_some()
                    || health.lost().is_some()
                    || out.watch.check(health.callbacks(), now)
                {
                    self.close_ltc(index);
                    let slot = &mut self.ltc_slots[index];
                    slot.state = LtcSlotState::Lost;
                    changed = true;
                }
            }
            self.sync_music(index, now);
            if self.ltc_slots[index].unsent {
                self.configure_ltc(index);
            }
        }
        self.music_tick(now);
        changed |= music_phase(&self.ltc_slots) != phase_before;
        if changed {
            self.publish_status();
        }
    }

    /// Its tap goes back from slot 1 too.
    fn close_ltc(&mut self, index: usize) {
        let out = self.ltc_slots[index].out.take();
        if out.is_some_and(|out| out.music.is_some()) {
            self.send(Command::Tap {
                slot: index,
                tap: None,
            });
        }
    }

    fn slot_1_latency(&self) -> Option<(u64, usize)> {
        match &self.output {
            Some(Output::Device(device)) => device.health.latency(),
            _ => None,
        }
    }

    /// Nothing sounds: the app's Stop is a pause and a seek, so a drained pause counts.
    fn quiet(&self) -> bool {
        let applied = self.link.shared.read();
        // The new core stands until its seek and play apply: the planner must not measure it.
        if self.attaching(&applied) {
            return false;
        }
        let snapshot = applied.snapshot;
        match snapshot.status {
            Status::Stopped => true,
            Status::Paused => snapshot.drained,
            Status::Playing => false,
        }
    }

    fn tap_ring_frames(&self) -> usize {
        let (latency, block) = self.slot_1_latency().unwrap_or((0, 0));
        let delays = u64::from(MAX_OUTPUT_DELAY_MS) + MAX_LTC_DELAY_MS as u64;
        let most = delay_frames(delays * 1_000_000 + latency, self.engine_rate) + 2 * block;
        most.max(delay_frames(TAP_RING.as_nanos() as u64, self.engine_rate))
    }

    /// Gives an open slot a follower of slot 1 when it should play the music, and takes it
    /// away, after a fade, when it should not.
    fn sync_music(&mut self, index: usize, now: Instant) {
        let quiet = self.quiet();
        let on_device = matches!(self.output, Some(Output::Device(_)));
        let ring_frames = self.tap_ring_frames();
        let source_rate = self.engine_rate;
        let slot = &mut self.ltc_slots[index];
        let wants = on_device && slot.plays_music();
        let delay_ms = slot
            .wanted
            .as_ref()
            .map_or(0, |w| valid_delay_ms(w.delay_ms));
        let Some(out) = &mut slot.out else {
            return;
        };
        let joining = || {
            if quiet {
                MusicPhase::Ready
            } else {
                MusicPhase::Joining {
                    since: now,
                    good_since: None,
                }
            }
        };
        let mut tap_command = None;
        match &mut out.music {
            None if wants => {
                let (tap, mut follower) = follow(FollowConfig {
                    source_rate,
                    own_rate: out.opened.info.sample_rate,
                    max_block: MUSIC_PART,
                    ring_frames,
                    delay_nanos: i64::from(delay_ms) * 1_000_000,
                });
                let mut link = MusicLink::new(out.control.stats(), tap.dropped_frames(), joining());
                // Muted in the box: a `Music(false)` lost to a full queue would leave it loud.
                follower.set_gain(link.on);
                // Tried again on the next tick.
                if !out
                    .control
                    .send(LtcCommand::Follower(Some(Box::new(follower))))
                {
                    return;
                }
                if !link.on {
                    link.muted(now);
                }
                out.music = Some(link);
                slot.unsent = true;
                tap_command = Some(Command::Tap {
                    slot: index,
                    tap: Some(Box::new(tap)),
                });
            }
            Some(music) if music.detach_due(now, block_period(&out.opened)) => {
                if out.control.send(LtcCommand::Follower(None)) {
                    out.music = None;
                    slot.unsent = true;
                    tap_command = Some(Command::Tap {
                        slot: index,
                        tap: None,
                    });
                }
            }
            Some(music) if !wants && music.off_at.is_none() => music.off_at = Some(now),
            Some(music) if wants && music.off_at.is_some() => {
                music.off_at = None;
                music.planned = false;
                music.phase = joining();
            }
            _ => {}
        }
        tell_music(out, now);
        if let Some(command) = tap_command {
            self.send(command);
        }
    }

    /// Reads what each follower saw since the last tick, and plans the delay while quiet.
    fn music_tick(&mut self, now: Instant) {
        let quiet = self.quiet();
        let rate = self.engine_rate;
        let applied = self.applied_delay_nanos as f64;
        // Until the core drains, it keeps the old delay: a slot planned for the new one waits.
        let delay_ready = delay_in_place(
            self.link.shared.read().snapshot.output_delay,
            delay_frames(self.output_delay_nanos, rate),
        );
        let music_name = self.output_name();
        let slot_1 = self.slot_1_latency();
        let nanos = |frames: f64| frames * 1e9 / f64::from(rate);
        for slot in &mut self.ltc_slots {
            let delay_ms = slot
                .wanted
                .as_ref()
                .map_or(0, |w| valid_delay_ms(w.delay_ms));
            let Some(out) = &mut slot.out else {
                continue;
            };
            let Some(music) = &mut out.music else {
                continue;
            };
            if music.off_at.is_some() {
                continue;
            }
            let reading = music.stats.take();
            let first = match (slot_1, out.opened.health.latency()) {
                (Some((latency_1, _)), Some((latency_k, block_k))) => {
                    let need = first_need(
                        latency_1,
                        latency_k,
                        block_k,
                        out.opened.info.sample_rate,
                        i64::from(delay_ms) * 1_000_000,
                        rate,
                    );
                    Some((nanos(need), latency_1))
                }
                _ => None,
            };
            keep_need(&mut slot.need, first, &music_name, delay_ms);
            let lead = reading.least_lead.map(nanos);
            let dropped = music.dropped.load(Ordering::Relaxed);
            let own_fault = dropped == music.dropped_seen;
            music.dropped_seen = dropped;
            let restarts = reading.restarts.saturating_sub(music.restarts_seen);
            music.restarts_seen = reading.restarts;
            let mut measured = None;
            if quiet {
                music.low_since = None;
                music.dips.clear();
                music.restart_times.clear();
                let (began, least, under) = music
                    .window
                    .filter(|window| window.2 == applied as u64)
                    .unwrap_or((now, f64::INFINITY, applied as u64));
                let least = lead.map_or(least, |lead| lead.min(least));
                music.window = Some((began, least, under));
                if now >= began + NEED_WINDOW && least.is_finite() {
                    measured = Some(applied - least);
                    music.window = Some((now, f64::INFINITY, under));
                }
            } else {
                music.window = None;
                music.playing_tick(
                    now,
                    lead,
                    reading.hole,
                    restarts,
                    own_fault,
                    slot.need.is_some() && delay_ready,
                );
                // Muted, it still follows: what it lacks says what it needs at the stop.
                // Only a dip that lasts: one bad reading would raise D for the whole track.
                if music.phase == MusicPhase::Behind {
                    measured = music
                        .behind_need(now, lead, own_fault, applied)
                        .map(|wanted| {
                            slot.need
                                .as_ref()
                                .map_or(wanted, |kept| kept.nanos.max(wanted))
                        });
                } else {
                    music.dips.clear();
                }
            }
            if let Some(nanos) = measured {
                match &mut slot.need {
                    Some(kept) => kept.nanos = nanos,
                    None => {
                        slot.need = Some(KeptNeed {
                            nanos,
                            music: music_name.clone(),
                            latency_1: slot_1.map_or(0, |(latency, _)| latency),
                            delay_ms,
                        });
                    }
                }
            }
        }
        let on_device = matches!(self.output, Some(Output::Device(_)));
        if quiet && on_device {
            // A new slot 1 device has no block yet, so the margin would come out short.
            self.plan_delay(slot_1.is_some(), self.manual_delay);
        }
        for slot in &mut self.ltc_slots {
            if let Some(out) = &mut slot.out {
                tell_music(out, now);
            }
        }
    }

    /// With `fixed` the delay set by hand stays: only which slots fit under it is told.
    fn plan_delay(&mut self, lower: bool, fixed: bool) {
        let rate = self.engine_rate;
        let needs = self.ltc_slots.each_ref().map(|slot| {
            if !slot.plays_music() {
                return Need::Off;
            }
            slot.need.as_ref().map_or(Need::Unknown, |kept| {
                Need::Frames(kept.nanos * f64::from(rate) / 1e9)
            })
        });
        let block_1 = self.slot_1_latency().map_or(0, |(_, block)| block);
        let margin = delay_frames(MUSIC_MARGIN.as_nanos() as u64, rate) + block_1;
        let hysteresis = delay_frames(DELAY_HYSTERESIS.as_nanos() as u64, rate);
        let current = delay_frames(self.output_delay_nanos, rate);
        let max = if fixed {
            current
        } else {
            delay_frames(u64::from(MAX_OUTPUT_DELAY_MS) * 1_000_000, rate)
        };
        let DelayPlan { frames, behind } =
            plan_output_delay(current, &needs, margin, max, hysteresis, lower);
        if frames != current && !fixed {
            self.output_delay_nanos = frames_nanos(frames, rate);
        }
        for (slot, behind) in self.ltc_slots.iter_mut().zip(behind) {
            let music = slot.out.as_mut().and_then(|out| out.music.as_mut());
            if let Some(music) = music.filter(|music| music.off_at.is_none()) {
                music.phase = if behind {
                    MusicPhase::Behind
                } else {
                    MusicPhase::Ready
                };
                music.planned = !behind && slot.need.is_some();
            }
        }
    }

    fn ltc_status(&self) -> Vec<LtcSlotStatus> {
        self.ltc_slots
            .iter()
            .map(|slot| LtcSlotStatus {
                state: slot.state.clone(),
                device: slot.out.as_ref().map(|out| out.opened.info.clone()),
                last_channels: slot.last_channels,
                behind: slot.behind(),
                joining: slot.joining(),
                stand_in: slot.out.as_ref().zip(slot.wanted.as_ref()).is_some_and(
                    |(out, wanted)| !same(&DeviceRef::of(&out.opened.info), &wanted.device_ref()),
                ),
            })
            .collect()
    }

    fn feed_artnet(&self) {
        if self.feeds_wait() {
            return;
        }
        if let Some(sender) = &self.artnet {
            let offset = self
                .artnet_config
                .as_ref()
                .map_or(0, |config| config.offset_frames);
            sender.feed(self.feed(offset));
        }
    }

    fn feed_mtc(&self) {
        if self.feeds_wait() {
            return;
        }
        if let Some(sender) = &self.mtc {
            let offset = self
                .mtc_config
                .as_ref()
                .map_or(0, |config| config.offset_frames);
            sender.feed(self.feed(offset));
        }
    }

    fn feed(&self, offset_frames: i32) -> Feed {
        self.feed_of(offset_frames, |spec| (spec.rate, spec.offset_frames))
    }

    fn feed_of<T>(&self, offset_frames: i32, track: impl Fn(&TrackSpec) -> T) -> Feed<T> {
        Feed {
            map: self.link.shared.map.clone(),
            engine_rate: self.engine_rate,
            track: self.spec.as_ref().map(&track),
            offset_frames,
            loads: self.current,
            loaded: self.loaded,
            next: self.next_fed().map(|(spec, from, _)| {
                let pre_roll = to_engine(
                    spec.pre_roll_samples as i64,
                    spec.sample_rate,
                    self.engine_rate,
                );
                (track(spec), from, -pre_roll)
            }),
            runs_on: self.feeding_run_on,
        }
    }

    fn next_fed(&self) -> Option<(&TrackSpec, u64, EndAction)> {
        match &self.cleared_next {
            Some(cleared) => Some((&cleared.spec, cleared.from, cleared.end)),
            None => self
                .next
                .as_ref()
                .and_then(|next| Some((&next.spec, next.from?, next.end))),
        }
    }

    fn playing(&self) -> bool {
        let applied = self.link.shared.read();
        self.attaching(&applied) || applied.snapshot.status == Status::Playing
    }

    /// Playing, with no pause the operator sent since: a pause the stall kept from the core is
    /// kept by stopping as before. A play waiting for its music counts.
    fn runs_on(&self) -> bool {
        if self.stood_on_line(&self.link.shared.read()) {
            let moving = self.unheard.is_some_and(|line| line.moving);
            return moving || self.waiting_play.is_some();
        }
        self.playing() && (self.plays_on || self.waiting_play.is_some())
    }

    /// Before the new core has applied its seek and play, its snapshot says Stopped.
    fn attaching(&self, applied: &Applied) -> bool {
        self.run_until.is_some_and(|until| applied.commands < until)
    }

    fn output_name(&self) -> Option<String> {
        match &self.output {
            Some(Output::Device(opened)) => Some(opened.info.name.clone()),
            _ => None,
        }
    }

    fn output_ref(&self) -> Option<DeviceRef> {
        match &self.output {
            Some(Output::Device(opened)) => Some(DeviceRef::of(&opened.info)),
            _ => None,
        }
    }

    /// Moves the sound to a device (`Some`) or the silent clock (`None`). The transport stops
    /// where it was, or stays paused there, and the track is loaded again for the new rate.
    fn reopen(&mut self, target: Option<Option<DeviceRef>>) {
        self.cancel_attach();
        let kept = self.hold();
        let on_device = matches!(self.output, Some(Output::Device(_)));
        let mut opened = None;
        let mut freed = Vec::new();
        if let Some(name) = &target {
            if on_device {
                self.close_output();
            }
            // A device holds one stream: an LTC slot on it must let go before the music opens it.
            if let Some(name) = name {
                for (index, slot) in self.ltc_slots.iter_mut().enumerate() {
                    if slot.out.is_some()
                        && slot
                            .wanted
                            .as_ref()
                            .is_some_and(|w| same(&w.device_ref(), name))
                    {
                        slot.out = None;
                        freed.push(index);
                    }
                }
            }
            let mut made = None;
            let delay = self.applied_delay_nanos;
            let make = &mut |rate: u32, channels: usize| {
                let (link, renderer) = Link::new(rate, channels, delay);
                made = Some((link, rate));
                renderer
            };
            match (self.devices.open(name.as_ref(), self.epoch, make), made) {
                (Ok(device), Some((link, rate))) => opened = Some((device, link, rate)),
                (Ok(_), None) => {
                    self.device_problem =
                        Some(Problem::DeviceOpen("the device did not start".into()))
                }
                (Err(problem), _) => self.device_problem = Some(problem),
            }
        }
        let failed = opened.is_none();
        match opened {
            Some((device, link, rate)) => self.take_device(device, link, rate, kept, None),
            // A device that would not open leaves the silent clock running as it was.
            None if on_device || target.is_none() || self.output.is_none() => {
                self.close_output();
                self.start_silent(kept);
            }
            None => {}
        }
        if failed {
            if let Some(chosen) = self.chosen.clone() {
                let problem = self.device_problem.clone().filter(|_| target.is_some());
                let chosen = chosen.as_ref();
                self.music_slot.state = self.slot_1_state(chosen, problem.as_ref());
            }
        }
        // Already reopened by install when the music moved; otherwise back on their device.
        for index in freed {
            self.open_ltc(index);
        }
        self.publish_status();
    }

    fn start_silent(&mut self, kept: Option<i64>) {
        let (output, link) = self.silent_clock();
        self.install(output, link, SILENT_RATE, kept, false, None);
    }

    /// Built with the delay applied: the one wanted may have changed while it played.
    fn silent_clock(&mut self) -> (Option<Output>, Link) {
        let (link, renderer) = Link::new(SILENT_RATE, SILENT_CHANNELS, self.applied_delay_nanos);
        let late = self.public.silent_late_ns.clone();
        let output = match Silent::start(renderer, self.epoch, late) {
            Ok(silent) => Some(Output::Silent(silent)),
            Err(error) => {
                self.device_problem = Some(Problem::DeviceOpen(format!(
                    "the silent clock could not start: {error}"
                )));
                None
            }
        };
        (output, link)
    }

    /// Slot 1 lost while the transport runs: it goes on in silence from where it is heard,
    /// without waiting for a halt nobody hears.
    fn run_on_silent(&mut self) {
        self.run_on(Self::silent_clock);
    }

    /// `clock`: the clock to run on, started once the lost output is closed.
    fn run_on(&mut self, clock: impl FnOnce(&mut Self) -> (Option<Output>, Link)) {
        let lead = Duration::from_nanos(self.applied_delay_nanos) + HEARD_AFTER;
        let now = Instant::now();
        let mut heard_at = now + lead;
        // Lost again while a run on waits for "b": its line still starts then.
        if let Some(line) = self.run_on_due.and(self.unheard) {
            heard_at = heard_at.max(line.at);
        }
        let [came, mut run] = self.run_on_from([now, heard_at]);
        let first = self
            .view
            .as_deref()
            .map(|view| (view.pre_roll.1, view.rate));
        // Heard later than the lead, the lost device had "a" still to be heard: "b" starts then.
        if let (Some((position, ran)), Some((first, rate))) = (run, first) {
            if position < first {
                heard_at += Duration::from_nanos(frames_nanos((first - position) as usize, rate));
                run = Some((first, ran));
            }
        }
        let came =
            came.map(|(position, _)| first.map_or(position, |(first, _)| position.max(first)));
        let kept = run.map(|(position, _)| position);
        let came = came.or(kept).unwrap_or_default();
        if let Some(seq) = self.waiting_play.take() {
            self.sent_seq = self.sent_seq.max(seq);
        }
        self.close_output();
        let (output, link) = clock(self);
        if output.is_none() {
            // No core renders the new link: a run on would wait for it to take its commands, and
            // stay playing, until the operator stops.
            self.install(None, link, SILENT_RATE, kept, false, None);
            // Nor does a core tell it stood: it stops where the run on would have been heard, as
            // a hold would. The Play it waited for went with it.
            let mut state = lock(&self.public.state).clone();
            if state.status == Status::Playing || state.play_pending {
                if state.status == Status::Playing {
                    state.status = Status::Paused;
                    state.position_samples = kept.unwrap_or(state.position_samples);
                }
                state.play_pending = false;
                state.heard_at_unix_ms = None;
                state.seq = state.seq.max(self.sent_seq);
                self.send_state(state.clone(), true);
                *lock(&self.public.state) = state;
            }
        } else {
            self.run_on_due = (heard_at > now + lead).then(|| heard_at - lead);
            self.install(
                output,
                link,
                SILENT_RATE,
                kept,
                true,
                Some((heard_at, past_of(run, came))),
            );
            self.line_took_all(true);
            self.unheard = run.map(|(position, ran)| Unheard {
                loads: self.current,
                at: heard_at,
                position,
                moving: true,
                lead,
                ran: ran.then_some((heard_at, position)),
                first: heard_at,
                came,
            });
        }
        if let Some(chosen) = self.chosen.clone() {
            let chosen = chosen.as_ref();
            self.music_slot.state = self.slot_1_state(chosen, None);
        }
        self.publish_status();
    }

    /// Where the running line is at each of `at`, for a new core whose first sound is heard
    /// then, and whether what is heard until then runs into it.
    fn run_on_from(&mut self, at: [Instant; 2]) -> [Option<(i64, bool)>; 2] {
        // One read for both: a command applied between two could put them on different branches.
        let applied = self.link.shared.read();
        at.map(|heard_at| self.run_on_at(&applied, heard_at))
    }

    fn run_on_at(&mut self, applied: &Applied, heard_at: Instant) -> Option<(i64, bool)> {
        // What the operator sent while nothing was heard happens now, from where it asked.
        match self.asked_seek {
            Some((sent, loads, position)) if applied.commands < sent && loads == self.current => {
                Some((position, false))
            }
            // A core waiting for its run on has not started the line yet.
            _ if applied.loads == self.current
                && !self.stood_on_line(applied)
                && self.run_on_due.is_none() =>
            {
                Some((self.heard_position(applied, heard_at, true)?, true))
            }
            _ => {
                let runs = self.unheard.is_some_and(|line| {
                    line.loads == self.current
                        && line.moving
                        && line.ran == Some((line.at, line.position))
                });
                Some((self.heard_on_line(heard_at)?, runs))
            }
        }
    }

    /// Where the playhead is heard now, back on the line its run on is heard running into,
    /// while the core it runs on is not heard yet; and when that is heard.
    fn run_on_heard(&self, now: Instant) -> Option<(i64, Instant)> {
        let line = self.unheard.filter(|line| line.loads == self.current)?;
        let (at, position) = line.ran?;
        let view = self.view.as_deref()?;
        // Up to `first`, never past `at`: a turn's `at` is later than when the core is heard.
        if now >= line.first {
            // Landed a block or so later, the new core is not heard yet: the line runs on to it.
            let runs_on = line.moving && line.ran == Some((line.at, line.position));
            // The line stands until it is heard: from then on, not from now.
            return (runs_on && !self.core_heard(now))
                .then(|| self.unheard_at(now))
                .flatten()
                .map(|position| (position, now.max(line.at)));
        }
        let back = (at.duration_since(now).as_secs_f64() * f64::from(view.rate)) as i64;
        let told = position - back;
        let track = |engine| to_track(engine, view.rate, self.engine_rate);
        let span = self
            .loop_span(Some(view))
            .map(|(a, b)| (track(a), track(b)));
        let told = told.min(view.frames.1 - 1);
        let told =
            round_back(span, Some(line.came), position, told).unwrap_or(told.max(view.pre_roll.1));
        Some((told, now))
    }

    fn core_heard(&self, now: Instant) -> bool {
        let applied = self.link.shared.read();
        let nanos = now.saturating_duration_since(self.epoch).as_nanos() as u64;
        // Not the oldest anchor kept, which in_effect gives when every anchor is still ahead.
        let anchor = self.link.shared.map.in_effect(nanos).anchor;
        applied.commands >= self.settled_at
            && anchor.at_nanos <= nanos
            && anchor.playing
            && anchor.loads == applied.loads
    }

    /// Where a running install's line is at `at`, while the new core has not applied it.
    fn unheard_at(&self, at: Instant) -> Option<i64> {
        self.line_at(at, false)
    }

    /// `past_end`: for a new core to land on, so not held short of the end.
    fn line_at(&self, at: Instant, past_end: bool) -> Option<i64> {
        let line = self.unheard.filter(|line| line.loads == self.current)?;
        let Some(view) = self.view.as_deref() else {
            return Some(line.position);
        };
        let since = match line.moving {
            true => at.saturating_duration_since(line.at).as_secs_f64(),
            false => 0.0,
        };
        let mut position = line.position + (since * f64::from(view.rate)) as i64;
        let track = |engine| to_track(engine, view.rate, self.engine_rate);
        // As the core plays it: round a loop it plays into.
        if let Some((a, b)) = self
            .loop_span(Some(view))
            .map(|(a, b)| (track(a), track(b)))
        {
            if b > a && line.position < b && position >= b {
                position = a + (position - a) % (b - a);
            }
        }
        Some(match past_end {
            true => position,
            false => position.min(view.frames.1 - 1),
        })
    }

    /// Where the line is heard at `at`: before its turn, back on the line heard running into it.
    fn heard_on_line(&self, at: Instant) -> Option<i64> {
        let line = self.unheard.filter(|line| line.loads == self.current)?;
        if at >= line.at || line.ran != Some((line.at, line.position)) {
            return self.line_at(at, true);
        }
        let view = self.view.as_deref()?;
        let back = line.at.duration_since(at).as_secs_f64() * f64::from(view.rate);
        // Past the end on purpose: install lands a new core on it in the next track.
        let position = line.position - back as i64;
        let track = |engine| to_track(engine, view.rate, self.engine_rate);
        let span = self
            .loop_span(Some(view))
            .map(|(a, b)| (track(a), track(b)));
        // Where it came from is known only since the line began: before, it was not in the loop.
        let came = (at >= line.first).then_some(line.came);
        Some(
            round_back(span, came, line.position, position)
                .unwrap_or(position.max(view.pre_roll.1)),
        )
    }

    /// A core heard, then standing, never applies what is sent next: it is told on a line from
    /// where it is heard. A line its core took everything on is out of date, once its run on is.
    /// Whether the line, as it is now, has taken in all that was sent to the core.
    fn open_unheard(&mut self) -> bool {
        let applied = self.link.shared.read();
        let now = Instant::now();
        let line = self.unheard.filter(|line| line.loads == self.current);
        let follows = self.transport_sent <= self.line_sent;
        if line.is_some_and(|line| applied.commands < self.line_sent || now < line.first) {
            return follows;
        }
        if applied.loads != self.current {
            return false;
        }
        let Some(Output::Device(device)) = &self.output else {
            return false;
        };
        let latency = device.health.latency().map_or(0, |(nanos, _)| nanos);
        let lead = Duration::from_nanos(self.applied_delay_nanos + latency);
        let Some(position) = self.heard_position(&applied, now, false) else {
            return false;
        };
        let moving = applied.snapshot.status == Status::Playing;
        self.unheard = Some(Unheard {
            loads: self.current,
            at: now,
            position,
            moving,
            lead,
            ran: moving.then_some((now, position)),
            first: now,
            came: position,
        });
        true
    }

    /// The line says what the core does once it applies all sent so far.
    fn line_took_all(&mut self, follows: bool) {
        if follows {
            self.line_sent = self.commands_sent + self.backlog.len() as u64;
        }
    }

    /// A Pause, Play or Seek that a new core which stands never applies turns the line it
    /// runs on.
    fn turn_unheard(&mut self, position: Option<i64>, moving: Option<bool>) {
        self.turn_unheard_at(position, moving, None);
    }

    /// `heard`: when the turn is heard: `position`, for one sent landed by it, or a Pause.
    fn turn_unheard_at(
        &mut self,
        position: Option<i64>,
        moving: Option<bool>,
        heard: Option<Instant>,
    ) {
        let Some(line) = self.unheard.filter(|line| line.loads == self.current) else {
            return;
        };
        // Heard a lead after it is sent, as a core that ran would play it.
        let at = heard.unwrap_or_else(|| Instant::now() + line.lead);
        let sought = position.is_some();
        // A Pause taken in late stops back where it was pressed, on the line heard into it.
        let position = position.or_else(|| match heard {
            Some(heard) if heard < line.at => self.heard_on_line(heard),
            _ => self.unheard_at(at),
        });
        if let Some(position) = position {
            let runs = line.moving && line.ran == Some((line.at, line.position));
            let ran = match moving {
                _ if sought => None,
                // Heard running into this turn, whether it stops there or plays on.
                _ if runs => Some((at, position)),
                _ => line.ran,
            };
            self.unheard = Some(Unheard {
                at,
                position,
                moving: moving.unwrap_or(line.moving),
                ran,
                ..line
            });
        }
    }

    /// A core heard, then standing, comes in on the line once it calls back again, not late by
    /// as long as it stood, or stays where it stops. Sent after a Pause or a chase's play or seek,
    /// which drops a landing sent before it; a core paused never lands it, only seeks.
    fn land_on_line(&mut self) {
        self.land_on_line_off(false);
    }

    /// `stood`: a Seek, or a Play off a line that stood: a core heard early keeps where it is
    /// rather than stepping back.
    fn land_on_line_off(&mut self, stood: bool) {
        let Some(line) = self.unheard.filter(|line| line.loads == self.current) else {
            return;
        };
        if self.device_still() && self.device_callbacks() > 0 {
            let at = line.at.saturating_duration_since(self.epoch).as_nanos() as u64;
            // Only a line heard running into its turn has a past to land back on.
            let came = (line.ran == Some((line.at, line.position))).then_some(line.came);
            self.jump(line.position, false, Some((at, came, stood)));
        }
    }

    /// A core that returns to start at a Pause goes back there itself: the line does not know
    /// where the play started.
    fn land_pause_on_line(&mut self) {
        if !self.return_to_start {
            self.land_on_line();
        }
    }

    /// Phase 1 of an attach while the transport runs: opened, and nothing moved to it yet.
    fn attach(&mut self, target: Option<DeviceRef>) {
        self.cancel_attach();
        let mut freed = Vec::new();
        if let Some(name) = &target {
            // A device holds one stream: an LTC slot on it must let go before the music opens it.
            for (index, slot) in self.ltc_slots.iter_mut().enumerate() {
                if slot.out.is_some()
                    && slot
                        .wanted
                        .as_ref()
                        .is_some_and(|w| same(&w.device_ref(), name))
                {
                    slot.out = None;
                    freed.push(index);
                }
            }
        }
        let mut made = None;
        let delay = self.applied_delay_nanos;
        let make = &mut |rate: u32, channels: usize| {
            let (link, renderer) = Link::new(rate, channels, delay);
            made = Some((link, rate));
            renderer
        };
        let problem = match (self.devices.open(target.as_ref(), self.epoch, make), made) {
            (Ok(device), Some((link, rate))) => {
                // A device that failed stays failed through its tries, not told at each one.
                if self.chosen.is_some() && self.music_slot.state != MusicSlotState::Failed {
                    self.music_slot.state = MusicSlotState::Connecting;
                }
                let since = Instant::now();
                self.incoming = Some(Incoming {
                    device,
                    link,
                    rate,
                    since,
                    freed,
                });
                return;
            }
            (Ok(_), None) => Problem::DeviceOpen("the device did not start".into()),
            (Err(problem), _) => problem,
        };
        for index in freed {
            self.open_ltc(index);
        }
        if let Some(chosen) = self.chosen.clone() {
            let chosen = chosen.as_ref();
            self.music_slot.state = self.slot_1_state(chosen, Some(&problem));
        }
        self.device_problem = Some(problem);
        self.publish_status();
    }

    /// The device found is let go; the clock that runs stays.
    fn cancel_attach(&mut self) {
        if let Some(incoming) = self.incoming.take() {
            drop(incoming.device);
            for index in incoming.freed {
                self.open_ltc(index);
            }
        }
    }

    /// Phase 2, once the device found calls back and its latency is known: the new core comes
    /// in where the running line is when its first block is heard.
    fn incoming_tick(&mut self) {
        let Some(incoming) = &self.incoming else {
            return;
        };
        let health = incoming.device.health.clone();
        let since = incoming.since.elapsed();
        let started = health.callbacks() > 0;
        let failed = health.lost().or_else(|| health.invalidated()).or_else(|| {
            (!started && since >= ATTACH_WAIT).then(|| "the device did not start".to_string())
        });
        if let Some(why) = failed {
            self.cancel_attach();
            if !matches!(self.output, Some(Output::Device(_))) {
                if let Some(chosen) = self.chosen.clone() {
                    let chosen = chosen.as_ref();
                    self.music_slot.state = self.slot_1_state(chosen, None);
                }
                // A stream opened again for an invalidated one had no loss told yet.
                if self.device_problem.is_none() {
                    self.device_problem = Some(Problem::DeviceLost(why));
                }
            }
            self.publish_status();
            return;
        }
        let latency = health.latency();
        if latency.is_none() && !(started && since >= LATENCY_WAIT) {
            return;
        }
        let Some(Incoming {
            device, link, rate, ..
        }) = self.incoming.take()
        else {
            return;
        };
        let (latency, block) = latency.map_or((0, 0), |(nanos, frames)| {
            (nanos, frames_nanos(frames, rate))
        });
        let now = Instant::now();
        // The standing core stamps each block with when it is heard: its next one plays first.
        let heard_at = match link.shared.map.read().at_nanos {
            0 => now + Duration::from_nanos(self.applied_delay_nanos + latency + block),
            at => self.epoch + Duration::from_nanos(at + block),
        };
        // Not told its block, it takes the last block for the next: that one may be heard already.
        let heard_at = heard_at.max(now);
        let lead = heard_at - now;
        // Back while a run on in silence waits for "b" to be heard: it waits here as long.
        let waits = (self.run_on_due)
            .and(self.unheard)
            .map(|line| line.at)
            .filter(|&at| at > heard_at);
        let heard_at = waits.unwrap_or(heard_at);
        let ahead = heard_at - now;
        let runs = self.runs_on();
        let chased = self.chased_from(now, ahead).filter(|_| runs);
        let [came, ran] = match chased {
            None if runs => self.run_on_from([now, heard_at]),
            _ => [None, None],
        };
        let came = came.map(|(position, _)| position);
        let run = match chased {
            Some(position) => Some((position, false)),
            None if runs => ran,
            None => self.hold().map(|position| (position, false)),
        };
        let kept = run.map(|(position, _)| position);
        let came = came.or(kept).unwrap_or_default();
        let heard = runs.then_some((heard_at, past_of(run, came)));
        self.run_on_due = waits.map(|at| at - lead);
        self.take_device(device, link, rate, kept, heard);
        if runs {
            self.line_took_all(true);
            self.unheard = run.map(|(position, ran)| Unheard {
                loads: self.current,
                at: heard_at,
                position,
                moving: true,
                lead,
                ran: ran.then_some((heard_at, position)),
                first: heard_at,
                came,
            });
        }
        if let (Some(_), Some(chase)) = (chased, &mut self.chase) {
            // Its seek is the one the lead is learnt from.
            chase.moved = Some(now);
            chase.off_since = None;
            let (applied_at, lead) = (self.settled_at, ahead.as_secs_f64());
            chase.probe = Some(Probe { applied_at, lead });
        }
        self.publish_status();
    }

    /// Driven by timecode, where the timecode is `ahead` from `now`, in the track.
    fn chased_from(&mut self, now: Instant, ahead: Duration) -> Option<i64> {
        let spec = self.spec.as_ref()?;
        if self.driver != Driver::Chase {
            return None;
        }
        let chase = self.chase.as_mut()?;
        let (ChaseState::Locked { rate } | ChaseState::Freewheel { rate }) =
            chase.chaser.state_at(now)
        else {
            return None;
        };
        let frame = chase.chaser.position_ahead(now, ahead)?;
        let samples = track_samples(frame, rate, spec);
        // Outside the track the next chase tick holds at its end, as drive does: until then the
        // line runs on unbroken rather than jump to that end and play from there.
        in_track(samples, spec).then(|| samples.round() as i64)
    }

    /// `runs`: on at once, the device's next block heard then.
    fn take_device(
        &mut self,
        device: Opened,
        link: Link,
        rate: u32,
        kept: Option<i64>,
        runs: Option<(Instant, Option<i64>)>,
    ) {
        self.close_output();
        self.device_taken = Some(Instant::now());
        self.device_problem = None;
        self.chosen_ran = true;
        self.ran_on = Some(DeviceRef {
            id: ran_on_id(&self.chosen, device.info.id.clone()),
            ..DeviceRef::of(&device.info)
        });
        self.music_slot.state = MusicSlotState::Running;
        self.music_slot.last_channels = Some(device.info.channels);
        let output = Some(Output::Device(device));
        self.install(output, link, rate, kept, runs.is_some(), runs);
    }

    /// The track position the line of the current link reaches at `at`, round a loop the core takes.
    /// `past_end`: for a new core to land on, so not held short of the end.
    fn heard_position(&mut self, applied: &Applied, at: Instant, past_end: bool) -> Option<i64> {
        let view = self.view_of(applied.loads)?;
        let snapshot = applied.snapshot;
        let mut position = snapshot.position;
        let (mut until, mut switched) = (u64::MAX, false);
        // Just installed, not followed yet. When what it rendered is heard comes with the snapshot:
        // read from the map, it could belong to a later render.
        if self.smoother.generation() != Some(snapshot.generation) {
            let anchor = self.link.shared.map.read();
            until = applied.until;
            // Short of `until` only "b" waits for "a" to end: a seek there lands as it did.
            switched = anchor.loads != applied.loads;
            self.smoother.update(anchor);
        }
        let nanos = at.saturating_duration_since(self.epoch).as_nanos() as u64;
        let rate = self.smoother.nanos_per_sample();
        if snapshot.status == Status::Playing
            && self.smoother.generation() == Some(snapshot.generation)
        {
            position = (self.link.shared.map)
                .short_of_jump(nanos, snapshot.generation, rate)
                .unwrap_or_else(|| self.smoother.position_at(nanos));
        } else if snapshot.status == Status::Playing && past_end {
            // Past the switch, its anchor not read yet: the snapshot is where the block ends,
            // heard at `until`.
            if until != u64::MAX && (nanos >= until || switched) {
                position += ((nanos as f64 - until as f64) / rate) as i64;
            }
        }
        // The core loops only while short of B: past it, as with a loop set behind, it plays on.
        match snapshot
            .loop_span
            .filter(|&(a, b)| b > a && snapshot.position < b)
        {
            Some((a, b)) if position >= b => position = a + (position - a) % (b - a),
            Some(_) => {}
            // Short of the end, the core plays its end action; past it, it would start again.
            None if !past_end => position = position.min(view.frames.0 - 1),
            None => {}
        }
        Some(self.to_track(Some(&view), applied.loads, position))
    }

    /// Pauses if playing, and gives the track position the transport stands at.
    fn hold(&mut self) -> Option<i64> {
        // Before the Halt: a transport held while it plays stops, as does a chase held. As sent,
        // not as told: a Pause or a Play sent may not be told yet.
        self.told_paused = self.driver != Driver::Chase && !self.plays_on && {
            let shown = lock(&self.public.state);
            // A Pause the core took in before a report: the core says so, the state not yet.
            let applied = self.link.shared.read();
            let core = (applied.loads == self.current).then_some(applied.snapshot.status);
            (shown.status == Status::Paused || core.is_some_and(|core| core != Status::Stopped))
                && shown.track_id.as_deref() == self.spec.as_ref().map(|spec| spec.id.as_str())
        };
        let playing = self.playing();
        if playing {
            let applied = self.link.shared.read().commands;
            let follows = self.transport_sent <= self.line_sent && applied < self.line_sent;
            self.send(Command::Halt);
            self.line_took_all(follows);
        }
        // The fade has to come out of the delay line before the stream may close.
        let drained = |control: &Self| control.link.shared.read().snapshot.drained;
        if playing || !drained(self) {
            let until = Instant::now() + HALT_WAIT + Duration::from_nanos(self.applied_delay_nanos);
            let mut beat = (self.device_callbacks(), Instant::now());
            // A lost device is not heard: the halt is enough, not the line.
            let done =
                |control: &Self| drained(control) || (control.output_lost() && !control.playing());
            while !done(self) && Instant::now() < until {
                thread::sleep(Duration::from_millis(2));
                let now = Instant::now();
                match &self.output {
                    // Nothing renders, so nothing drains it.
                    None => break,
                    Some(Output::Silent(_)) => {}
                    Some(Output::Device(_)) => {
                        let count = self.device_callbacks();
                        if count != beat.0 {
                            beat = (count, now);
                        } else if now >= beat.1 + self.stall_after() {
                            // A device that stopped calling back will not drain it.
                            break;
                        }
                    }
                }
            }
        }
        self.report();
        let applied = self.link.shared.read();
        // A load the core never applied starts from its own place, not the old track's.
        if applied.loads != self.current || self.stood_on_line(&applied) {
            // Opened while stopped there is no line: the core was sent to the last seek.
            let sought = self.seek.filter(|(loads, ..)| *loads == self.current);
            return self
                .unheard_at(Instant::now())
                .or(sought.map(|(_, _, track)| track));
        }
        let view = self.view_of(applied.loads)?;
        Some(self.to_track(Some(&view), applied.loads, applied.snapshot.position))
    }

    /// A core that took its install, then stood with what was sent since not applied: it runs
    /// on the line, which what was sent turned.
    fn stood_on_line(&self, applied: &Applied) -> bool {
        // Sent past the line, or all of it applied: the core says more than the line.
        applied.commands < self.line_sent
            && self.transport_sent <= self.line_sent
            && self.device_still()
            && self.unheard.is_some_and(|line| line.loads == self.current)
    }

    /// Standing on a line a Play turned: it plays, though the core has not taken the Play.
    fn plays_on_line(&self) -> bool {
        self.stood_on_line(&self.link.shared.read()) && self.unheard.is_some_and(|line| line.moving)
    }

    fn device_still(&self) -> bool {
        matches!(self.output, Some(Output::Device(_)))
            && self.watch.moved_at.elapsed() >= self.stall_after()
    }

    fn device_callbacks(&self) -> u64 {
        match &self.output {
            Some(Output::Device(device)) => device.health.callbacks(),
            _ => 0,
        }
    }

    fn output_lost(&self) -> bool {
        matches!(&self.output, Some(Output::Device(device)) if device.health.lost().is_some())
    }

    /// Three of the device's callbacks, and at least `HALT_STALL`: one or two late callbacks
    /// are scheduling jitter, and a stall past the latency only delays a close by that much.
    fn stall_after(&self) -> Duration {
        let block = match &self.output {
            Some(Output::Device(device)) => device.health.latency().map_or(0, |(_, frames)| frames),
            _ => 0,
        };
        let rate = u64::from(self.engine_rate.max(1));
        (3 * Duration::from_nanos(block as u64 * 1_000_000_000 / rate)).max(HALT_STALL)
    }

    fn close_output(&mut self) {
        match self.output.take() {
            Some(Output::Silent(silent)) => drop(silent.stop()),
            Some(Output::Device(device)) => drop(device),
            None => {}
        }
    }

    /// `runs`: on from `kept` at once, with nothing waited for; heard from `heard_at` if the
    /// new core has a block heard then.
    fn install(
        &mut self,
        output: Option<Output>,
        link: Link,
        rate: u32,
        kept: Option<i64>,
        runs: bool,
        heard: Option<(Instant, Option<i64>)>,
    ) {
        debug_assert!(
            !runs || self.output.is_none(),
            "running on, the output is closed first"
        );
        let paused = std::mem::take(&mut self.told_paused) && !runs;
        let due = self
            .run_on_due
            .take()
            .filter(|&due| runs && due > Instant::now());
        self.paused_load = None;
        // A link that never took over is not followed: the outputs stay on the clock before it.
        let pending = self.clock_after.take();
        self.run_until = None;
        self.unheard = None;
        self.line_told = false;
        self.output = output;
        let old = std::mem::replace(&mut self.link, link);
        self.clock_after = Some(pending.unwrap_or_else(|| old.shared.map.clone()));
        if runs {
            // Its output is closed: until the new core takes over, the senders run on along
            // this clock and hold nothing back for a render that never comes.
            if let Some(old) = &self.clock_after {
                old.renders_no_more();
            }
        }
        self.engine_rate = rate;
        self.smoother = Smoother::new(rate);
        self.heard = Smoother::new(rate);
        self.generation_start = 0;
        self.floor = (u64::MAX, 0);
        self.views.clear();
        self.tracks_sent = 0;
        self.current = 0;
        self.loaded = 0;
        self.nexts.clear();
        self.cleared_next = None;
        self.refresh_next();
        // Numbered on the old core: on this one it would match loads it never had.
        self.loop_sent = None;
        self.outstanding = 0;
        self.taps_outstanding = 0;
        self.commands_sent = 0;
        self.line_sent = 0;
        self.told_on_line = 0;
        self.transport_sent = 0;
        self.seek_sent = 0;
        self.put_back = None;
        self.state_commands = 0;
        self.told_records = 0;
        self.backlog.clear();
        self.seek = None;
        // Counted on the old core: on this one it would look unapplied.
        self.asked_seek = None;
        self.watch = Watchdog::new(Instant::now());
        if let Some(chase) = &mut self.chase {
            chase.learn_again();
            // Sent to the old core, which may never have applied it: the new one is at kept.
            chase.held = None;
        }
        let applied = self.link.shared.read().snapshot.output_delay;
        self.delay_sent = applied;
        self.delay_seen = applied;
        self.delay_applied(applied);
        if let Some((music, ltc)) = self.gains {
            self.send(Command::Gains { music, ltc });
        }
        let name = self.output_name();
        if let Some((_, routes)) = self.routes.as_ref().filter(|(set_for, _)| *set_for == name) {
            let routes = *routes;
            self.send(Command::Routing(routes));
        }
        let (seq, enabled) = (self.sent_seq, self.return_to_start);
        self.send(Command::ReturnToStart { seq, enabled });
        if self.driver == Driver::Chase {
            self.send(Command::HoldAtEnd(true));
        }
        if self.spec.is_some() {
            self.install_track(!runs);
            if let Some(mut position) = kept {
                let mut heard = heard.map(|(at, came)| {
                    (at.duration_since(self.epoch).as_nanos() as u64, came, false)
                });
                // Run on past the end: landed at it as much earlier, it plays on as the old would.
                if let (Some(view), Some((at, ..))) = (self.view.as_deref(), heard.as_mut()) {
                    let over = position - (view.frames.1 - 1);
                    if over > 0 {
                        *at = at.saturating_sub(frames_nanos(over as usize, view.rate));
                        position = view.frames.1 - 1;
                    }
                }
                self.jump(position, !runs, heard);
            }
            if paused {
                self.paused_load = Some(self.current);
                let seq = self.sent_seq;
                self.send(Command::Hold { seq });
            }
        }
        if runs && due.is_none() {
            let seq = self.sent_seq;
            self.send(Command::RunOn { seq });
        }
        self.settled_at = self.commands_sent + self.backlog.len() as u64;
        if runs {
            self.run_until = Some(self.settled_at);
            if due.is_some() {
                // Settled only by the run on it waits for, which the transport asks for already.
                self.run_on_due = due;
                self.plays_on = true;
                self.settled_at = u64::MAX;
                self.run_until = Some(u64::MAX);
            }
            let shown = lock(&self.public.state);
            self.attach_floor = (shown.status == Status::Playing)
                .then(|| (shown.track_id.clone(), shown.position_samples));
        } else if let Some(old) = self.clock_after.take() {
            self.follow_new_clock(&old, false);
        }
    }

    /// Clock before feed: a slot fed for the new core must already read its map. `runs_on`:
    /// the new core took over running, from where the old one was.
    fn follow_new_clock(&mut self, old: &Arc<TimeMap>, runs_on: bool) {
        let following = self.follow_clock(old);
        for index in (0..MAX_LTC_SLOTS).filter(|&index| !following[index]) {
            self.close_ltc(index);
            self.open_ltc(index);
        }
        self.feeding_run_on = runs_on;
        self.feed_senders();
        self.feeding_run_on = false;
    }

    /// The LTC devices follow the music device's clock: this one's, from now on. A slot still
    /// open keeps its stream; its music came from the old core, so it follows again. The others
    /// are to be opened again.
    fn follow_clock(&mut self, old: &Arc<TimeMap>) -> [bool; MAX_LTC_SLOTS] {
        let music = self.output_ref();
        let map = self.link.shared.map.clone();
        let clocked = self.output.is_some();
        // A slot running on the device slot 1 now waits for is opened again, to give it back.
        let given_back = self.ltc_slots.each_ref().map(|slot| {
            slot.wanted
                .as_ref()
                .is_some_and(|wanted| self.slot_1_waits_for(&wanted.device_ref()))
        });
        let mut kept_slots = [false; MAX_LTC_SLOTS];
        for ((slot, kept_slot), given_back) in self
            .ltc_slots
            .iter_mut()
            .zip(&mut kept_slots)
            .zip(given_back)
        {
            let elsewhere = !given_back
                && slot.wanted.as_ref().is_some_and(|wanted| {
                    !music
                        .as_ref()
                        .is_some_and(|music| same(music, &wanted.device_ref()))
                });
            let kept = clocked
                && elsewhere
                && slot.out.as_mut().is_some_and(|out| {
                    out.control.send(LtcCommand::Clock(map.clone()))
                        && (out.music.is_none() || out.control.send(LtcCommand::Follower(None)))
                });
            if kept {
                if let Some(out) = &mut slot.out {
                    out.music = None;
                }
                slot.unsent = true;
                *kept_slot = true;
            }
        }
        if kept_slots.contains(&true) {
            self.retired_maps.push(old.clone());
        }
        kept_slots
    }

    fn heard_in(&self) -> Duration {
        Duration::from_nanos(self.applied_delay_nanos + self.device_latency().unwrap_or(0))
    }

    fn device_latency(&self) -> Option<u64> {
        match &self.output {
            Some(Output::Device(device)) => device.health.latency().map(|(nanos, _)| nanos),
            _ => None,
        }
    }

    /// In frames at `engine_rate`; a new core at another rate holding the same time moves nothing.
    fn delay_applied(&mut self, frames: usize) {
        let nanos = frames_nanos(frames, self.engine_rate);
        if nanos != self.applied_delay_nanos {
            if let Some(chase) = &mut self.chase {
                chase.lead = shifted_lead(chase.lead, self.applied_delay_nanos, nanos);
            }
            self.applied_delay_nanos = nanos;
        }
    }

    /// The core keeps a new delay until nothing sounds, so it is sent once.
    fn follow_delay(&mut self) {
        let applied = self.link.shared.read().snapshot.output_delay;
        self.delay_seen = applied;
        let before = self.applied_delay_nanos;
        self.delay_applied(applied);
        if self.applied_delay_nanos != before {
            self.publish_status();
        }
        let wanted = delay_frames(self.output_delay_nanos, self.engine_rate);
        if wanted != self.delay_sent {
            self.delay_sent = wanted;
            self.send(Command::OutputDelay { frames: wanted });
        }
    }

    /// Held until its blocks are there, so that the core and every output jump together.
    fn seek_to(&mut self, position: i64) {
        self.jump(position, true, None);
    }

    /// `heard`: when the position is meant to be heard, where the line came from, and whether it
    /// stood: see `Command::SeekHeard`.
    fn jump(&mut self, position: i64, wait: bool, heard: Option<(u64, Option<i64>, bool)>) {
        // A seek, asked for or the chase's, is told where it went: a nudge back is not held on
        // the line told before it. An install sets its floor after this.
        self.attach_floor = None;
        let (position, heard) = match &self.view {
            Some(view) => {
                let engine = |at| to_engine(at, view.rate, self.engine_rate);
                self.seek = Some((self.current, engine(position), position));
                (
                    engine(position),
                    heard.map(|(at, came, stood)| (at, came.map(engine), stood)),
                )
            }
            None => (position, heard),
        };
        self.pin_and_seek(position, wait, heard);
    }

    /// The slots are waited for as the music is: a slot late by a block comes in late.
    fn pin_and_seek(&mut self, position: i64, wait: bool, heard: Option<(u64, Option<i64>, bool)>) {
        let mut targets: Vec<(Arc<BlockStream>, i64)> = self
            .aux_streams()
            .into_iter()
            .map(|(stream, offset)| (stream, position - offset))
            .collect();
        if let Some(stream) = self.current_stream() {
            targets.push((stream, position));
        }
        for (stream, at) in &targets {
            stream.pin(Some(*at));
        }
        if wait {
            self.wait_for_refs(&targets);
            // Sent on, the audio side would play blocks nobody waited for until the newer one.
            if self.newer_seek_queued() {
                return;
            }
        }
        let seq = self.sent_seq;
        self.send(match heard {
            Some((heard_at, came, stood)) => Command::SeekHeard {
                seq,
                position,
                heard_at,
                came,
                stood,
            },
            None => Command::Seek { seq, position },
        });
    }

    /// Not while the timecode coming in drives: a short silence beats falling behind it.
    fn wait_for(&self, stream: &BlockStream, position: i64) -> bool {
        self.wait_for_refs(&[(stream, position)])
    }

    fn wait_for_refs<S: Deref<Target = BlockStream>>(&self, targets: &[(S, i64)]) -> bool {
        self.wait_for_refs_or(targets, || false)
    }

    fn wait_for_refs_or<S: Deref<Target = BlockStream>>(
        &self,
        targets: &[(S, i64)],
        newer: impl Fn() -> bool,
    ) -> bool {
        if self.driver == Driver::Chase {
            return false;
        }
        wait_for_all_blocks(targets, || self.newer_seek_queued() || newer())
    }

    fn newer_seek_queued(&self) -> bool {
        self.public.seeks.load(Ordering::Relaxed) > self.seek_number
    }

    fn current_stream(&self) -> Option<Arc<BlockStream>> {
        let source = self.spec.as_ref()?.source()?;
        let cached = self
            .cache
            .as_ref()
            .filter(|cached| cached.source == source && cached.engine_rate == self.engine_rate)?;
        match &cached.media {
            Music::Stream(stream) => Some(stream.clone()),
            Music::Memory(_) => None,
        }
    }

    fn edit(
        &mut self,
        seq: u64,
        spec: TrackSpec,
        next: Option<(TrackSpec, EndAction)>,
        resume: Option<(Resume, u64)>,
    ) {
        // The audio side may be on the next track before the control thread follows it there.
        self.follow(self.link.shared.read().loads);
        if (self.spec.as_ref()).is_some_and(|current| current.id != spec.id) {
            // One change can edit the track it is on too, and the app sends that only here.
            if let Some((next, _)) = &next {
                self.retime(next, self.new_length(next));
            }
            self.answer(seq);
            return;
        }
        let again = !same_file(self.spec.as_ref(), Some(&spec));
        // Asked once: the core may reach its end at any moment.
        let new_length = self.new_length(&spec);
        // A chase puts it at the timecode itself; one that plays on needs no putting back.
        let stays = self.driver == Driver::Chase || new_length;
        let Some((resume, number)) = resume.filter(|_| !stays) else {
            self.load(seq, Some(spec), next, again, new_length);
            return;
        };
        // Only what comes last answers `seq`: the app must not take the stop before it for it.
        let before = seq.saturating_sub(1);
        self.load(before, Some(spec), next, again, false);
        let sought = if resume.play { before } else { seq };
        self.obey(Message::Seek(sought, resume.position_samples, number));
        if resume.play {
            self.obey(Message::Play(seq));
        }
    }

    /// Answers `seq` without moving the transport.
    fn answer(&mut self, seq: u64) {
        self.sent_seq = seq;
        let enabled = self.return_to_start;
        self.send(Command::ReturnToStart { seq, enabled });
    }

    /// `again`: files that changed on disk are read again. Not for an edit of the track loaded,
    /// which may be playing. `new_length`: what `new_length` says of `spec`.
    fn load(
        &mut self,
        seq: u64,
        spec: Option<TrackSpec>,
        next: Option<(TrackSpec, EndAction)>,
        again: bool,
        new_length: bool,
    ) {
        // The same music with another timecode: retimed where it plays. Anything else is loaded
        // again, the same track too: the core may have run on from it already.
        let new_timecode = matches!((&spec, &self.spec), (Some(a), Some(b))
            if (a.rate, a.offset_frames) != (b.rate, b.offset_frames));
        if (new_timecode || new_length)
            && (spec.as_ref()).is_some_and(|spec| self.retime(spec, new_length))
        {
            self.answer(seq);
            // Without one, the app's next command follows and the next track's music waits for it.
            if let Some((next, end)) = next {
                self.set_next(Some(next), end);
            }
            self.publish_status();
            return;
        }
        self.sent_seq = seq;
        self.waiting_play = None;
        if let Some(chase) = &mut self.chase {
            chase.held = None;
            // What it moved was the track before: there is nothing to settle.
            chase.moved = None;
        }
        self.media_problem = None;
        self.fault_told = None;
        let wanted = spec.as_ref().and_then(TrackSpec::source);
        let same_next = same_file(
            self.next.as_ref().map(|next| &next.spec),
            next.as_ref().map(|(next, _)| next),
        );
        // A plain load is followed by the app's next track; one it carries comes with it.
        self.drop_next();
        if again || !same_next {
            self.forget_changed(again);
        } else if let (Some(new), Some(old)) = (&spec, &self.spec) {
            // Only a file the edit adds: the disk is not asked for any other.
            self.spare_aux.retain(|aux| {
                let path = Some(aux.path.as_path());
                let added = aux_paths(new).contains(&path) && !aux_paths(old).contains(&path);
                !added || !self.disk.changed(&aux.held())
            });
        }
        // Loading the track that was next: its music is ready already.
        if let Some(spare) = self
            .spare
            .take_if(|spare| Some(&spare.source) == wanted.as_ref())
        {
            self.cache = Some(spare);
        }
        if spec.is_none() {
            self.spare = None;
        }
        let next = next.filter(|_| spec.is_some());
        // Wanted before the load reads anything: its first trim must keep the next track's cache.
        // The aux of the track that was next are left to the current one, as before.
        if let Some((next_spec, end)) = next.as_ref().filter(|(_, end)| *end != EndAction::Stop) {
            self.next = Some(self.new_next(next_spec.clone(), *end, &mut Vec::new()));
        }
        match spec {
            None => {
                self.cancel_loading();
                self.aux = [None, None];
                self.spare_aux.clear();
                self.spec = None;
                self.view = None;
                self.seek = None;
                self.send_load(None, None, true);
            }
            Some(mut spec) => {
                if spec.sample_rate == 0 {
                    self.media_problem = Some(Problem::Media(MediaProblem::plain(
                        "the track has no sample rate",
                    )));
                    spec.sample_rate = self.engine_rate;
                    spec.media = None;
                }
                self.spec = Some(spec);
                self.install_track(true);
            }
        }
        // After the install: the current track takes the music under way first.
        if let Some((next_spec, end)) = next {
            let wanted = next_spec.source().filter(|_| end != EndAction::Stop);
            self.keep_for_next(next_spec.source(), wanted);
            self.prepare_next();
            self.prepare_aux();
        }
        self.publish_status();
    }

    /// Sends the current track to the audio side, with its music if it is decoded already.
    /// `wait`: for the blocks at its start, when cached as a stream.
    fn install_track(&mut self, wait: bool) {
        let Some(spec) = self.spec.clone() else {
            return;
        };
        let mut pool: Vec<Aux> = std::mem::take(&mut self.spare_aux);
        pool.extend(self.aux.iter_mut().filter_map(Option::take));
        self.aux = aux_slots(&spec, self.engine_rate, &mut pool);
        let view = self.view_for(&spec);
        let mut media = None;
        match spec.source() {
            None => self.cancel_loading(),
            Some(source) => match self
                .cache
                .as_ref()
                .filter(|cached| cached.source == source && cached.engine_rate == self.engine_rate)
                .map(|cached| (cached.file_rate, cached.media.clone()))
            {
                Some((file_rate, cached)) => {
                    self.cancel_loading();
                    if let Music::Stream(stream) = &cached {
                        // Played before, maybe far from its start.
                        stream.pin(Some(0));
                        if wait {
                            self.wait_for(stream, 0);
                        }
                    }
                    if file_rate == spec.sample_rate {
                        media = Some(cached);
                    } else {
                        self.media_problem = Some(rate_problem(file_rate, spec.sample_rate));
                    }
                }
                None => {
                    let same = self.loading.as_ref().is_some_and(|loading| {
                        loading.source == source && loading.engine_rate == self.engine_rate
                    });
                    if !same {
                        self.cancel_loading();
                        // Two tracks of music held while a third decodes is too much memory.
                        self.cache = None;
                        self.start_loading(source);
                    }
                }
            },
        }
        self.view = Some(view.clone());
        self.seek = None;
        self.send_load(Some(view), media, true);
        self.prepare_aux();
    }

    fn view_for(&self, spec: &TrackSpec) -> Arc<View> {
        let engine = |samples: u64| to_engine(samples as i64, spec.sample_rate, self.engine_rate);
        Arc::new(View {
            id: spec.id.clone(),
            rate: spec.sample_rate,
            pre_roll: (
                -engine(spec.pre_roll_samples),
                -(spec.pre_roll_samples as i64),
            ),
            frames: (engine(spec.frames), spec.frames as i64),
        })
    }

    fn send_load(&mut self, view: Option<Arc<View>>, media: Option<Music>, asked: bool) {
        self.music_sent = plays(media.is_some(), view.as_deref());
        self.came_on_coming = false;
        let track = match (&self.spec, &view) {
            (Some(spec), Some(view)) => Some(Arc::new(self.loaded_track(
                spec,
                view,
                media,
                aux_music(&self.aux),
            ))),
            _ => None,
        };
        self.tracks_sent += 1;
        self.current = self.tracks_sent;
        if asked {
            self.loaded = self.current;
        }
        self.views.push_back((self.current, view));
        let seq = self.sent_seq;
        self.send(Command::Load { seq, track });
        for (stream, offset) in self.aux_streams() {
            stream.pin(Some(-offset));
        }
        self.send_loop(false);
        // A load clears the next track on the audio side.
        self.nexts.clear();
        self.cleared_next = None;
        if let Some(next) = self.next.as_mut() {
            next.from = None;
            self.send_next();
        }
        // The senders find the track by its load number: the decoded music is a new one.
        self.feed_senders();
    }

    /// Forgets the music of files that changed on disk: what a dropped next track left, and the
    /// loaded track's if `loaded`.
    fn forget_changed(&mut self, loaded: bool) {
        let mut held = Vec::new();
        if loaded {
            held.extend(self.cache.iter().map(Cached::held));
            held.extend(self.loading.iter().map(Loading::held));
            held.extend(self.aux.iter().flatten().map(Aux::held));
        }
        held.extend(self.spare.iter().map(Cached::held));
        held.extend(self.background.iter().map(Loading::held));
        held.extend(self.spare_aux.iter().map(Aux::held));
        let changed = self.disk.all_changed(held);
        let changed = |file: &FileRead| changed.iter().any(|one| Arc::ptr_eq(one, file));
        if loaded {
            self.cache.take_if(|cached| changed(&cached.file));
            if (self.loading.as_ref()).is_some_and(|loading| changed(&loading.file)) {
                self.cancel_loading();
            }
            for aux in &mut self.aux {
                aux.take_if(|aux| changed(&aux.file));
            }
        }
        self.spare.take_if(|spare| changed(&spare.file));
        if (self.background.as_ref()).is_some_and(|loading| changed(&loading.file)) {
            self.cancel_background();
        }
        self.spare_aux.retain(|aux| !changed(&aux.file));
    }

    fn cancel_loading(&mut self) {
        if let Some(loading) = self.loading.take() {
            loading.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn start_loading(&mut self, source: Source) {
        // The current track's music comes first; the next one's goes on from where it was after.
        if let Some(loading) = self.next.as_mut().and_then(|next| next.loading.take()) {
            self.keep_background(loading);
        }
        self.loading = match self.adopt(&source) {
            Some(loading) => {
                let track_id = self.spec.as_ref().map(|spec| spec.id.clone());
                self.show_background_progress(&loading, track_id);
                Some(loading)
            }
            None => self.spawn_loading(source, false),
        };
    }

    fn show_background_progress(&mut self, loading: &Loading, track_id: Option<String>) {
        let progress = self.background_progress.take();
        if let Some((progress, track_id)) = progress.zip(track_id) {
            self.preparing = Some((loading.id, Preparing { track_id, progress }));
        }
    }

    /// A cache build thrown away costs minutes, so it goes on until no track wants it.
    fn keep_background(&mut self, loading: Loading) {
        self.background_progress = self
            .preparing
            .take_if(|(id, _)| *id == loading.id)
            .map(|(_, preparing)| preparing.progress);
        if let Some(old) = self.background.replace(loading) {
            old.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn adopt(&mut self, source: &Source) -> Option<Loading> {
        let rate = self.engine_rate;
        self.background
            .take_if(|loading| loading.source == *source && loading.engine_rate == rate)
    }

    fn cancel_background(&mut self) {
        self.background_progress = None;
        if let Some(loading) = self.background.take() {
            loading.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn spawn_loading(&mut self, source: Source, aux: bool) -> Option<Loading> {
        self.load_ids += 1;
        let id = self.load_ids;
        let cancel = Arc::new(AtomicBool::new(false));
        let (loader, messages, rate) =
            (self.loader.clone(), self.messages.clone(), self.engine_rate);
        let (wanted, flag, caching) = (source.clone(), cancel.clone(), self.caching.clone());
        let file = FileRead::default();
        let read = file.clone();
        let started = thread::Builder::new()
            .name("cuebo-load".into())
            .spawn(move || {
                let _ = read.set(CacheKey::of(&wanted.path, &wanted.ltc, rate).ok());
                let mut progress = |progress| {
                    let _ = messages.send(Message::Preparing { id, progress });
                };
                let load = if aux { load_aux } else { load_music };
                let result = catch_unwind(AssertUnwindSafe(|| {
                    load(&loader, &wanted, rate, &flag, &caching, &mut progress)
                }))
                .unwrap_or_else(|_| Err(MediaError::Decode("the decoder failed".into())));
                let _ = messages.send(Message::Loaded { id, result });
            });
        match started {
            Ok(_) => Some(Loading {
                id,
                source,
                engine_rate: rate,
                file,
                cancel,
            }),
            Err(error) => {
                self.media_problem = Some(Problem::Media(MediaProblem::plain(error.to_string())));
                None
            }
        }
    }

    fn prepared(&mut self, id: u64, progress: f32) {
        if let Some((of, aux)) = self.aux_loading(id) {
            aux.state = AuxState::Preparing { progress };
            if of == AuxOf::Current {
                self.publish_status();
            }
            return;
        }
        let track_id = if self
            .loading
            .as_ref()
            .is_some_and(|loading| loading.id == id)
        {
            self.spec.as_ref().map(|spec| spec.id.clone())
        } else {
            self.next
                .as_ref()
                .filter(|next| {
                    next.loading
                        .as_ref()
                        .is_some_and(|loading| loading.id == id)
                })
                .map(|next| next.spec.id.clone())
        };
        let Some(track_id) = track_id else {
            return;
        };
        self.preparing = Some((id, Preparing { track_id, progress }));
        self.publish_status();
    }

    fn loaded(&mut self, id: u64, result: Result<(Music, MediaInfo), MediaError>) {
        if let Some((of, aux)) = self.aux_loading(id) {
            aux.loading = None;
            match result {
                Ok((music, _)) => {
                    aux.music = Some(music);
                    aux.state = AuxState::Ready;
                }
                Err(MediaError::Cancelled) => return,
                Err(error) => aux.state = AuxState::Failed(aux_failure(&error)),
            }
            match of {
                AuxOf::Current => {
                    self.attach_aux();
                    self.publish_status();
                }
                AuxOf::Next => self.send_next(),
                AuxOf::Spare => {}
            }
            self.prepare_aux();
            return;
        }
        if self.preparing.as_ref().is_some_and(|(of, _)| *of == id) {
            self.preparing = None;
            self.publish_status();
        }
        if let Some(loading) = self.background.take_if(|loading| loading.id == id) {
            // Kept for a next track on the same file, like the music of a dropped one.
            if let Ok((media, info)) = result {
                self.spare = Some(Cached {
                    source: loading.source,
                    engine_rate: loading.engine_rate,
                    file: loading.file,
                    file_rate: info.sample_rate,
                    media,
                });
            }
            self.prepare_next();
            return;
        }
        let of_next = self
            .next
            .as_ref()
            .and_then(|next| next.loading.as_ref())
            .is_some_and(|loading| loading.id == id);
        if of_next {
            self.next_loaded(result);
        } else {
            self.current_loaded(id, result);
        }
        self.prepare_aux();
        self.prepare_next();
    }

    /// `mix` in samples of the track; kept in the spec, so a load of its music later has it.
    fn set_slot_mix(&mut self, track_id: &str, mix: [SlotMix; 3], number: u64) {
        let before = self.aux_streams();
        let Some(spec) = self.spec.as_mut().filter(|spec| spec.id == track_id) else {
            return;
        };
        spec.main_gain_db = mix[0].gain_db;
        for (aux, mix) in spec.aux.iter_mut().zip(&mix[1..]) {
            if let Some(aux) = aux {
                aux.mix = *mix;
            }
        }
        let mix = engine_mix(spec, self.engine_rate);
        // A slot moved far plays where nothing was read ahead: its blocks there come first.
        let applied = self.link.shared.read();
        let position = self.place(&applied);
        let moved: Vec<(Arc<BlockStream>, i64)> = before
            .into_iter()
            .zip(self.aux_streams())
            .filter(|((_, old), (_, new))| applied.loads == self.current && old != new)
            .map(|(_, (stream, offset))| (stream, position - offset))
            .collect();
        for (stream, at) in &moved {
            stream.pin(Some(*at));
        }
        self.wait_for_refs_or(&moved, || {
            self.public.slot_mixes.load(Ordering::Relaxed) > number
        });
        let loads = self.current;
        self.send(Command::SlotMix { loads, mix });
        self.aux_loop();
    }

    /// The slot loading under `id`, and whose it is.
    fn aux_loading(&mut self, id: u64) -> Option<(AuxOf, &mut Aux)> {
        let of = |aux: &&mut Aux| aux.loading.as_ref().is_some_and(|loading| loading.id == id);
        if let Some(aux) = self.aux.iter_mut().flatten().find(of) {
            return Some((AuxOf::Current, aux));
        }
        if let Some(aux) = self
            .next
            .as_mut()
            .and_then(|next| next.aux.iter_mut().flatten().find(of))
        {
            return Some((AuxOf::Next, aux));
        }
        // A dropped next track's slot keeps its build, for a load of that track later.
        self.spare_aux
            .iter_mut()
            .find(of)
            .map(|aux| (AuxOf::Spare, aux))
    }

    /// Starts the slots' caches once the current track's music is in: Play waits for that only.
    fn prepare_aux(&mut self) {
        if self.loading.is_some() {
            return;
        }
        let waiting = |slots: &AuxSlots| -> Vec<(usize, PathBuf)> {
            slots
                .iter()
                .enumerate()
                .filter_map(|(index, aux)| {
                    let aux = aux.as_ref().filter(|aux| aux.waits())?;
                    Some((index, aux.path.clone()))
                })
                .collect()
        };
        let current = waiting(&self.aux);
        let next = self
            .next
            .as_ref()
            .filter(|next| next.loading.is_none())
            .map_or_else(Vec::new, |next| waiting(&next.aux));
        for (of_current, (index, path)) in current
            .into_iter()
            .map(|wanted| (true, wanted))
            .chain(next.into_iter().map(|wanted| (false, wanted)))
        {
            let loading = self.spawn_loading(
                Source {
                    path,
                    ltc: Vec::new(),
                },
                true,
            );
            let slots = if of_current {
                Some(&mut self.aux)
            } else {
                self.next.as_mut().map(|next| &mut next.aux)
            };
            if let Some(aux) = slots.and_then(|slots| slots[index].as_mut()) {
                match loading {
                    Some(loading) => {
                        aux.file = loading.file.clone();
                        aux.loading = Some(loading);
                    }
                    None => aux.state = AuxState::Failed(AuxFailure::NotStarted),
                }
            }
        }
    }

    /// The current track again with the slots ready so far, unless its music is still to come.
    fn attach_aux(&mut self) {
        if self.loading.is_some() {
            return;
        }
        let (Some(spec), Some(view)) = (self.spec.clone(), self.view.clone()) else {
            return;
        };
        let track = self.loaded_track(&spec, &view, self.main_media(&spec), aux_music(&self.aux));
        let loads = self.current;
        let applied = self.link.shared.read();
        self.read_aux_from(self.place(&applied));
        self.send(Command::Attach {
            loads,
            track: Arc::new(track),
        });
        self.aux_loop();
    }

    /// Built from their start, the slots' blocks where the track is now come first.
    fn read_aux_from(&self, position: i64) {
        for (stream, offset) in self.aux_streams() {
            let at = position - offset;
            stream.pin(Some(at));
            stream.set_playhead(at);
        }
    }

    /// Where the current track is, or goes once the core has taken what was sent.
    fn place(&self, applied: &Applied) -> i64 {
        match self.seek {
            // On its way still: the snapshot is from before it.
            Some((number, engine, _))
                if number == self.current && applied.commands < self.seek_sent =>
            {
                engine
            }
            _ if applied.loads == self.current => applied.snapshot.position,
            Some((number, engine, _)) if number == self.current => engine,
            _ => 0,
        }
    }

    fn runs_current(&self, applied: &Applied) -> bool {
        self.attaching(applied)
            || (applied.loads == self.current && applied.snapshot.status == Status::Playing)
    }

    /// Music decoded while the transport runs: the core goes on, and it comes in where it is.
    fn attach_main(&mut self, media: Music, applied: Applied) {
        let (Some(spec), Some(view)) = (self.spec.clone(), self.view.clone()) else {
            return;
        };
        let loads = self.current;
        let at = self.place(&applied);
        if let Music::Stream(stream) = &media {
            stream.pin(Some(at));
            stream.set_playhead(at);
        }
        self.read_aux_from(at);
        self.music_sent = plays(true, Some(&view));
        let track = self.loaded_track(&spec, &view, Some(media), aux_music(&self.aux));
        self.send(Command::Attach {
            loads,
            track: Arc::new(track),
        });
    }

    /// The current track's music as sent: none while it loads or for a file of another rate.
    fn main_media(&self, spec: &TrackSpec) -> Option<Music> {
        let source = spec.source()?;
        self.cache
            .as_ref()
            .filter(|cached| {
                cached.source == source
                    && cached.engine_rate == self.engine_rate
                    && cached.file_rate == spec.sample_rate
            })
            .map(|cached| cached.media.clone())
    }

    fn loaded_track(
        &self,
        spec: &TrackSpec,
        view: &View,
        media: Option<Music>,
        aux: [Option<Music>; 2],
    ) -> LoadedTrack {
        LoadedTrack {
            id: spec.id.clone(),
            media,
            frames: view.frames.0,
            pre_roll: -view.pre_roll.0,
            rate: spec.rate,
            offset_frames: spec.offset_frames,
            aux,
            mix: engine_mix(spec, self.engine_rate),
        }
    }

    fn aux_streams(&self) -> Vec<(Arc<BlockStream>, i64)> {
        let Some(spec) = &self.spec else {
            return Vec::new();
        };
        let mix = engine_mix(spec, self.engine_rate);
        self.aux
            .iter()
            .zip(&mix[1..])
            .filter_map(|(aux, mix)| match aux.as_ref()?.music.as_ref()? {
                Music::Stream(stream) => Some((stream.clone(), mix.offset_samples)),
                Music::Memory(_) => None,
            })
            .collect()
    }

    /// The slots read the loop where it falls in their files.
    fn aux_loop(&self) {
        let span = self.loop_span(self.view.as_deref());
        for (stream, offset) in self.aux_streams() {
            stream.set_loop(aux_span(span, offset));
        }
    }

    fn current_loaded(&mut self, id: u64, result: Result<(Music, MediaInfo), MediaError>) {
        let current = self
            .loading
            .as_ref()
            .is_some_and(|loading| loading.id == id);
        if !current {
            return;
        }
        let Some(loading) = self.loading.take() else {
            return;
        };
        // The core ran on into the next track before this music of the current one arrived.
        let moved_on = self.link.shared.read().loads;
        if self.nexts.iter().any(|sent| sent.number == moved_on) {
            self.follow(moved_on);
            return;
        }
        let came_on = std::mem::take(&mut self.came_on_coming);
        let (media, info) = match result {
            Ok(loaded) => loaded,
            Err(MediaError::Cancelled) => return,
            Err(error) => {
                self.media_problem = Some(Problem::Media(MediaProblem::from(&error)));
                // Stopped at its start, as a next without music would have.
                if came_on {
                    self.send_load(self.view.clone(), None, false);
                }
                self.publish_status();
                self.answer_failed_load();
                return;
            }
        };
        self.cache = Some(Cached {
            source: loading.source,
            engine_rate: loading.engine_rate,
            file: loading.file,
            file_rate: info.sample_rate,
            media: media.clone(),
        });
        let Some(spec_rate) = self.spec.as_ref().map(|spec| spec.sample_rate) else {
            self.answer_failed_load();
            return;
        };
        if info.sample_rate != spec_rate {
            self.media_problem = Some(rate_problem(info.sample_rate, spec_rate));
            self.publish_status();
            self.answer_failed_load();
            return;
        }
        // A decode that failed before is told no more; a stream that still faults is told again
        // by the tick.
        if self.media_problem.is_some() {
            self.media_problem = None;
            self.publish_status();
        }
        let waiting = self.waiting_play.take();
        let applied = self.link.shared.read();
        if self.runs_current(&applied) {
            self.attach_main(media, applied);
            if let Some(seq) = waiting {
                self.sent_seq = self.sent_seq.max(seq);
                let seq = self.sent_seq;
                self.send(Command::Play { seq });
            }
            return;
        }
        if self.driver == Driver::Chase {
            // The seek sent again here is as old as the read was long: the chase plays from the
            // timecode on its next tick instead.
            self.sent_seq = self.sent_seq.max(waiting.unwrap_or(0));
            self.load_with_music(media, &applied);
            if let Some(chase) = &mut self.chase {
                chase.moved = None;
            }
            return;
        }
        self.load_with_music(media, &applied);
        if let Some(seq) = waiting {
            self.sent_seq = self.sent_seq.max(seq);
            let seq = self.sent_seq;
            self.send(Command::Play { seq });
        }
    }

    /// The current track again with its music, where it was sought or stands paused.
    fn load_with_music(&mut self, media: Music, applied: &Applied) {
        let (mut last_seek, replaced) = (self.seek, self.current);
        let stands = applied.loads == replaced && applied.snapshot.status == Status::Paused;
        // A Pause the core took since its install, as on a run-on: the Load alone stops it.
        let paused = self.paused_load == Some(replaced) || stands;
        // Paused past its last seek; a seek still on its way is the newer.
        if stands && applied.commands >= self.seek_sent {
            let at = applied.snapshot.position;
            let track = self.to_track(self.view.as_deref(), replaced, at);
            last_seek = Some((replaced, at, track));
        }
        self.send_load(self.view.clone(), Some(media), false);
        if let Some((_, engine, track)) = last_seek {
            self.seek = Some((self.current, engine, track));
            self.pin_and_seek(engine, true, None);
        }
        if paused {
            self.paused_load = Some(self.current);
            let seq = self.sent_seq;
            self.send(Command::Hold { seq });
        }
        // Asked of the load this one replaces: a loss before it is applied runs on from there.
        if let Some((_, _, position)) = self.asked_seek.filter(|(_, loads, _)| *loads == replaced) {
            let sent = self.commands_sent + self.backlog.len() as u64;
            self.asked_seek = Some((sent, self.current, position));
        }
    }

    /// The chase may have taken the play over, which leaves only `sent_seq` to answer it.
    fn answer_failed_load(&mut self) {
        if let Some(seq) = self.waiting_play.take() {
            self.sent_seq = self.sent_seq.max(seq);
        }
        let seq = self.sent_seq;
        self.send(Command::Pause { seq });
    }

    fn set_next(&mut self, spec: Option<TrackSpec>, end: EndAction) {
        // The app's edit of a next track that the audio side has already moved on to.
        if let Some(spec) = &spec {
            if self.retime(spec, self.new_length(spec)) {
                return;
            }
        }
        let source = spec.as_ref().and_then(TrackSpec::source);
        let spec = spec.filter(|_| end != EndAction::Stop);
        if let (Some(next), Some(spec)) = (self.next.as_mut(), spec.as_ref()) {
            if next.spec == *spec {
                if next.end != end {
                    next.end = end;
                    self.send_next();
                }
                return;
            }
        }
        // Until the audio side takes the last replacement, it may still move on to the track that
        // one replaced: that promise stands, not the replacement's (#80). So it does once the audio
        // side has moved on to it, until the switch is followed.
        let applied = self.link.shared.read();
        // Moved on to the replacement already, the audio side plays it: its promise is kept (#83).
        let onto_next = self
            .next
            .as_ref()
            .and_then(|next| next.from)
            .is_some_and(|from| applied.loads > self.current && applied.loads >= from);
        let standing = !onto_next
            && self.cleared_next.as_ref().is_some_and(|cleared| {
                applied.commands < cleared.sent || applied.loads > self.current
            });
        let promised = self.next.as_ref().filter(|_| !standing).and_then(|next| {
            Some(ClearedNext {
                spec: next.spec.clone(),
                from: next.from?,
                end: next.end,
                sent: u64::MAX,
            })
        });
        let held = promised.is_some();
        if promised.is_some() {
            self.cleared_next = promised;
        }
        let same = same_file(self.next.as_ref().map(|next| &next.spec), spec.as_ref());
        self.drop_next();
        if !same {
            self.forget_changed(false);
        }
        let wanted = spec.as_ref().and_then(TrackSpec::source);
        self.keep_for_next(source, wanted);
        let Some(spec) = spec else {
            self.tracks_sent += 1;
            self.send(Command::Next {
                track: None,
                end: EndAction::Stop,
                coming: false,
            });
            self.hold_cleared(held);
            self.feed_senders();
            return;
        };
        let mut pool = std::mem::take(&mut self.spare_aux);
        self.next = Some(self.new_next(spec, end, &mut pool));
        self.prepare_next();
        self.prepare_aux();
        self.send_next();
        self.hold_cleared(held);
    }

    /// The next track cleared or replaced stands until the audio side takes what was sent.
    fn hold_cleared(&mut self, held: bool) {
        let sent = self.commands_sent + self.backlog.len() as u64;
        if let Some(cleared) = self.cleared_next.as_mut().filter(|_| held) {
            cleared.sent = sent;
        }
    }

    fn new_next(&self, mut spec: TrackSpec, end: EndAction, pool: &mut Vec<Aux>) -> NextTrack {
        let mut problem = None;
        if spec.sample_rate == 0 {
            problem = Some(Problem::Media(MediaProblem::plain(
                "the track has no sample rate",
            )));
            spec.sample_rate = self.engine_rate;
            spec.media = None;
        }
        NextTrack {
            kept: self.want_cache(&spec),
            aux: aux_slots(&spec, self.engine_rate, pool),
            spec,
            end,
            cached: None,
            loading: None,
            problem,
            from: None,
            again: false,
        }
    }

    /// The music of the track that was next, and its decode, stay only for the same file, so
    /// that they never sit beside the music of another.
    fn keep_for_next(&mut self, source: Option<Source>, wanted: Option<Source>) {
        if self.spare.as_ref().map(|spare| &spare.source) != source.as_ref() {
            self.spare = None;
        }
        if self.background.as_ref().map(|loading| &loading.source) != wanted.as_ref() {
            self.cancel_background();
        }
    }

    fn want_cache(&self, spec: &TrackSpec) -> Option<Wanted> {
        let source = spec.source().filter(|_| self.caching.config.has_cache())?;
        Some(self.public.want(source, self.engine_rate))
    }

    fn drop_next(&mut self) {
        let Some(next) = self.next.take() else {
            return;
        };
        if let Some(loading) = next.loading {
            self.keep_background(loading);
        }
        if next.cached.is_some() {
            self.spare = next.cached;
        }
        self.spare_aux = next.aux.into_iter().flatten().collect();
    }

    /// On a new audio side: music decoded for another rate is no use any more.
    fn refresh_next(&mut self) {
        let rate = self.engine_rate;
        self.spare.take_if(|spare| spare.engine_rate != rate);
        if self
            .background
            .as_ref()
            .is_some_and(|loading| loading.engine_rate != rate)
        {
            self.cancel_background();
        }
        let kept = self
            .next
            .as_ref()
            .and_then(|next| self.want_cache(&next.spec));
        let Some(next) = self.next.as_mut() else {
            return;
        };
        next.kept = kept;
        next.from = None;
        if next
            .cached
            .as_ref()
            .is_some_and(|cached| cached.engine_rate != rate)
        {
            next.cached = None;
            next.again = true;
        }
        if let Some(loading) = next.loading.take_if(|loading| loading.engine_rate != rate) {
            loading.cancel.store(true, Ordering::Relaxed);
        }
        let mut pool: Vec<Aux> = next.aux.iter_mut().filter_map(Option::take).collect();
        next.aux = aux_slots(&next.spec, rate, &mut pool);
        self.prepare_next();
        self.prepare_aux();
    }

    /// Decodes the next track once nothing else is decoding.
    fn prepare_next(&mut self) {
        let rate = self.engine_rate;
        let Some(next) = self.next.as_mut() else {
            return;
        };
        let Some(source) = next.spec.source() else {
            return;
        };
        let ready = next
            .cached
            .as_ref()
            .is_some_and(|cached| cached.source == source);
        let spare = self
            .spare
            .take()
            .filter(|cached| cached.source == source && cached.engine_rate == rate);
        if next.loading.is_some() || next.problem.is_some() || ready {
            return;
        }
        // Already under way: taking it adds no work beside the current track's.
        if let Some(loading) = self
            .background
            .take_if(|loading| loading.source == source && loading.engine_rate == rate)
        {
            let track_id = Some(next.spec.id.clone());
            self.show_background_progress(&loading, track_id);
            if let Some(next) = self.next.as_mut() {
                next.loading = Some(loading);
            }
            self.publish_status();
            return;
        }
        if self.loading.is_some() && spare.is_none() {
            return;
        }
        let shared = spare.or_else(|| {
            self.cache
                .as_ref()
                .filter(|cached| cached.source == source && cached.engine_rate == rate)
                .filter(|cached| !self.disk.changed(&cached.held()))
                .and_then(Cached::share)
        });
        if let Some(cached) = shared {
            let file_rate = cached.file_rate;
            next.cached = Some(cached);
            if file_rate != next.spec.sample_rate {
                next.problem = Some(rate_problem(file_rate, next.spec.sample_rate));
            }
            self.send_next();
            return;
        }
        let loading = self.spawn_loading(source, false);
        if let Some(next) = self.next.as_mut() {
            next.loading = loading;
        }
    }

    fn next_loaded(&mut self, result: Result<(Music, MediaInfo), MediaError>) {
        let Some(next) = self.next.as_mut() else {
            return;
        };
        let Some(loading) = next.loading.take() else {
            return;
        };
        match result {
            Ok((media, info)) => {
                if info.sample_rate != next.spec.sample_rate {
                    next.problem = Some(rate_problem(info.sample_rate, next.spec.sample_rate));
                }
                next.cached = Some(Cached {
                    source: loading.source,
                    engine_rate: loading.engine_rate,
                    file: loading.file,
                    file_rate: info.sample_rate,
                    media,
                });
                self.send_next();
            }
            Err(MediaError::Cancelled) => {}
            Err(error) => {
                next.problem = Some(Problem::Media(MediaProblem::from(&error)));
                // No more coming: at the end it stops, as for any next without music.
                if next.again {
                    self.send_next();
                }
            }
        }
    }

    fn next_media(&self, next: &NextTrack) -> Option<Music> {
        next.cached
            .as_ref()
            .filter(|cached| next.problem.is_none() && cached.engine_rate == self.engine_rate)
            .map(|cached| cached.media.clone())
    }

    /// Tells the audio side the next track, with its music once it is decoded.
    fn send_next(&mut self) {
        let Some(next) = self.next.as_ref() else {
            return;
        };
        let view = self.view_for(&next.spec);
        let media = self.next_media(next);
        let music = next
            .cached
            .as_ref()
            .filter(|_| media.is_some())
            .map(SentMusic::of);
        let (spec, end) = (next.spec.clone(), next.end);
        let coming = next.again && media.is_none() && next.problem.is_none();
        let aux = aux_music(&next.aux);
        let sent_aux = aux.each_ref().map(Option::is_some);
        // Where they are read first, which may be far into their files.
        let mix = engine_mix(&next.spec, self.engine_rate);
        for (music, mix) in aux.iter().zip(&mix[1..]) {
            if let Some(Music::Stream(stream)) = music {
                let at = view.pre_roll.0 - mix.offset_samples;
                stream.pin(Some(at));
                stream.set_playhead(at);
            }
        }
        let track = Arc::new(self.loaded_track(&spec, &view, media.clone(), aux));
        self.tracks_sent += 1;
        let number = self.tracks_sent;
        self.views.push_back((number, Some(view)));
        self.nexts.push_back(SentNext {
            number,
            spec,
            end,
            music,
            aux: sent_aux,
            coming,
        });
        self.send(Command::Next {
            track: Some(track),
            end,
            coming,
        });
        let first = self.next.as_mut().is_some_and(|next| {
            let first = next.from.is_none();
            next.from.get_or_insert(number);
            first
        });
        if first {
            self.feed_senders();
        } else {
            // Sent again, the next track is moved on to by this number: slot 2 goes on by it.
            self.feed_ltc();
        }
    }

    /// A play or a seek asked for once the core stands at the start of the next track, that switch
    /// not followed yet, is for that track.
    fn follow_standing(&mut self) {
        let moved_on = self.link.shared.read().loads;
        let mut sent = self.nexts.iter();
        if sent.any(|sent| sent.number == moved_on && sent.stands()) {
            self.follow(moved_on);
        }
    }

    /// The audio side has moved on to the track a Next numbered `number` carried.
    fn follow(&mut self, number: u64) {
        if number <= self.current {
            return;
        }
        let Some(at) = self.nexts.iter().position(|sent| sent.number == number) else {
            return;
        };
        let Some(sent) = self.nexts.remove(at) else {
            return;
        };
        // A Next sent after this one was meant for the end of the track before.
        let stale = self.nexts.iter().any(|later| later.number > number);
        self.nexts.clear();
        self.current = number;
        self.cleared_next = None;
        if let Some(chase) = &mut self.chase {
            chase.moved_on();
        }
        // The next track does not loop, even one with the same id.
        self.loop_range = None;
        self.loop_sent = None;
        let next = self.next.take();
        // A newer timing or length for the same music came too late for the audio side; it
        // applies now.
        let mut retimed = None;
        let (mine, other): (Option<NextTrack>, Option<NextTrack>) = match next {
            Some(next) if next.spec == sent.spec => (Some(next), None),
            Some(next)
                if same_music(&next.spec, &sent.spec)
                    || same_but_length(&next.spec, &sent.spec) && sent.plays(&next) =>
            {
                retimed = Some(next.spec.clone());
                (Some(next), None)
            }
            other => (None, other),
        };
        if let Some(loading) = other.and_then(|other| other.loading) {
            loading.cancel.store(true, Ordering::Relaxed);
        }
        if stale {
            self.tracks_sent += 1;
            self.send(Command::Next {
                track: None,
                end: EndAction::Stop,
                coming: false,
            });
        }
        self.cancel_loading();
        // Asked for while the track before still had its music to come.
        let asked = self.waiting_play.take();
        self.media_problem = None;
        self.fault_told = None;
        let applied = self.link.shared.read();
        let waits = applied.commands < self.seek_sent;
        // Where it stands at its start, a seek since is followed first: this one was for the track
        // before.
        let sought = self.seek.take().filter(|_| waits && !sent.stands());
        self.view = self
            .views
            .iter()
            .find(|(n, _)| *n == number)
            .and_then(|(_, view)| view.clone());
        // One the core has yet to take moves it in this track.
        self.seek = sought.map(|(_, engine, _)| {
            let track = self.to_track(self.view.as_deref(), number, engine);
            (number, engine, track)
        });
        self.music_sent = plays(sent.music.is_some(), self.view.as_deref());
        self.came_on_coming = sent.coming;
        self.spec = Some(sent.spec.clone());
        // Not when paused since: the core has moved on, but only now is that followed.
        let play = sent.end == EndAction::PlayNext && (self.plays_on || asked.is_some());
        self.sent_seq = self.sent_seq.max(asked.unwrap_or(0));
        if asked.is_some() && !play {
            // Answered without moving the transport.
            let (seq, enabled) = (self.sent_seq, self.return_to_start);
            self.send(Command::ReturnToStart { seq, enabled });
        }
        let asked = asked.filter(|_| play);
        let (cached, loading, problem, aux) = match mine {
            Some(mut next) => (
                next.cached.take(),
                next.loading.take(),
                next.problem.take(),
                std::mem::take(&mut next.aux),
            ),
            // Replaced as the audio side moved on to it: the music it plays is still the track's.
            None => (
                sent.music.as_ref().and_then(SentMusic::upgrade),
                None,
                None,
                [None, None],
            ),
        };
        self.cache = cached;
        self.loading = loading;
        let mut pool: Vec<Aux> = aux.into_iter().flatten().collect();
        self.aux = aux_slots(&sent.spec, self.engine_rate, &mut pool);
        // Slots that came ready after the Next went join the track now playing.
        let late = self
            .aux
            .iter()
            .zip(sent.aux)
            .any(|(aux, sent)| !sent && aux.as_ref().is_some_and(|aux| aux.music.is_some()));
        if sent.music.is_none() {
            let media = self
                .cache
                .as_ref()
                .filter(|cached| cached.engine_rate == self.engine_rate)
                .map(|cached| cached.media.clone());
            if let Some(problem) = problem {
                self.media_problem = Some(problem);
            } else if let Some(media) = media {
                let applied = self.link.shared.read();
                // Run on into it while its music came: the core is past its start already.
                if sent.coming && self.runs_current(&applied) {
                    // A pause it has not taken yet comes before this play; one sent without the
                    // music would not play.
                    let again = asked.is_some() || applied.commands < self.transport_sent;
                    self.attach_main(media, applied);
                    if play && again {
                        let seq = self.sent_seq;
                        self.send(Command::Play { seq });
                    }
                } else {
                    self.load_with_music(media, &applied);
                    if play {
                        let seq = self.sent_seq;
                        self.send(Command::Play { seq });
                    }
                }
            } else {
                if self.loading.is_none() {
                    if let Some(source) = sent.spec.source() {
                        self.start_loading(source);
                    }
                }
                if play && self.loading.is_some() {
                    self.waiting_play = Some(self.sent_seq);
                }
            }
        }
        if sent.music.is_some() {
            if late {
                self.attach_aux();
            }
            if asked.is_some() {
                let seq = self.sent_seq;
                self.send(Command::Play { seq });
            }
        }
        // Taken in this track all the same, that seek moves it off its start.
        if let Some(start) = self.view.as_ref().map(|view| view.pre_roll.0) {
            let stands = sent.stands()
                && applied.loads == number
                && applied.snapshot.status == Status::Stopped;
            let moved = waits || applied.snapshot.position != start;
            if stands && moved && self.driver == Driver::App {
                // Loaded again with its music, it starts there.
                if self.current == number {
                    self.pin_and_seek(start, false, None);
                }
                self.put_back = Some((number, self.transport_sent));
            }
        }
        if let Some(spec) = retimed {
            self.retime(&spec, spec.frames != sent.spec.frames);
        }
        self.aux_loop();
        self.prepare_aux();
        self.feed_senders();
        self.publish_status();
    }

    /// Whether `spec` is the current track with another length only, its file changed, to be
    /// taken where it plays. What stands is loaded again, but under a chase: that may go on at
    /// any moment.
    fn new_length(&self, spec: &TrackSpec) -> bool {
        self.spec
            .as_ref()
            .is_some_and(|current| current.frames != spec.frames && same_but_length(current, spec))
            && self.main_media(spec).is_some()
            && (self.driver == Driver::Chase || self.playing())
    }

    /// New offset, frame rate or length for the current track, its music kept. False when
    /// `spec` is not the current track's music. `new_length`: what `new_length` says of `spec`.
    fn retime(&mut self, spec: &TrackSpec, new_length: bool) -> bool {
        let Some(current) = &self.spec else {
            return false;
        };
        if !new_length && !same_music(current, spec) {
            return false;
        }
        if current == spec {
            return true;
        }
        let rate = self.engine_rate;
        let old_mix = engine_mix(current, rate);
        self.spec = Some(spec.clone());
        if new_length {
            self.view = Some(self.view_for(spec));
            if let Some((_, view)) = self.views.iter_mut().find(|(n, _)| *n == self.current) {
                *view = self.view.clone();
            }
        }
        // Music still decoding is loaded later from `self.spec`, so with this timing.
        if let (Some(media), Some(view)) = (self.main_media(spec), self.view.clone()) {
            let track = self.loaded_track(spec, &view, Some(media), aux_music(&self.aux));
            let mix = track.mix;
            self.send(Command::Retime {
                track: Arc::new(track),
                plays_on: self.plays_on,
            });
            if old_mix != mix {
                let loads = self.current;
                self.send(Command::SlotMix { loads, mix });
            }
            self.send_loop(false);
        }
        self.feed_senders();
        true
    }

    fn publish_meters(&self) {
        let music_live = matches!(self.output, Some(Output::Device(_)));
        let mut meters = vec![SlotMeter {
            slot: 1,
            live: music_live,
            reading: Reading::Own(self.link.meter.clone()),
        }];
        for (slot, number) in self.ltc_slots.iter().zip(2u8..) {
            let Some(wanted) = &slot.wanted else {
                continue;
            };
            let (live, reading) = match (&slot.state, &slot.out) {
                (LtcSlotState::Running, Some(out)) => (true, Reading::Own(out.meter.clone())),
                // Waiting with slot 1 for its device, it shows nothing of the silent clock.
                (LtcSlotState::SameAsMusic | LtcSlotState::WithMusicInstead, _) if music_live => {
                    (true, Reading::Music)
                }
                _ => {
                    let channels = slot.last_channels.map_or(wanted.routes.len(), usize::from);
                    (false, Reading::Closed(channels))
                }
            };
            meters.push(SlotMeter {
                slot: number,
                live,
                reading,
            });
        }
        *lock(&self.public.meters) = meters;
    }

    // The timecode coming in moves the transport: a loop would fight it.
    fn end_loop(&mut self) {
        if self.loop_range.take().is_some() {
            if let Some(stream) = self.current_stream() {
                stream.set_loop(None);
            }
            let loads = self.current;
            self.send(Command::Loop { loads, span: None });
            self.loop_sent = None;
        }
    }

    /// The loop for the current track, in engine samples. `clear`: send no loop too, to end one.
    /// A range the track cannot loop is forgotten, so a new timing never turns it on again.
    fn send_loop(&mut self, clear: bool) {
        let view = self.view.clone();
        let span = self.loop_span(view.as_deref());
        let ours = self
            .loop_range
            .as_ref()
            .zip(view.as_deref())
            .is_some_and(|(range, view)| range.track_id == view.id);
        if ours && span.is_none() {
            self.loop_range = None;
        }
        // Always: a stream used again may still hold the loop of the cue it played before.
        if let Some(stream) = self.current_stream() {
            stream.set_loop(span);
            if let Some((a, _)) = span {
                self.wait_for(&stream, a);
            }
        }
        self.aux_loop();
        let loads = self.current;
        if span.is_some() || clear || ours {
            self.send(Command::Loop { loads, span });
        }
        let commands = self.commands_sent + self.backlog.len() as u64;
        self.loop_sent = span.map(|span| LoopSent {
            loads,
            commands,
            span,
        });
    }

    /// The ends asked for, in engine samples and in order, if they are for `view`'s track.
    fn asked_span(&self, view: Option<&View>) -> Option<(i64, i64)> {
        let (range, view) = (self.loop_range.as_ref()?, view?);
        if range.track_id != view.id || range.sample_rate == 0 {
            return None;
        }
        let engine = |samples: u64| {
            i64::try_from(samples)
                .ok()
                .map(|samples| to_engine(samples, range.sample_rate, self.engine_rate))
        };
        let (a, b) = (engine(range.start_sample)?, engine(range.end_sample)?);
        Some((a.min(b), a.max(b)))
    }

    /// What the core will apply: the same fitting, done here to know a refusal.
    fn loop_span(&self, view: Option<&View>) -> Option<(i64, i64)> {
        let (a, b) = self.asked_span(view)?;
        let rate = self.spec.as_ref()?.rate;
        fit_loop(a, b, view?.frames.0, self.engine_rate, rate)
    }

    /// The span the core applied, in samples of the track: the ends asked for when it applied
    /// them as they were, so a round trip between rates does not move them.
    fn loop_range_of(
        &self,
        view: Option<&View>,
        loads: u64,
        span: Option<(i64, i64)>,
    ) -> Option<(u64, u64)> {
        let (a, b) = span?;
        if let (Some(range), Some(of)) = (&self.loop_range, view) {
            if range.sample_rate == of.rate && self.asked_span(view) == Some((a, b)) {
                let (start, end) = (range.start_sample, range.end_sample);
                return Some((start.min(end), start.max(end)));
            }
        }
        let track = |engine: i64| self.to_track(view, loads, engine).max(0) as u64;
        Some((track(a), track(b)))
    }

    fn publish_status(&mut self) {
        self.update_watch();
        // Before the check below: a new device can leave the status as it was.
        self.publish_meters();
        let mut status = self.status.clone();
        status.device = match &self.output {
            Some(Output::Device(opened)) => Some(opened.info.clone()),
            _ => None,
        };
        status.cache_problem = lock(&self.public.trouble).clone().map(Problem::Cache);
        status.problem = self
            .device_problem
            .clone()
            .or(self.media_problem.clone())
            .or(status.cache_problem.clone());
        status.media_problem = self.media_problem.clone();
        status.mtc = self.mtc_state.clone();
        status.artnet = self.artnet_state.clone();
        status.timecode_in = self.timecode_in.clone();
        status.osc = self.osc_status();
        status.ltc_slots = self.ltc_status();
        status.output_delay_ms = self.applied_delay_nanos.div_ceil(1_000_000) as u32;
        status.music_slot = self.music_slot.clone();
        status.music_slot.stand_in = match (self.output_ref(), &self.chosen) {
            (Some(music), Some(Some(chosen))) => !same(&music, chosen),
            _ => false,
        };
        status.underruns = self.public.streams.underruns();
        status.preparing = self
            .preparing
            .as_ref()
            .map(|(_, preparing)| preparing.clone());
        status.aux = self
            .aux
            .each_ref()
            .map(|aux| aux.as_ref().map_or(AuxState::Empty, |aux| aux.state));
        status.files = self.files_read();
        status.next_file = self.next.as_ref().and_then(|next| {
            let source = next.spec.source()?;
            read_file(&source, next.cached.as_ref(), next.loading.as_ref())
        });
        if status == self.status {
            return;
        }
        self.status = status;
        *lock(&self.public.status) = self.status.clone();
        (self.events)(EngineEvent::Status(self.status.clone()));
    }

    fn files_read(&self) -> [Option<ReadFile>; 3] {
        let source = self.spec.as_ref().and_then(TrackSpec::source);
        let music = source
            .and_then(|source| read_file(&source, self.cache.as_ref(), self.loading.as_ref()));
        let [two, three] = self.aux.each_ref().map(|aux| {
            let aux = aux.as_ref()?;
            told(&aux.path, &aux.file)
        });
        [music, two, three]
    }

    fn send(&mut self, command: Command) {
        let stops_or_plays = matches!(
            command,
            Command::Pause { .. }
                | Command::Hold { .. }
                | Command::Halt
                | Command::Load { .. }
                | Command::Play { .. }
        );
        let mut command = command;
        let dropped = stops_or_plays && self.run_on_due.take().is_some();
        if dropped {
            self.run_until = None;
            // Its probe waited on the run on, applied never now.
            if let Some(chase) = &mut self.chase {
                chase.probe = None;
            }
            // Its core never ran: a pause holds it where it waits.
            if let Command::Pause { seq } = command {
                command = Command::Hold { seq };
            }
        }
        match command {
            Command::Pause { .. } | Command::Hold { .. } | Command::Halt => {
                self.run_until = None;
                self.plays_on = false;
            }
            Command::Load { .. } => self.plays_on = false,
            Command::Play { .. } | Command::RunOn { .. } => self.plays_on = true,
            _ => {}
        }
        if matches!(
            command,
            Command::Seek { .. } | Command::SeekHeard { .. } | Command::Load { .. }
        ) {
            if let Some(chase) = &mut self.chase {
                chase.probe = None;
            }
        }
        let transport = matches!(
            command,
            Command::Load { .. }
                | Command::Play { .. }
                | Command::RunOn { .. }
                | Command::Pause { .. }
                | Command::Hold { .. }
                | Command::Seek { .. }
                | Command::SeekHeard { .. }
                | Command::Halt
        );
        let seeks = matches!(command, Command::Seek { .. } | Command::SeekHeard { .. });
        self.backlog.push_back(command);
        if transport {
            self.transport_sent = self.commands_sent + self.backlog.len() as u64;
        }
        if seeks {
            self.seek_sent = self.transport_sent;
        }
        if dropped {
            // Settled by this command in place of the run on it waited for.
            self.settled_at = self.commands_sent + self.backlog.len() as u64;
        }
        self.flush();
        // Sought while it waits, it runs on from there now, as a running transport would.
        if seeks && self.run_on_due.is_some() {
            self.run_on_now();
        }
    }

    fn flush(&mut self) {
        while let Some(command) = self.backlog.pop_front() {
            if !has_room(&command, self.outstanding, self.taps_outstanding) {
                self.backlog.push_front(command);
                return;
            }
            let carries_track = !has_room(&command, RETURN_QUEUE, 0);
            let carries_tap = matches!(command, Command::Tap { tap: Some(_), .. });
            match self.link.commands.try_push(command) {
                Ok(()) => {
                    self.outstanding += usize::from(carries_track);
                    self.taps_outstanding += usize::from(carries_tap);
                    self.commands_sent += 1;
                }
                Err(command) => {
                    self.backlog.push_front(command);
                    return;
                }
            }
        }
    }

    fn tick(&mut self) {
        self.disk.new_command();
        while let Some(old) = self.link.returns.try_pop() {
            self.outstanding = self.outstanding.saturating_sub(1);
            drop(old);
        }
        while let Some(tap) = self.link.tap_returns.try_pop() {
            self.taps_outstanding = self.taps_outstanding.saturating_sub(1);
            drop(tap);
        }
        self.retired_maps.retain(|map| Arc::strong_count(map) > 1);
        self.flush();
        // A sender that fails keeps sending: shown failed while it does, running once it is back.
        let mtc = next_shown(self.mtc.as_ref(), &self.mtc_state, &mut self.mtc_well_since);
        if let Some(state) = mtc {
            self.mtc_state = state;
            self.publish_status();
        }
        let artnet = next_shown(
            self.artnet.as_ref(),
            &self.artnet_state,
            &mut self.artnet_well_since,
        );
        if let Some(state) = artnet {
            self.artnet_state = state;
            self.publish_status();
        }
        let counted = self.osc_counted();
        if counted != self.osc_counted {
            self.osc_counted = counted;
            self.publish_status();
        }
        if self.public.streams.underruns() != self.status.underruns {
            self.publish_status();
        }
        let troubled = self.public.troubled.load(Ordering::Relaxed);
        if troubled != self.troubled {
            self.troubled = troubled;
            self.publish_status();
        }
        let fault = self.current_stream().and_then(|stream| stream.fault());
        match fault.filter(|(tries, _)| *tries >= FAULT_TRIES) {
            Some((_, error)) if self.media_problem.is_none() => {
                let problem = Problem::Media(MediaProblem::from(&unreadable(&error)));
                self.media_problem = Some(problem.clone());
                self.fault_told = Some(problem);
                self.publish_status();
            }
            None if self.fault_told.is_some() => {
                if self.media_problem == self.fault_told {
                    self.media_problem = None;
                }
                self.fault_told = None;
                self.publish_status();
            }
            _ => {}
        }
        let invalidated = self.device_invalidated();
        if let Some(why) = invalidated.clone().filter(|_| self.reopen_now()) {
            // Opened again at once; System default may be another device now.
            let target = match &self.chosen {
                Some(None) => None,
                _ => self.output_ref(),
            };
            if self.runs_on() {
                // As if lost, and found again at once. Closed first: a device takes one stream.
                let state = self.music_slot.state;
                self.report();
                self.run_on_silent();
                self.attach(target);
                if self.incoming.is_some() {
                    self.music_slot.state = state;
                }
            } else {
                self.reopen(Some(target));
            }
            if !matches!(self.output, Some(Output::Device(_))) && self.incoming.is_none() {
                self.device_problem = Some(Problem::DeviceLost(why));
                self.publish_status();
            }
        } else if let Some(why) = invalidated.or_else(|| self.device_gone()) {
            // An advance to the next track in the same tick is followed first.
            self.report();
            if self.runs_on() {
                self.run_on_silent();
            } else {
                self.reopen(None);
            }
            self.device_problem = Some(Problem::DeviceLost(why));
            self.publish_status();
        }
        self.incoming_tick();
        self.run_on_when_due();
        let applied = self.link.shared.read();
        if self.clock_after.is_some() && !self.attaching(&applied) {
            if let Some(old) = self.clock_after.take() {
                self.follow_new_clock(&old, true);
                self.publish_status();
            }
        }
        self.ltc_tick();
        let held = self.chase_stop();
        self.report();
        self.follow_delay();
        self.chase_tick(held);
        let retired = self.retired_maps.len() as u64;
        self.public.retired_maps.store(retired, Ordering::Relaxed);
    }

    fn run_on_when_due(&mut self) {
        if self.run_on_due.is_some_and(|due| Instant::now() >= due) {
            self.run_on_now();
        }
    }

    fn run_on_now(&mut self) {
        self.run_on_due = None;
        let seq = self.sent_seq;
        self.send(Command::RunOn { seq });
        self.settled_at = self.commands_sent + self.backlog.len() as u64;
        self.run_until = Some(self.settled_at);
        // A chase's probe taken while it waited is applied with the run on.
        if let Some(probe) = self.chase.as_mut().and_then(|chase| chase.probe.as_mut()) {
            probe.applied_at = probe.applied_at.min(self.settled_at);
        }
    }

    fn stop_chasing(&mut self) {
        if let Some(chase) = &mut self.chase {
            chase.mode = ChaseMode::Follow;
            // The app may play on from its seek with no seek of its own.
            chase.probe = None;
            // It may move from where the chase held it too.
            chase.held = None;
        }
        if self.driver == Driver::Chase && self.waiting_play.is_some() {
            // Only the chase plays while it drives: its play must not come after it, but the
            // app's play it took over is still answered.
            self.drop_waiting_play();
            let (seq, enabled) = (self.sent_seq, self.return_to_start);
            self.send(Command::ReturnToStart { seq, enabled });
        }
        self.set_driver(Driver::App);
    }

    fn set_driver(&mut self, driver: Driver) {
        if driver != self.driver {
            self.driver = driver;
            self.send(Command::HoldAtEnd(driver == Driver::Chase));
        }
    }

    /// Before the report: a late tick would tell the line run on past the stop, then go back.
    fn chase_stop(&mut self) -> bool {
        let Some(chase) = self
            .chase
            .as_mut()
            .filter(|chase| chase.mode == ChaseMode::Chase)
        else {
            return false;
        };
        chase.take_in();
        let ChaseState::Stopped { rate, frame } = chase.chaser.state_at(Instant::now()) else {
            return false;
        };
        // Turned on as the next track began, it holds that one.
        self.follow(self.link.shared.read().loads);
        self.hold_stopped(rate, frame);
        true
    }

    /// `held`: the stop was held already this tick, and is not sent twice.
    fn chase_tick(&mut self, held: bool) {
        let Some(chase) = &mut self.chase else {
            return;
        };
        chase.take_in();
        let now = Instant::now();
        let state = chase.chaser.state_at(now);
        let jumped = chase.chaser.take_jump();
        let (frame, rate) = match state {
            ChaseState::Locked { rate } | ChaseState::Freewheel { rate } => {
                (chase.chaser.position_at(now), Some(rate))
            }
            ChaseState::Stopped { rate, frame } => (Some(frame as f64), Some(rate)),
            ChaseState::NoSignal | ChaseState::Locking => (None, None),
        };
        let device = chase.source.opened_device();
        let source_problem = chase.source.problem().map(|problem| match problem {
            InputProblem::InputDevice => InProblem::InputDevice,
            InputProblem::PortInUse => InProblem::PortInUse,
        });
        let mode = chase.mode;
        let placed = frame
            .zip(rate)
            .zip(self.spec.as_ref())
            .map(|((frame, rate), spec)| {
                let samples = track_samples(frame, rate, spec);
                (samples, in_track(samples, spec), rate != spec.rate)
            });
        let other = match (frame.zip(rate), placed) {
            (Some((frame, rate)), Some((_, false, _))) => self.track_holding(frame, rate),
            _ => None,
        };
        let problem = source_problem
            .or(other.map(|track_id| InProblem::OtherTrack { track_id }))
            .or(placed
                .is_some_and(|(_, _, mismatch)| mismatch)
                .then_some(InProblem::RateMismatch));
        self.timecode_in = Some(TimecodeInStatus {
            state,
            timecode: frame.map(|frame| frame.floor() as u64),
            problem,
            device,
        });
        self.publish_status();
        if mode == ChaseMode::Chase {
            self.drive(state, jumped, now, held);
        }
    }

    /// Another of the show's tracks whose time `frame` falls in.
    fn track_holding(&self, frame: f64, rate: FrameRate) -> Option<String> {
        let current = self.spec.as_ref().map(|spec| spec.id.as_str());
        self.tracks
            .iter()
            .filter(|track| Some(track.id.as_str()) != current)
            .find(|track| in_track(track_samples(frame, rate, track), track))
            .map(|track| track.id.clone())
    }

    fn drive(&mut self, state: ChaseState, jumped: bool, now: Instant, held: bool) {
        let Some(spec) = self.spec.clone() else {
            return;
        };
        let heard_in = self.heard_in();
        let most = max_chase_lead(self.applied_delay_nanos);
        // A device's own latency stands for the silent clock's lead, which it does not have.
        let seed = match self.device_latency() {
            Some(_) => heard_in.as_secs_f64(),
            None => CHASE_LEAD + heard_in.as_secs_f64(),
        };
        if let Some(chase) = self.chase.as_mut().filter(|chase| !chase.learnt) {
            chase.lead = seed.min(most);
        }
        let Some(chase) = &self.chase else {
            return;
        };
        let end = spec.frames as i64;
        match state {
            ChaseState::Locked { rate } | ChaseState::Freewheel { rate } => {
                let at = |ahead: Duration| {
                    chase
                        .chaser
                        .position_ahead(now, ahead)
                        .map(|frame| track_samples(frame, rate, &spec))
                };
                let (Some(heard_by_seek), Some(now_target)) =
                    (at(Duration::from_secs_f64(chase.lead)), at(Duration::ZERO))
                else {
                    return;
                };
                if !in_track(heard_by_seek, &spec) {
                    let at_end = if heard_by_seek < 0.0 { 0 } else { end };
                    self.hold_at(at_end);
                    return;
                }
                let seek = heard_by_seek.round() as i64;
                // What plays on until the core takes the load sent last is not this track. A new
                // core has taken none yet: it runs on.
                let applied = self.link.shared.read();
                let stale = !self.attaching(&applied) && applied.loads < self.current;
                if (stale || !self.playing()) && !self.plays_on_line() {
                    // Play does nothing there, but the outputs still follow: a console reads them.
                    if !self.music_sent && self.loading.is_none() {
                        let heard = heard_after_seek(self.music_sent, heard_in);
                        let due = jumped || chase.settled(now, heard);
                        let lead = chase.lead;
                        if due {
                            self.drop_waiting_play();
                            self.chase_seek(seek.clamp(0, end), now, lead);
                        }
                        return;
                    }
                    let heard = heard_after_seek(self.music_sent, heard_in);
                    // The core takes a new delay at the play: the lead would be the old one's.
                    if chase.settled(now, heard) && self.delay_seen == self.delay_sent {
                        let lead_used = chase.lead;
                        let may_try = chase
                            .device_tried
                            .is_none_or(|at| now >= at + CHASE_DEVICE_RETRY);
                        // A device just taken tells its latency at its first callback: played
                        // before, the lead is the silent clock's and is learnt into a second seek.
                        let fresh = self.device_taken.is_some_and(|at| now < at + LATENCY_WAIT);
                        if fresh && self.device_latency().is_none() {
                            return;
                        }
                        if may_try && self.reopen_chosen() {
                            if let Some(chase) = self.chase.as_mut() {
                                chase.device_tried = Some(Instant::now());
                            }
                            return;
                        }
                        self.chase_play(seek, now, lead_used);
                    }
                    return;
                }
                if jumped {
                    self.chase_seek(seek, now, chase.lead);
                    return;
                }
                let still = self.device_still();
                let chase = self.chase.as_mut().unwrap();
                if still {
                    chase.stood = Some(now);
                }
                if still || !chase.settled(now, heard_in) {
                    return;
                }
                let heard = lock(&self.public.state).position_samples as f64;
                // Against where the timecode was when that is heard: a tick held back after the
                // report would otherwise be learnt into the lead, and stay under RESYNC_FRAMES.
                let target = self
                    .reported_heard
                    .and_then(|at| chase.chaser.position_at(at))
                    .map_or(now_target, |frame| track_samples(frame, rate, &spec));
                let off = heard - target;
                let off_frames = off / f64::from(spec.sample_rate) * fps(spec.rate);
                // What `heard` was read with: a render since may have applied the seek unheard.
                let applied = self.state_commands;
                // The core never played the line: what is told of it says nothing of the lead.
                let on_line = self.plays_on_line();
                let chase = self.chase.as_mut().unwrap();
                if !chase.learnt && !on_line {
                    // Only a seek of its own says how late what it sends is heard.
                    let Some(probe) = chase.probe else {
                        let lead = chase.lead;
                        self.chase_seek(seek, now, lead);
                        return;
                    };
                    if applied < probe.applied_at {
                        return;
                    }
                    let lead = (probe.lead - off / f64::from(spec.sample_rate)).clamp(0.0, most);
                    chase.lead = lead;
                    // Under RESYNC_FRAMES it would stay this far off for the whole run.
                    if off_frames.abs() > LEARNT_RESEEK_FRAMES {
                        // Without a position it is measured again on the next tick.
                        let ahead = Duration::from_secs_f64(lead);
                        if let Some(frame) = chase.chaser.position_ahead(now, ahead) {
                            chase.learnt = true;
                            let seek = track_samples(frame, rate, &spec).round() as i64;
                            self.chase_seek(seek.clamp(0, end), now, lead);
                        }
                        return;
                    }
                    chase.learnt = true;
                }
                // Judged CHASE_SETTLE + heard_in after the last still tick, as a seek is.
                let stood = chase
                    .stood
                    .filter(|at| now >= *at + CHASE_SETTLE + heard_in);
                if stood.is_some() {
                    chase.stood = None;
                    if off_frames.abs() > LEARNT_RESEEK_FRAMES {
                        let lead = chase.lead;
                        self.chase_seek(seek, now, lead);
                        return;
                    }
                }
                if off_frames.abs() <= RESYNC_FRAMES {
                    chase.off_since = None;
                    return;
                }
                let since = *chase.off_since.get_or_insert(now);
                if now >= since + RESYNC_AFTER {
                    chase.resyncs.push_back(now);
                    while chase
                        .resyncs
                        .front()
                        .is_some_and(|at| now >= *at + RELEARN_WINDOW)
                    {
                        chase.resyncs.pop_front();
                    }
                    let lead = chase.lead;
                    if chase.resyncs.len() >= RELEARN_RESYNCS {
                        eprintln!(
                            "chase: resynced {RELEARN_RESYNCS} times in {} s, learning the lead again",
                            RELEARN_WINDOW.as_secs()
                        );
                        chase.learn_again();
                    }
                    self.chase_seek(seek, now, lead);
                }
            }
            ChaseState::Stopped { .. } if held => {}
            ChaseState::Stopped { rate, frame } => self.hold_stopped(rate, frame),
            ChaseState::NoSignal => {
                self.drop_waiting_play();
                if self.playing() || self.plays_on_line() {
                    let seq = self.sent_seq;
                    let follows = self.open_unheard();
                    self.turn_unheard(None, Some(false));
                    self.send(Command::Pause { seq });
                    self.land_pause_on_line();
                    self.line_took_all(follows);
                }
            }
            ChaseState::Locking => self.drop_waiting_play(),
        }
    }

    /// The chase drives now: an app's play still waiting for its track is answered by the
    /// chase's next command, not dropped; at the latest when its load ends.
    fn drop_waiting_play(&mut self) {
        if let Some(seq) = self.waiting_play.take() {
            self.sent_seq = self.sent_seq.max(seq);
        }
    }

    /// Before a play on the silent clock: one try at the device chosen. True if it tried.
    fn reopen_chosen(&mut self) -> bool {
        let on_device = matches!(self.output, Some(Output::Device(_)));
        if on_device || self.playing() {
            return false;
        }
        let target = match self.chosen.clone() {
            None => return false,
            Some(None) => None,
            // Under the name it is listed as, which a twin's coming or going may have changed.
            Some(Some(chosen)) => {
                let outputs = self.devices.outputs_with_ids();
                let found = device_watch::matches(
                    std::slice::from_ref(&chosen),
                    &self.devices_in_use(),
                    &outputs,
                );
                match found.into_iter().find(|(wanted, _)| same(wanted, &chosen)) {
                    Some((_, device)) => Some(device),
                    None => return false,
                }
            }
        };
        self.reopen(Some(target));
        true
    }

    fn chase_play(&mut self, position: i64, now: Instant, lead: f64) {
        self.drop_waiting_play();
        let follows = self.open_unheard();
        self.chase_seek(position, now, lead);
        // A play waiting for its music does not run the line yet.
        let plays = self.loading.is_none();
        self.turn_unheard_at(
            Some(position),
            plays.then_some(true),
            Some(chase_heard(now, lead)),
        );
        let seq = self.sent_seq;
        if plays {
            self.send(Command::Play { seq });
            // Its landing drops the probe the seek set.
            self.land_on_line();
            self.probe(lead);
        } else {
            self.waiting_play = Some(seq);
        }
        self.line_took_all(follows);
    }

    /// `lead`: the one `position` was taken with.
    fn chase_seek(&mut self, position: i64, now: Instant, lead: f64) {
        if let Some(chase) = &mut self.chase {
            chase.moved = Some(now);
            chase.off_since = None;
            chase.held = None;
            // What the seek lands on is judged as any seek; a play after a pause is one too.
            chase.stood = None;
        }
        // Timecode coming in does not wait: a short silence beats falling behind it. Landed by
        // when it is heard: a render that wakes late would otherwise start it early.
        let follows = self.open_unheard();
        // The line too, as the lead may not be its device's latency.
        let heard = chase_heard(now, lead);
        let meant = heard.saturating_duration_since(self.epoch).as_nanos() as u64;
        // A chase's jump has no past to land back on.
        self.jump(position, false, Some((meant, None, false)));
        self.turn_unheard_at(Some(position), None, Some(heard));
        self.land_on_line();
        self.line_took_all(follows);
        self.probe(lead);
    }

    /// The lead is learnt from what was sent so far, once it is applied.
    fn probe(&mut self, lead: f64) {
        let applied_at = self.commands_sent + self.backlog.len() as u64;
        if let Some(chase) = &mut self.chase {
            chase.probe = Some(Probe { applied_at, lead });
        }
    }

    fn hold_stopped(&mut self, rate: FrameRate, frame: u64) {
        let Some(spec) = &self.spec else {
            return;
        };
        let samples = track_samples(frame as f64, rate, spec);
        self.hold_at((samples.round() as i64).clamp(0, spec.frames as i64));
    }

    /// Paused at `position`, sent once.
    fn hold_at(&mut self, position: i64) {
        let playing = self.playing();
        let Some(chase) = &mut self.chase else {
            return;
        };
        if !playing && chase.held == Some(position) {
            return;
        }
        chase.held = Some(position);
        chase.off_since = None;
        self.drop_waiting_play();
        // As Message::Pause, then Seek: a core that stands applies neither; the line tells both.
        let follows = self.open_unheard();
        self.turn_unheard(None, Some(false));
        let seq = self.sent_seq;
        self.send(Command::Pause { seq });
        self.turn_unheard(Some(position), None);
        self.jump(position, false, None);
        self.line_took_all(follows);
    }

    /// Invalidated again within a second: lost instead, and found by the watch.
    fn reopen_now(&mut self) -> bool {
        let now = Instant::now();
        let again = self.invalidated_at.is_some_and(|at| now < at + WATCH_EVERY);
        self.invalidated_at = Some(now);
        !again
    }

    fn device_invalidated(&self) -> Option<String> {
        match &self.output {
            Some(Output::Device(device)) => device.health.invalidated(),
            _ => None,
        }
    }

    fn slot_1_waits(&self) -> bool {
        self.music_slot.state != MusicSlotState::Running
    }

    fn slot_1_state(&self, name: Option<&DeviceRef>, problem: Option<&Problem>) -> MusicSlotState {
        match name {
            Some(name) if self.listed(name, problem) => MusicSlotState::Failed,
            Some(_) => MusicSlotState::NotConnected,
            None if matches!(problem, Some(Problem::NoDevice)) => MusicSlotState::NoDevice,
            None if self.devices.outputs().is_empty() => MusicSlotState::NoDevice,
            None => MusicSlotState::Failed,
        }
    }

    fn device_found(&mut self, found: Found) {
        // A name is told once: what still fails is asked for again.
        self.watch_sent = None;
        match found.kind {
            Kind::Output
                if self.slot_1_waits()
                    && matches!(&self.chosen, Some(Some(chosen)) if same(chosen, &found.wanted)) =>
            {
                self.slot_1_found(found)
            }
            Kind::Output => {
                for index in 0..MAX_LTC_SLOTS {
                    let slot = &self.ltc_slots[index];
                    let Some(wanted) = slot.wanted.as_ref().map(LtcSlot::device_ref) else {
                        continue;
                    };
                    if !same(&wanted, &found.wanted) {
                        continue;
                    }
                    match slot.state {
                        LtcSlotState::Lost | LtcSlotState::Failed => {
                            self.open_ltc_as(index, Some(&found.device))
                        }
                        // Slot 1 already plays a stand-in.
                        LtcSlotState::WithMusicInstead if names_another(&wanted, &found.device) => {
                            self.ltc_slots[index].turned_down = Some(found.device.clone());
                        }
                        LtcSlotState::WithMusicInstead => {
                            self.open_ltc_as(index, Some(&found.device))
                        }
                        _ => {}
                    }
                }
            }
            Kind::DefaultOutput if self.slot_1_waits() && matches!(self.chosen, Some(None)) => {
                self.slot_1_found(found)
            }
            Kind::Input => {
                if self.lost_input().as_deref() == Some(found.wanted.label.as_str()) {
                    if let Some(chase) = &mut self.chase {
                        chase.source.reopen(&found.device.label);
                    }
                }
            }
            Kind::DefaultOutput => {}
        }
        self.publish_status();
    }

    fn lost_input(&self) -> Option<String> {
        let source = &self.chase.as_ref()?.source;
        (source.problem() == Some(InputProblem::InputDevice))
            .then(|| source.input_device())
            .flatten()
    }

    fn slot_1_found(&mut self, found: Found) {
        let target = match found.kind {
            Kind::DefaultOutput => None,
            Kind::Output | Kind::Input => Some(found.device),
        };
        if self.runs_on() {
            self.attach(target);
            return;
        }
        // A chase waiting tries the device too: this try is its try.
        if let Some(chase) = &mut self.chase {
            chase.device_tried = Some(Instant::now());
        }
        self.reopen(Some(target));
    }

    fn update_watch(&mut self) {
        let mut wanted = device_watch::Wanted {
            outputs_in_use: self.devices_in_use(),
            ..device_watch::Wanted::default()
        };
        wanted.outputs = self.waiting_outputs();
        // Not to be found again, nor given to a twin, while it attaches.
        wanted.outputs_in_use.extend(
            self.incoming
                .as_ref()
                .map(|i| DeviceRef::of(&i.device.info)),
        );
        wanted.outputs_in_use.extend(
            self.ltc_slots
                .iter()
                .filter(|slot| slot.state == LtcSlotState::WithMusicInstead)
                .filter_map(|slot| slot.turned_down.clone()),
        );
        wanted.default_output =
            self.incoming.is_none() && self.slot_1_waits() && matches!(self.chosen, Some(None));
        wanted.inputs.extend(self.lost_input());
        if self.watch_sent.as_ref() == Some(&wanted) {
            return;
        }
        if let Some(watch) = &self.device_watch {
            watch.want(wanted.clone());
        }
        self.watch_sent = Some(wanted);
    }

    fn device_gone(&mut self) -> Option<String> {
        let Some(Output::Device(device)) = &self.output else {
            return None;
        };
        if let Some(why) = device.health.lost() {
            return Some(why);
        }
        self.watch
            .check(device.health.callbacks(), Instant::now())
            .then(|| "the device stopped asking for audio".to_string())
    }

    fn report(&mut self) {
        let heard_before = self.reported_heard.take();
        let published = self.link.shared.read().loads;
        while let Some(change) = self.link.changes.try_pop() {
            if change.commands < self.settled_at {
                continue;
            }
            self.follow(change.loads);
            self.told_records = change.records;
            // Told already on the line it turned while the device stood: told again it goes back.
            // Counted in commands: a page made again counts its seqs from the start.
            if change.commands < self.told_on_line {
                continue;
            }
            let view = self.view_of(change.loads);
            let state = self.state(view.as_deref(), change, change.snapshot.position);
            self.send_state(state, false);
        }
        self.forget_views_before(published);
        if self.tell_turned_line() {
            return;
        }
        if let Some((position, heard)) = self.run_on_heard(Instant::now()) {
            if self.tell_run_on(position, heard) {
                return;
            }
        }
        let applied = self.link.shared.read();
        if applied.commands < self.settled_at {
            return;
        }
        // Told after the changes, it would turn the transport back; the render publishes soon.
        // What was told stands, with when it is heard: the chase reads them together.
        if applied.records < self.told_records {
            self.reported_heard = heard_before;
            return;
        }
        // Left for a command sent past it, the line told stands until the core takes what it told.
        if applied.commands < self.told_on_line && !self.stood_on_line(&applied) {
            self.reported_heard = heard_before;
            return;
        }
        self.follow(applied.loads);
        // Taken by the audio side, the clearing stands: any switch before it was followed above.
        if self
            .cleared_next
            .as_ref()
            .is_some_and(|cleared| applied.commands >= cleared.sent)
        {
            self.cleared_next = None;
            self.feed_senders();
        }
        let map = &self.link.shared.map;
        let newest = map.read();
        self.smoother.update(newest);
        let now = self.epoch.elapsed().as_nanos() as u64;
        // With an output delay, a loop's jump rendered is heard that much later; a seek or a play
        // is told at once, as asked, and another track on its own line.
        let effect = map.in_effect(now);
        // Newer than the snapshot read above, it is told on the next report.
        let asked = map.asked().filter(|asked| {
            asked.loads == applied.loads
                && asked.generation > effect.anchor.generation
                && asked.generation <= applied.snapshot.generation
        });
        let (anchor, loop_end) = match (effect.anchor.loads == applied.loads, asked) {
            (false, _) => (newest, None),
            // Its own jumps after it, rendered too, are heard later still.
            (true, Some(asked)) => {
                let b = applied.snapshot.loop_span.map(|(_, b)| b);
                (asked, b.filter(|&b| asked.position < b))
            }
            (true, None) => (effect.anchor, effect.loop_end),
        };
        if self.heard.generation() != Some(anchor.generation) {
            self.generation_start = map
                .began(anchor.generation)
                .map_or(anchor.position, |began| began.min(anchor.position));
        }
        self.heard.update(anchor);
        let starts = map
            .began(newest.generation)
            .map_or(newest.position, |began| began.min(newest.position));
        let view = self.view_of(applied.loads);
        let snapshot = applied.snapshot;
        let mut position = snapshot.position;
        let same = anchor.loads == applied.loads;
        if snapshot.status == Status::Playing && same && !anchor.playing {
            // A play not heard yet stands where it starts.
            position = starts;
        } else if snapshot.status == Status::Playing
            && (same || self.heard.generation() == Some(snapshot.generation))
        {
            let heard = self.heard.position_at(now);
            // A device gone quiet is not yet known lost: the line runs on past what it rendered,
            // but not round a loop it has not rendered.
            let end = view.as_ref().map_or(i64::MAX, |view| view.frames.0);
            let most = match snapshot.loop_span {
                // Rendered past a jump not heard yet: the line heard goes on up to it.
                _ if same && anchor.generation != snapshot.generation => {
                    loop_end.map_or(end, |b| b - 1)
                }
                _ if !self.device_still() => position,
                Some((_, b)) if position < b => position.max(b - 1),
                _ => position.max(end),
            };
            // Past its own jumps the snapshot is on a later line: this one starts where it began.
            let least = match same && anchor.generation != snapshot.generation {
                true => self.generation_start,
                false => self.generation_start.min(position),
            };
            position = heard.clamp(least.min(most), most);
            if self.floor.0 == anchor.generation {
                position = position.max(self.floor.1);
            }
            self.floor = (anchor.generation, position);
            let heard_at = Duration::from_nanos(self.heard.nanos_at(position));
            self.reported_heard = Some(self.epoch + heard_at);
        }
        let mut state = self.state(view.as_deref(), applied, position);
        // Standing on what was sent since, it is told as that would be heard. Before the core's
        // first callback there is no line to tell: open_unheard waits for its Load to apply.
        let line = self.unheard.filter(|_| self.stood_on_line(&applied));
        if let Some((line, position)) =
            line.and_then(|line| Some((line, self.unheard_at(Instant::now())?)))
        {
            self.told_on_line = self.line_sent;
            state.position_samples = position;
            // The line has taken in all that was sent: told as of that, whatever the core stands on.
            state.seq = state.seq.max(self.sent_seq);
            if line.moving {
                state.status = Status::Playing;
                // The line stands until it is heard: told with when that is, not when it is told.
                let heard = Instant::now().max(line.at);
                let nanos = heard.duration_since(self.epoch).as_nanos() as f64;
                state.heard_at_unix_ms = unix_ms_at(nanos, self.epoch.elapsed(), SystemTime::now());
                self.reported_heard = Some(heard);
            } else if state.status == Status::Playing {
                state.status = Status::Paused;
            }
        }
        self.hold_attach_floor(&mut state);
        self.send_state(state.clone(), true);
        *lock(&self.public.state) = state;
        self.state_commands = applied.commands;
    }

    /// A Pause or Play the new core has not taken its install for yet is told on the line it
    /// turned: a core that stands from its start never says so itself.
    fn tell_turned_line(&mut self) -> bool {
        let applied = self.link.shared.read();
        let turned = applied.commands < self.settled_at && self.transport_sent > self.settled_at;
        let line = self.unheard.filter(|line| line.loads == self.current);
        let (Some(line), true) = (line, turned) else {
            return false;
        };
        let mut state = lock(&self.public.state).clone();
        let id = self.view.as_ref().map(|view| view.id.clone());
        // Played again once told paused; a line still running is told as before.
        let ours = self.line_told || state.status == Status::Paused;
        if state.track_id != id || (line.moving && !ours) {
            return false;
        }
        let Some(position) = self.unheard_at(Instant::now()) else {
            return false;
        };
        state.seq = state.seq.max(self.sent_seq);
        state.position_samples = position;
        if line.moving {
            state.status = Status::Playing;
            // Up to where the Play turned it, the line stands: it is heard from then on.
            let heard = Instant::now().max(line.at);
            let nanos = heard.duration_since(self.epoch).as_nanos() as f64;
            state.heard_at_unix_ms = unix_ms_at(nanos, self.epoch.elapsed(), SystemTime::now());
            self.reported_heard = Some(heard);
        } else {
            state.status = Status::Paused;
            state.heard_at_unix_ms = None;
        }
        self.line_told = true;
        self.send_state(state.clone(), true);
        *lock(&self.public.state) = state;
        true
    }

    /// The playhead told on the line heard, never back from what was told; false when what
    /// was told is not this line playing.
    fn tell_run_on(&mut self, position: i64, heard: Instant) -> bool {
        let mut state = lock(&self.public.state).clone();
        let id = self.view.as_ref().map(|view| view.id.clone());
        if state.status != Status::Playing || state.track_id != id {
            return false;
        }
        // What the new core told since, a Pause say, is told as it is, not played over.
        let newer = self
            .reported
            .as_ref()
            .is_some_and(|last| last.seq != state.seq || last.status != Status::Playing);
        if newer {
            return false;
        }
        // A line a little behind what the old core told stands; far behind, it went round.
        let back = state.position_samples - position;
        let round = state
            .loop_range
            .is_some_and(|(a, b)| back > (b - a) as i64 / 2);
        if back <= 0 || round {
            state.position_samples = position;
        }
        // Told on the line ahead of what the new core has rendered: the heard position, held to
        // that, stands here until it catches up. Across a wrap the floor goes round with it.
        if let Some((track, floor)) = &mut self.attach_floor {
            if *track == state.track_id {
                *floor = state.position_samples;
            }
        }
        let nanos = heard.duration_since(self.epoch).as_nanos() as f64;
        state.heard_at_unix_ms = unix_ms_at(nanos, self.epoch.elapsed(), SystemTime::now());
        self.reported_heard = Some(heard);
        self.send_state(state.clone(), true);
        *lock(&self.public.state) = state;
        true
    }

    fn hold_attach_floor(&mut self, state: &mut TransportState) {
        let Some((track, floor)) = &self.attach_floor else {
            return;
        };
        // Further back than a block or two is a seek or a loop, not the attach.
        let near = i64::from(state.sample_rate / 20);
        let behind = floor - state.position_samples;
        if state.status == Status::Playing
            && state.track_id == *track
            && (1..near).contains(&behind)
        {
            state.position_samples = *floor;
        } else {
            self.attach_floor = None;
        }
    }

    /// The view of the track the audio side has after `loads` loads.
    fn view_of(&self, loads: u64) -> Option<Arc<View>> {
        self.views
            .iter()
            .find(|(number, _)| *number == loads)
            .and_then(|(_, view)| view.clone())
    }

    /// `published` is read before the queue is drained: a render queues its changes before it
    /// publishes, so none still to come is of an older load.
    fn forget_views_before(&mut self, published: u64) {
        while self.views.len() > 1 && self.views[0].0 < published {
            self.views.pop_front();
        }
    }

    fn state(&self, view: Option<&View>, applied: Applied, position: i64) -> TransportState {
        let put_back = self
            .put_back
            .is_some_and(|(loads, sent)| applied.loads == loads && applied.commands < sent);
        let start = view.filter(|_| put_back).map(|view| view.pre_roll.0);
        let position = start.unwrap_or(position);
        TransportState {
            seq: applied.snapshot.seq,
            status: applied.snapshot.status,
            track_id: view.map(|view| view.id.clone()),
            position_samples: self.to_track(view, applied.loads, position),
            sample_rate: view.map_or(self.engine_rate, |view| view.rate),
            driver: self.driver,
            loop_range: self.loop_range_of(view, applied.loads, self.loop_span_told(applied)),
            heard_at_unix_ms: self.heard_at(applied.snapshot, position),
            play_pending: self.waiting_play.is_some(),
        }
    }

    fn loop_span_told(&self, applied: Applied) -> Option<(i64, i64)> {
        let on_the_way = self
            .loop_sent
            .filter(|sent| sent.loads == applied.loads && applied.commands < sent.commands);
        applied
            .snapshot
            .loop_span
            .or(on_the_way.map(|sent| sent.span))
    }

    /// From the smoothed line the position was read on, so the window's clock does not shake; a
    /// break the smoother has not seen yet is read from its first anchor.
    fn heard_at(&self, snapshot: Snapshot, position: i64) -> Option<f64> {
        if snapshot.status != Status::Playing {
            return None;
        }
        let nanos = if let Some(at) = self.reported_heard {
            at.saturating_duration_since(self.epoch).as_nanos() as f64
        } else if self.smoother.generation() == Some(snapshot.generation) {
            self.smoother.nanos_at(position) as f64
        } else {
            let map = &self.link.shared.map;
            let latest = map.read();
            // A change told late: the audio side may have rendered past its generation since.
            let anchor = if latest.generation == snapshot.generation {
                latest
            } else {
                map.latest_of(snapshot.generation)?
            };
            if !anchor.playing {
                return None;
            }
            let per_sample = 1e9 / f64::from(self.engine_rate.max(1));
            anchor.at_nanos as f64 + (position - anchor.position) as f64 * per_sample
        };
        unix_ms_at(nanos, self.epoch.elapsed(), SystemTime::now())
    }

    /// Sends `state` if it differs from the last one sent, or, when `periodic`, if it is time. Moved
    /// only, it waits for that time: a later report still finds it moved.
    fn send_state(&mut self, state: TransportState, periodic: bool) {
        let changed = self.reported.as_ref().is_none_or(|last| {
            last.seq != state.seq
                || last.status != state.status
                || last.track_id != state.track_id
                || last.driver != state.driver
                || last.loop_range != state.loop_range
                || last.play_pending != state.play_pending
        });
        let now = Instant::now();
        let playing = state.status == Status::Playing;
        // A chase moves it while it stands, with no new seq.
        let moved = self
            .reported
            .as_ref()
            .is_some_and(|last| last.position_samples != state.position_samples);
        let due = periodic && (playing || moved) && now >= self.next_report;
        if changed || due {
            self.caching.playing.store(playing, Ordering::Relaxed);
            self.reported = Some(state.clone());
            self.next_report = if changed && !playing {
                // The place a chase holds it at follows its pause at once.
                now
            } else if changed {
                now + PLAYING_REPORT
            } else {
                next_report(self.next_report, now)
            };
            (self.events)(EngineEvent::Transport(state));
        }
    }

    fn to_track(&self, view: Option<&View>, loads: u64, position: i64) -> i64 {
        let Some(view) = view else {
            return position;
        };
        if position == view.pre_roll.0 {
            return view.pre_roll.1;
        }
        if position == view.frames.0 {
            return view.frames.1;
        }
        if let Some((number, engine, track)) = self.seek {
            if number <= loads && engine == position {
                return track;
            }
        }
        to_track(position, view.rate, self.engine_rate)
    }
}

fn rate_problem(file_rate: u32, track_rate: u32) -> Problem {
    Problem::Media(MediaProblem::plain(format!(
        "the file is {file_rate} Hz but the track says {track_rate} Hz"
    )))
}

// On a grid, so a late tick does not push every later report back; after a stall, no burst.
fn next_report(due: Instant, now: Instant) -> Instant {
    let next = due + PLAYING_REPORT;
    if next > now {
        next
    } else {
        now + PLAYING_REPORT
    }
}

/// `nanos` after the epoch, on the system clock. Read again at each report: the monotonic clock
/// stops while the machine sleeps and the system clock may be set, so their offset moves.
fn unix_ms_at(nanos: f64, since_epoch: Duration, now: SystemTime) -> Option<f64> {
    let now_ms = now.duration_since(UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0;
    Some(now_ms - since_epoch.as_secs_f64() * 1000.0 + nanos / 1e6)
}

/// Not the device `wanted` names, by its id or by the raw id its label carries. A plain label
/// cannot tell its own device renamed from a stand-in, so that one is taken.
fn names_another(wanted: &DeviceRef, found: &DeviceRef) -> bool {
    let raw_of = |device: &DeviceRef| match device.id.as_deref() {
        Some(id) => Some(id.split_once(':')?.1.to_string()),
        None => device_watch::parts(&device.label).1.map(str::to_string),
    };
    match (&wanted.id, device_watch::parts(&wanted.label).1) {
        (Some(_), _) => !same(wanted, found),
        (None, Some(raw)) => {
            found.label != wanted.label && raw_of(found).is_some_and(|found| found != raw)
        }
        (None, None) => false,
    }
}

/// WASAPI's default reroutes its stream to another device: the id would not stay.
fn ran_on_id(chosen: &Option<Option<DeviceRef>>, id: Option<String>) -> Option<String> {
    id.filter(|id| !(matches!(chosen, Some(None)) && id.starts_with("wasapi:")))
}

#[cfg(test)]
mod slow_reads_tests;

#[cfg(test)]
mod report_tests;

#[cfg(test)]
mod ltc_feed_tests;

#[cfg(test)]
mod next_length_tests;

#[cfg(test)]
mod disk_tests;

#[cfg(test)]
mod chase_next_tests;
#[cfg(test)]
mod coming_next_tests;

#[cfg(test)]
mod chase_stop_tests;

#[cfg(test)]
mod midnight_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slot_follow::{follow, FollowConfig};
    use std::io::Write;

    #[cfg(windows)]
    #[test]
    fn music_is_decoded_at_normal_priority_on_windows() {
        use thread_priority::windows::WinAPIThreadPriority;
        let decoding = at_decode_priority(|| {
            thread_priority::get_current_thread_priority()
                .map_err(|error| MediaError::Io(format!("{error:?}")))
        });
        let normal = ThreadPriority::Os(WinAPIThreadPriority::Normal.into());
        assert_eq!(decoding.unwrap(), normal);
    }

    #[test]
    fn a_found_device_is_another_by_its_id_or_the_raw_id_of_the_label() {
        let device = |label: &str, id: Option<&str>| DeviceRef {
            id: id.map(Into::into),
            ..label.into()
        };
        let by_label = device("USB (id1)", None);
        assert!(names_another(
            &by_label,
            &device("USB (id9)", Some("fake:id9"))
        ));
        assert!(
            !names_another(&by_label, &device("USB", Some("fake:id1"))),
            "renamed"
        );
        assert!(
            !names_another(&by_label, &device("USB", None)),
            "no id to tell"
        );
        let own_brackets = device("Speakers (Realtek)", None);
        assert!(!names_another(
            &own_brackets,
            &device("Speakers (Realtek)", Some("wasapi:{1}"))
        ));
        assert!(!names_another(
            &device("USB", None),
            &device("USB", Some("fake:id9"))
        ));
        let by_id = device("USB", Some("fake:id1"));
        assert!(!names_another(
            &by_id,
            &device("USB (id1)", Some("fake:id1"))
        ));
        assert!(names_another(&by_id, &device("USB", Some("fake:id9"))));
    }

    #[test]
    fn a_found_device_without_an_id_is_another_by_the_raw_id_of_its_label() {
        let by_label = DeviceRef::from("USB (id1)");
        assert!(names_another(&by_label, &DeviceRef::from("USB (hw:2,0)")));
        assert!(!names_another(&by_label, &DeviceRef::from("USB (id1)")));
    }

    #[test]
    fn the_default_device_keeps_its_id_unless_wasapi_reroutes_it() {
        let wasapi = || Some("wasapi:{0.0.0.1}".to_string());
        let alsa = || Some("alsa:hw:CARD=USB,DEV=0".to_string());
        assert_eq!(ran_on_id(&Some(None), wasapi()), None);
        assert_eq!(ran_on_id(&Some(None), alsa()), alsa());
        let chosen = Some(Some(DeviceRef::from("Speakers")));
        assert_eq!(ran_on_id(&chosen, wasapi()), wasapi());
    }

    #[test]
    fn a_held_chase_waits_for_the_delay_only_when_music_is_heard() {
        let heard_in = Duration::from_millis(540);
        assert_eq!(heard_after_seek(true, heard_in), heard_in);
        assert_eq!(heard_after_seek(false, heard_in), Duration::ZERO);
    }

    fn caching(dir: &Path) -> Caching {
        Caching {
            config: StreamConfig::new(dir.join("cache")),
            public: Arc::new(Public::new(u64::MAX)),
            playing: Arc::default(),
        }
    }

    fn one_second(dir: &Path) -> Source {
        let path = dir.join("long.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..96_000 {
            writer.write_sample((i % 20_000) as i16).unwrap();
        }
        writer.finalize().unwrap();
        Source { path, ltc: vec![] }
    }

    // The stream of `source`, and how many times its cache reported making progress.
    fn streamed(source: &Source, caching: &Caching) -> (BlockStream, usize) {
        let mut reports = 0;
        let cancel = AtomicBool::new(false);
        let stream = stream_music(source, 48_000, 48_000, &cancel, caching, &mut |_| {
            reports += 1
        });
        (stream.unwrap(), reports)
    }

    fn first_frames(stream: &BlockStream) -> Vec<f32> {
        let until = Instant::now() + Duration::from_secs(10);
        while !stream.ready(0) {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(1));
        }
        let (mut left, mut right) = (vec![0.0; 1_000], vec![0.0; 1_000]);
        assert!(stream.read(0, &mut left, &mut right));
        left
    }

    fn damage(caching: &Caching, source: &Source) -> PathBuf {
        let key = CacheKey::of(&source.path, &source.ltc, 48_000).unwrap();
        let path = caching.config.cache_dir.join(key.file_name());
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[..8].copy_from_slice(b"DAMAGED!");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_cache_a_track_holds_is_played_again_and_never_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let (caching, source) = (caching(dir.path()), one_second(dir.path()));
        let (first, reports) = streamed(&source, &caching);
        assert!(reports > 0);
        let heard = first_frames(&first);
        // Damaged on disk while the track holds it: on Windows it could not be replaced.
        let path = damage(&caching, &source);
        let (again, reports) = streamed(&source, &caching);
        assert_eq!(reports, 0);
        assert_eq!(&std::fs::read(&path).unwrap()[..8], b"DAMAGED!");
        assert_eq!(first_frames(&again), heard);
    }

    #[test]
    fn a_stream_is_handed_over_with_its_head_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let (caching, source) = (caching(dir.path()), one_second(dir.path()));
        for _ in 0..3 {
            let (stream, _) = streamed(&source, &caching);
            assert!(stream.ready(0));
        }
    }

    #[test]
    fn music_shared_with_the_next_track_is_handed_over_with_its_head_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let (caching, source) = (caching(dir.path()), one_second(dir.path()));
        let (stream, _) = streamed(&source, &caching);
        let cached = Cached {
            source,
            engine_rate: 48_000,
            file: FileRead::default(),
            file_rate: 48_000,
            media: Music::Stream(Arc::new(stream)),
        };
        for _ in 0..3 {
            let Some(Cached {
                media: Music::Stream(fork),
                ..
            }) = cached.share()
            else {
                panic!("no stream shared");
            };
            assert!(fork.ready(0));
        }
    }

    #[test]
    fn a_cache_being_opened_or_made_is_not_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("00000000000000aa.pcm");
        std::fs::write(&path, [0u8; 100]).unwrap();
        let public = Public::new(u64::MAX);
        let pending = public.claim(&path, &AtomicBool::new(false)).unwrap();
        assert_eq!(public.trim(dir.path(), 0).unwrap(), 0);
        assert!(path.exists());
        drop(pending);
        assert_eq!(public.trim(dir.path(), 0).unwrap(), 100);
    }

    #[test]
    fn the_cache_the_next_track_wants_is_not_removed() {
        let dir = tempfile::tempdir().unwrap();
        let (caching, source) = (caching(dir.path()), one_second(dir.path()));
        drop(streamed(&source, &caching));
        let public = caching.public.clone();
        let until = Instant::now() + Duration::from_secs(10);
        while lock(&public.caches)
            .held
            .iter()
            .any(|cache| cache.strong_count() > 0)
        {
            assert!(Instant::now() < until, "the loader kept the cache");
            thread::sleep(Duration::from_millis(1));
        }
        let cache_dir = &caching.config.cache_dir;
        // Told on the control thread, which must not read the disk: the source, not the key.
        let wanted = public.want(source, 48_000);
        assert_eq!(public.trim(cache_dir, 0).unwrap(), 0);
        drop(wanted);
        assert!(public.trim(cache_dir, 0).unwrap() > 0);
    }

    #[test]
    fn a_cache_another_thread_is_making_is_waited_for_not_made_twice() {
        let dir = tempfile::tempdir().unwrap();
        let (caching, source) = (caching(dir.path()), one_second(dir.path()));
        let key = CacheKey::of(&source.path, &source.ltc, 48_000).unwrap();
        let path = caching.config.cache_dir.join(key.file_name());
        let public = caching.public.clone();
        let Ok(Claim::Free(first)) = public.claim(&path, &AtomicBool::new(false)) else {
            panic!("the first claim waited");
        };
        let other = {
            let caching = caching.clone();
            thread::spawn(move || streamed(&source, &caching).1)
        };
        thread::sleep(Duration::from_millis(50));
        assert!(!other.is_finished(), "the second load went on");
        drop(first);
        assert!(other.join().unwrap() > 0);
    }

    #[test]
    fn a_head_that_will_not_read_fails_the_load_before_the_wait_is_over() {
        let window = Window::new(&StreamConfig::new("/cache".into()), 48_000);
        let stream = BlockStream::start(Arc::new(Unreadable), window, Arc::default()).unwrap();
        let started = Instant::now();
        let Err(MediaError::Cache(CacheFault::Read, error)) =
            with_head(stream, &AtomicBool::new(false))
        else {
            panic!("the load went on");
        };
        assert!(started.elapsed() < HEAD_WAIT);
        assert_eq!(
            error,
            "the cache could not be read: a disk that never answers"
        );
    }

    /// Its first read fails.
    struct Hiccup(Media, AtomicBool);

    impl BlockSource for Hiccup {
        fn frames(&self) -> u64 {
            self.0.frames()
        }

        fn read(
            &self,
            first: u64,
            out: &mut [f32],
            scratch: &mut Vec<u8>,
        ) -> std::io::Result<usize> {
            if !self.1.swap(true, Ordering::Relaxed) {
                return Err(std::io::Error::other("a hiccup"));
            }
            self.0.read(first, out, scratch)
        }
    }

    #[test]
    fn one_failed_read_of_the_head_is_tried_again() {
        let media = Media {
            sample_rate: 48_000,
            left: vec![0.0; 1_000].into_boxed_slice(),
            right: vec![0.0; 1_000].into_boxed_slice(),
        };
        let window = Window::new(&StreamConfig::new("/cache".into()), 48_000);
        let source = Arc::new(Hiccup(media, AtomicBool::new(false)));
        let stream = BlockStream::start(source, window, Arc::default()).unwrap();
        let stream = with_head(stream, &AtomicBool::new(false)).expect("the head read again");
        assert!(stream.ready(0));
    }

    struct Unreadable;

    impl BlockSource for Unreadable {
        fn frames(&self) -> u64 {
            1_000_000
        }

        fn read(&self, _: u64, _: &mut [f32], _: &mut Vec<u8>) -> std::io::Result<usize> {
            Err(std::io::Error::other("a disk that never answers"))
        }
    }

    #[cfg(unix)]
    #[test]
    fn files_eviction_could_not_remove_are_told_until_one_goes_through() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        std::fs::create_dir(&cache).unwrap();
        std::fs::write(cache.join("00000000000000cc.pcm"), [0u8; 100]).unwrap();
        let mode = |mode| std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(mode));
        mode(0o555).unwrap();
        if std::fs::write(cache.join("x"), b"").is_ok() {
            mode(0o755).unwrap();
            eprintln!("skipped: run as root, the folder could not be locked");
            return;
        }
        let public = Public::new(u64::MAX);
        let stuck = public.trim(&cache, 0);
        mode(0o755).unwrap();
        assert!(stuck.is_err());
        assert_eq!(
            lock(&public.trouble).as_deref(),
            Some("some cache files could not be removed (1); the cache may be over its cap")
        );
        assert_eq!(public.trim(&cache, 0).unwrap(), 100);
        assert_eq!(*lock(&public.trouble), None);
        assert_eq!(public.troubled.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_seek_waits_a_quarter_second_at_most() {
        let window = Window::new(&StreamConfig::new("/cache".into()), 48_000);
        let stream = BlockStream::start(Arc::new(Unreadable), window, Arc::default()).unwrap();
        let started = Instant::now();
        assert!(!wait_for_all_blocks(&[(&stream, 500_000)], || false));
        let waited = started.elapsed();
        assert!(waited >= SEEK_WAIT && waited < SEEK_WAIT * 4, "{waited:?}");
    }

    #[test]
    fn a_seek_wait_ends_at_once_when_a_newer_seek_is_queued() {
        let window = Window::new(&StreamConfig::new("/cache".into()), 48_000);
        let stream = BlockStream::start(Arc::new(Unreadable), window, Arc::default()).unwrap();
        let started = Instant::now();
        assert!(!wait_for_all_blocks(&[(&stream, 500_000)], || true));
        assert!(started.elapsed() < SEEK_WAIT / 4, "{:?}", started.elapsed());
    }

    struct Slow(Media);

    impl BlockSource for Slow {
        fn frames(&self) -> u64 {
            self.0.frames()
        }

        fn read(
            &self,
            first: u64,
            out: &mut [f32],
            scratch: &mut Vec<u8>,
        ) -> std::io::Result<usize> {
            thread::sleep(Duration::from_millis(10));
            self.0.read(first, out, scratch)
        }
    }

    #[test]
    fn a_failing_slot_does_not_end_the_wait_for_the_music() {
        let window = || Window::new(&StreamConfig::new("/cache".into()), 48_000);
        let aux = BlockStream::start(Arc::new(Unreadable), window(), Arc::default()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !aux.fault().is_some_and(|(tries, _)| tries >= FAULT_TRIES) {
            assert!(Instant::now() < until, "the slot never failed");
            thread::sleep(Duration::from_millis(10));
        }
        let media = Media {
            sample_rate: 48_000,
            left: vec![0.0; 48_000].into_boxed_slice(),
            right: vec![0.0; 48_000].into_boxed_slice(),
        };
        let music = BlockStream::start(Arc::new(Slow(media)), window(), Arc::default()).unwrap();
        let began = Instant::now();
        assert!(!wait_for_all_blocks(&[(&aux, 0), (&music, 0)], || false));
        if !music.holds(0) {
            // Out of time, not given up early: on a machine whose sleeps wake late, the slow
            // source is slower still.
            let waited = began.elapsed();
            assert!(waited >= SEEK_WAIT, "the wait ended after {waited:?}");
            let test = thread::current().name().unwrap_or("?").to_string();
            let _ = writeln!(std::io::stderr(), "{test} not checked: the reads woke late");
        }
    }

    #[test]
    fn a_damaged_cache_no_track_holds_is_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let (caching, source) = (caching(dir.path()), one_second(dir.path()));
        let (first, _) = streamed(&source, &caching);
        let heard = first_frames(&first);
        drop(first);
        // The stream's reader lets go of the cache a moment after the stream goes.
        let until = Instant::now() + Duration::from_secs(10);
        while lock(&caching.public.caches)
            .held
            .iter()
            .any(|cache| cache.strong_count() > 0)
        {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(1));
        }
        let path = damage(&caching, &source);
        let (again, reports) = streamed(&source, &caching);
        assert!(reports > 0);
        assert_eq!(&std::fs::read(&path).unwrap()[..8], b"CUEBOPCM");
        assert_eq!(first_frames(&again), heard);
    }

    fn music(id: &str, frames: usize) -> Arc<LoadedTrack> {
        Arc::new(LoadedTrack {
            id: id.into(),
            media: Some(
                Media {
                    sample_rate: 48_000,
                    left: vec![0.1; frames].into_boxed_slice(),
                    right: vec![0.1; frames].into_boxed_slice(),
                }
                .into(),
            ),
            frames: frames as i64,
            pre_roll: 0,
            rate: FrameRate::F25,
            offset_frames: 0,
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        })
    }

    fn counted(id: &str, frames: usize) -> Arc<LoadedTrack> {
        let values: Box<[f32]> = (0..frames).map(|n| n as f32).collect();
        Arc::new(LoadedTrack {
            id: id.into(),
            media: Some(
                Media {
                    sample_rate: 48_000,
                    left: values.clone(),
                    right: values,
                }
                .into(),
            ),
            frames: frames as i64,
            pre_roll: 0,
            rate: FrameRate::F25,
            offset_frames: 0,
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        })
    }

    const BLOCK: usize = 512;

    fn block_heard(block: u64) -> u64 {
        1_000_000_000 + block * BLOCK as u64 * 1_000_000_000 / 48_000
    }

    /// Every frame on the wire that plays a sample of a counted track, with the position the
    /// time map gives for the moment it is heard.
    fn wire_and_map(
        renderer: &mut Renderer,
        shared: &Shared,
        blocks: std::ops::Range<u64>,
    ) -> Vec<(f32, Option<i64>)> {
        let mut out = vec![0.0; 2 * BLOCK];
        let mut seen = Vec::new();
        for block in blocks {
            let heard = block_heard(block);
            renderer.render(&mut out, heard);
            for (k, frame) in out.chunks(2).enumerate() {
                let at = heard + k as u64 * 1_000_000_000 / 48_000;
                let anchor = shared.map.read_at(at);
                let position = anchor.playing.then(|| {
                    anchor.position
                        + ((at - anchor.at_nanos) as f64 * 48_000.0 / 1e9).round() as i64
                });
                seen.push((frame[0], position));
            }
        }
        seen
    }

    fn assert_on_the_wire(seen: &[(f32, Option<i64>)]) {
        let mut checked = 0;
        // Past the fades, a frame plays its own number: the map must say that number. A pause's
        // fade starts at full level, so one frame on each side must follow on too.
        for window in seen.windows(3) {
            let [(before, _), (value, position), (after, _)] = window else {
                continue;
            };
            if *value > 0.0 && *value == before + 1.0 && *after == value + 1.0 {
                let Some(position) = *position else {
                    panic!("{value} after {before}: not playing on the map");
                };
                assert!((position - *value as i64).abs() <= 1, "{value}: {position}");
                checked += 1;
            }
        }
        assert!(checked > 10_000, "{checked}");
    }

    #[test]
    fn every_anchor_moves_with_the_output_delay() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
        push(&mut link, Command::OutputDelay { frames: 4_800 });
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(counted("t", 200_000)),
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        let seen = wire_and_map(&mut renderer, &link.shared, 0..200);
        assert!(seen[..4_800].iter().all(|(value, _)| *value == 0.0));
        assert_on_the_wire(&seen);
    }

    fn push(link: &mut Link, command: Command) {
        assert!(link.commands.try_push(command).is_ok());
    }

    /// The snapshot a render publishes goes with when that render's end is heard (#74).
    #[test]
    fn a_published_snapshot_carries_its_own_renders_until() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        assert_eq!(link.shared.read().until, u64::MAX);
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(counted("t", 200_000)),
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        let mut out = vec![0.0; 2 * 1_000];
        for block in 0..5 {
            let heard_at = 1_000_000_000 + block * 20_833_333;
            renderer.render(&mut out, heard_at);
            let applied = link.shared.read();
            let until = heard_at + 1_000 * 1_000_000_000 / 48_000;
            assert_eq!(applied.until, until);
            assert_eq!(applied.until, link.shared.map.heard_rendered_until());
            assert_eq!(applied.snapshot.position, (block as i64 + 1) * 1_000);
        }
    }

    /// The pause is told 3 ms late: where it was heard is still told with it, back at the start
    /// or not.
    #[test]
    fn a_pause_tells_where_the_line_ended() {
        for enabled in [false, true] {
            let (mut link, mut renderer) = Link::new(48_000, 2, 0);
            push(&mut link, Command::ReturnToStart { seq: 1, enabled });
            push(
                &mut link,
                Command::Load {
                    seq: 2,
                    track: Some(counted("t", 200_000)),
                },
            );
            push(&mut link, Command::Play { seq: 3 });
            let mut out = [0.0; 2 * BLOCK];
            for block in 0..5 {
                renderer.render(&mut out, block_heard(block));
            }
            let played = link.shared.map.read().generation;
            push(&mut link, Command::Pause { seq: 4 });
            let paused = block_heard(5) + 3_000_000;
            renderer.render(&mut out, paused);
            let ended = link.shared.map.end_of(played).unwrap();
            let end = 5 * BLOCK as i64;
            assert_eq!((ended.last.position, ended.last.at_nanos), (end, paused));
            let then = ended.then.unwrap();
            let stands = if enabled { 0 } else { end };
            assert_eq!((then.position, then.playing), (stands, false));
            assert_eq!(link.shared.map.read(), then);
        }
    }

    /// Told after the device stood 200 ms: what was not rendered then was never heard.
    #[test]
    fn a_seek_or_a_load_tells_where_the_line_ended() {
        let load = |seq| Command::Load {
            seq,
            track: Some(counted("t", 200_000)),
        };
        let position = 100_000;
        for command in [Command::Seek { seq: 3, position }, load(3)] {
            let (mut link, mut renderer) = Link::new(48_000, 2, 0);
            push(&mut link, load(1));
            push(&mut link, Command::Play { seq: 2 });
            let mut out = [0.0; 2 * BLOCK];
            renderer.render(&mut out, block_heard(0));
            let played = link.shared.map.read().generation;
            push(&mut link, command);
            let told = block_heard(1) + 200_000_000;
            renderer.render(&mut out, told);
            let ended = link.shared.map.end_of(played).unwrap();
            let last = ended.last;
            assert_eq!(
                (last.position, last.at_nanos, last.loads),
                (BLOCK as i64, told, 1)
            );
            assert_eq!(link.shared.map.read(), ended.then.unwrap());
        }
    }

    /// Each block jumps back once in its middle: told rendered to its end, the map must already
    /// hold that jump, never only the anchor the block began with (#67).
    #[test]
    fn a_block_told_rendered_has_its_loop_jump_on_the_map() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let track = Some(counted("t", 200_000));
        push(&mut link, Command::Load { seq: 1, track });
        // The shortest loop, one frame at 25 fps, rendered a loop's length at a time.
        let frames = 1_920;
        push(
            &mut link,
            Command::Seek {
                seq: 2,
                position: frames / 2,
            },
        );
        let span = Some((0, frames));
        push(&mut link, Command::Loop { loads: 1, span });
        push(&mut link, Command::Play { seq: 3 });
        let block_nanos = frames as u64 * 1_000_000_000 / 48_000;
        let heard = |block: u64| 1_000_000_000 + block * block_nanos;
        let done = AtomicBool::new(false);
        let stale = std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut out = vec![0.0; 2 * frames as usize];
                for block in 0..20_000 {
                    if done.load(Ordering::Relaxed) {
                        break;
                    }
                    renderer.render(&mut out, heard(block));
                }
                done.store(true, Ordering::Relaxed);
            });
            let (mut stale, mut reads, mut last) = (None, 0, 0);
            while !done.load(Ordering::Relaxed) {
                let (anchor, until) = link.shared.map.read_with_rendered_until();
                if until == u64::MAX || until <= heard(8) {
                    continue;
                }
                // Blocks read while the render runs: spun only between them, it reads none mid-way.
                reads += u64::from(until != last);
                last = until;
                // Past the first blocks, an anchor a whole block behind its until is a block's
                // start whose jump is not on the map yet.
                if until.saturating_sub(anchor.at_nanos) >= block_nanos {
                    stale = Some((anchor, until));
                    done.store(true, Ordering::Relaxed);
                }
            }
            (stale, reads)
        });
        let (stale, reads) = stale;
        assert_eq!(stale, None, "told rendered before its jump was on the map");
        if reads < 1_000 {
            let test = thread::current().name().unwrap_or("?").to_string();
            let _ = writeln!(
                std::io::stderr(),
                "{test} not checked: the reader barely ran ({reads} blocks read)"
            );
        }
    }

    #[test]
    fn a_switch_inside_a_block_is_on_the_map_from_its_first_frame() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let track = Some(counted("a", 20 * BLOCK + 100));
        push(&mut link, Command::Load { seq: 1, track });
        let track = Some(counted("b", 200_000));
        let end = EndAction::PlayNext;
        let coming = false;
        push(&mut link, Command::Next { track, end, coming });
        push(&mut link, Command::Play { seq: 2 });
        let seen = wire_and_map(&mut renderer, &link.shared, 0..21);
        // As a switch on a block's edge: the next track's generation is the one begun last.
        let switch = link.shared.map.read();
        let asked = link.shared.map.asked().map(|asked| asked.generation);
        assert_eq!((switch.loads, asked), (2, Some(switch.generation)));
        let mut seen = seen;
        seen.extend(wire_and_map(&mut renderer, &link.shared, 21..60));
        assert_on_the_wire(&seen);
    }

    #[test]
    fn a_coming_next_run_on_into_inside_a_block_is_on_the_map_from_its_first_frame() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let track = Some(counted("a", 20 * BLOCK + 100));
        push(&mut link, Command::Load { seq: 1, track });
        let counted = counted("b", 200_000);
        let silent = LoadedTrack {
            id: counted.id.clone(),
            media: None,
            frames: counted.frames,
            pre_roll: counted.pre_roll,
            rate: counted.rate,
            offset_frames: counted.offset_frames,
            aux: [None, None],
            mix: counted.mix,
        };
        let track = Some(Arc::new(silent));
        let end = EndAction::PlayNext;
        push(
            &mut link,
            Command::Next {
                track,
                end,
                coming: true,
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        let mut out = [0.0; 2 * BLOCK];
        for block in 0..=20 {
            renderer.render(&mut out, block_heard(block));
        }
        let at = block_heard(20) + 150 * 1_000_000_000 / 48_000;
        let anchor = link.shared.map.read_at(at);
        let position =
            anchor.position + ((at - anchor.at_nanos) as f64 * 48_000.0 / 1e9).round() as i64;
        assert_eq!((anchor.loads, anchor.playing), (2, true), "{anchor:?}");
        assert!((position - 50).abs() <= 1, "{position}: {anchor:?}");
    }

    /// A new core that renders silence up to block `lands`, then runs on, told in a
    /// `SeekHeard` that `position` is heard at `meant`.
    fn landing(
        delay_nanos: u64,
        position: i64,
        meant: u64,
        lands: u64,
        set: impl FnOnce(&mut Link),
    ) -> (Link, Renderer) {
        landing_from(delay_nanos, Some(position), position, meant, lands, set)
    }

    /// As `landing`, on a line that `came` from there as it began to run on.
    fn landing_from(
        delay_nanos: u64,
        came: Option<i64>,
        position: i64,
        meant: u64,
        lands: u64,
        set: impl FnOnce(&mut Link),
    ) -> (Link, Renderer) {
        let (mut link, mut renderer) = Link::new(48_000, 2, delay_nanos);
        let track = Some(counted("t", 200_000));
        push(&mut link, Command::Load { seq: 1, track });
        set(&mut link);
        wire_and_map(&mut renderer, &link.shared, 0..lands);
        let heard_at = meant;
        push(
            &mut link,
            Command::SeekHeard {
                seq: 1,
                position,
                heard_at,
                came,
                stood: false,
            },
        );
        push(&mut link, Command::RunOn { seq: 1 });
        (link, renderer)
    }

    /// Where the map says block `block` is heard from, once rendered.
    fn landed_at(link: &Link, renderer: &mut Renderer, block: u64) -> i64 {
        renderer.render(&mut [0.0; 2 * BLOCK], block_heard(block));
        let anchor = link.shared.map.read();
        assert!(anchor.playing);
        anchor.position
    }

    #[test]
    fn a_seek_heard_runs_on_by_as_long_as_it_lands_off() {
        let block = BLOCK as i64;
        let a_little = 3_000_000;
        for (meant, lands, on) in [
            (block_heard(10), 10, 0),
            (block_heard(10), 11, block),
            (block_heard(10), 13, 3 * block),
            (block_heard(12), 11, -block),
            (block_heard(10) + a_little, 10, -144),
            (block_heard(10) - a_little, 10, 144),
        ] {
            let (link, mut renderer) = landing(0, 50_000, meant, lands, |_| {});
            let seen = wire_and_map(&mut renderer, &link.shared, lands..lands + 40);
            assert_eq!(
                seen[0].1,
                Some(50_000 + on),
                "meant {meant}, landed on {lands}"
            );
            assert_on_the_wire(&seen);
        }
    }

    #[test]
    fn a_seek_heard_begins_its_ltc_at_a_frame_edge_where_it_lands() {
        let ltc_on_the_right = |link: &mut Link| {
            let mut routes = [crate::route::ChannelSource::Mute; crate::route::MAX_CHANNELS];
            routes[1] = crate::route::ChannelSource::Ltc;
            push(link, Command::Routing(routes));
        };
        // An edge between where it was sent and where it lands: 25 fps is 1920 samples.
        let (sent, edge) = (51_600, 53_760);
        let (link, mut renderer) = landing(0, sent, block_heard(10), 11, ltc_on_the_right);
        let mut out = [0.0; 2 * BLOCK];
        let mut ltc = Vec::new();
        for block in 11..17 {
            renderer.render(&mut out, block_heard(block));
            ltc.extend(out.chunks(2).map(|frame| frame[1]));
        }
        let first = ltc.iter().position(|&sample| sample != 0.0);
        assert_eq!(first, Some((edge - sent - BLOCK as i64) as usize));
        drop(link);
    }

    /// A chase's seek and play on a core that stands, sent together, landed three blocks late.
    fn seek_heard_then_play(play_seq: u64) -> i64 {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let track = Some(counted("t", 200_000));
        push(&mut link, Command::Load { seq: 1, track });
        wire_and_map(&mut renderer, &link.shared, 0..13);
        push(
            &mut link,
            Command::SeekHeard {
                seq: 2,
                position: 50_000,
                heard_at: block_heard(10),
                came: Some(50_000),
                stood: false,
            },
        );
        push(&mut link, Command::Play { seq: play_seq });
        landed_at(&link, &mut renderer, 13)
    }

    #[test]
    fn a_seek_heard_is_landed_by_the_play_sent_with_it() {
        assert_eq!(seek_heard_then_play(2), 50_000 + 3 * BLOCK as i64);
    }

    #[test]
    fn a_later_play_drops_a_seek_heard() {
        assert_eq!(seek_heard_then_play(3), 50_000);
    }

    #[test]
    fn a_seek_heard_counts_the_output_delay_in_when_its_block_is_heard() {
        let delay = 20_000_000;
        let meant = block_heard(10) + delay;
        let (link, mut renderer) = landing(delay, 50_000, meant, 11, |_| {});
        assert_eq!(landed_at(&link, &mut renderer, 11), 50_000 + BLOCK as i64);
    }

    #[test]
    fn a_plain_seek_on_a_run_on_lands_where_it_was_sent() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let track = Some(counted("t", 200_000));
        push(&mut link, Command::Load { seq: 1, track });
        wire_and_map(&mut renderer, &link.shared, 0..13);
        let position = 50_000;
        push(&mut link, Command::Seek { seq: 1, position });
        push(&mut link, Command::RunOn { seq: 1 });
        assert_eq!(landed_at(&link, &mut renderer, 13), 50_000);
    }

    #[test]
    fn a_seek_heard_is_landed_by_the_run_on_it_waits_for() {
        let block = BLOCK as i64;
        // The run on comes a block later, in the next callback.
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let track = Some(counted("t", 200_000));
        push(&mut link, Command::Load { seq: 1, track });
        wire_and_map(&mut renderer, &link.shared, 0..11);
        let (position, heard_at) = (50_000, block_heard(10));
        let seek = |position| Command::SeekHeard {
            seq: 1,
            position,
            heard_at,
            came: Some(position),
            stood: false,
        };
        push(&mut link, seek(position));
        wire_and_map(&mut renderer, &link.shared, 11..12);
        assert_eq!(renderer.core.snapshot().position, 50_000);
        push(&mut link, Command::RunOn { seq: 1 });
        assert_eq!(landed_at(&link, &mut renderer, 12), 50_000 + 2 * block);
        // Held, it moves nothing; another command for the transport after it is no run on.
        for (then, from) in [
            (Command::Play { seq: 2 }, 50_000),
            (Command::Pause { seq: 2 }, 50_000),
            (
                Command::Seek {
                    seq: 2,
                    position: 70_000,
                },
                70_000,
            ),
        ] {
            let (mut link, mut renderer) = Link::new(48_000, 2, 0);
            let track = Some(counted("t", 200_000));
            push(&mut link, Command::Load { seq: 1, track });
            push(&mut link, seek(position));
            wire_and_map(&mut renderer, &link.shared, 0..13);
            let snapshot = renderer.core.snapshot();
            assert_eq!(
                (snapshot.status, snapshot.position),
                (Status::Stopped, 50_000)
            );
            push(&mut link, then);
            push(&mut link, Command::RunOn { seq: 3 });
            assert_eq!(landed_at(&link, &mut renderer, 13), from);
        }
    }

    #[test]
    fn a_seek_heard_runs_on_round_the_loop_as_playing_does() {
        let (a, b) = (40_000, 50_200);
        let looped = |link: &mut Link| {
            let span = Some((a, b));
            push(link, Command::Loop { loads: 1, span });
        };
        let block = BLOCK as i64;
        for (position, meant, lands, from) in [
            (b - 200, 10, 11, a + block - 200),
            (a + 100, 12, 11, b - block + 100),
            // Behind B the loop does not hold it.
            (60_000, 10, 11, 60_000 + block),
            (a - 100, 10, 11, a - 100 + block),
        ] {
            let (link, mut renderer) = landing(0, position, block_heard(meant), lands, looped);
            let seen = wire_and_map(&mut renderer, &link.shared, lands..lands + 60);
            assert_eq!(seen[0].1, Some(from), "from {position}");
            assert_eq!(renderer.core.snapshot().loop_span, Some((a, b)));
            assert_on_the_wire(&seen);
        }
    }

    #[test]
    fn a_seek_heard_back_past_a_goes_round_only_on_a_line_that_came_from_in_the_loop() {
        let (a, b) = (40_000, 50_200);
        let looped = |link: &mut Link| {
            let span = Some((a, b));
            push(link, Command::Loop { loads: 1, span });
        };
        let block = BLOCK as i64;
        // Landed a block early, just past A: it came on from before A, round from B, or a
        // line with no past began there.
        for (came, from) in [
            (Some(a - 3_000), a - block + 100),
            (Some(b - 300), b - block + 100),
            (None, a - block + 100),
        ] {
            let (link, mut renderer) = landing_from(0, came, a + 100, block_heard(12), 11, looped);
            let seen = wire_and_map(&mut renderer, &link.shared, 11..71);
            assert_eq!(seen[0].1, Some(from), "came from {came:?}");
            assert_on_the_wire(&seen);
        }
    }

    #[test]
    fn a_seek_heard_past_the_end_ends_the_track_as_playing_does() {
        let near = 200_000 - 100;
        let (link, mut renderer) = landing(0, near, block_heard(10), 11, |_| {});
        let mut out = [0.0; 2 * BLOCK];
        renderer.render(&mut out, block_heard(11));
        assert!(out.iter().all(|&sample| sample == 0.0), "the end was heard");
        let snapshot = renderer.core.snapshot();
        assert_eq!(
            (snapshot.status, snapshot.position),
            (Status::Stopped, 200_000)
        );
        drop(link);
        let next = |link: &mut Link| {
            let track = Some(counted("u", 200_000));
            let end = EndAction::PlayNext;
            push(
                link,
                Command::Next {
                    track,
                    end,
                    coming: false,
                },
            );
        };
        let (_link, mut renderer) = landing(0, near, block_heard(10), 11, next);
        renderer.render(&mut [0.0; 2 * BLOCK], block_heard(11));
        let snapshot = renderer.core.snapshot();
        assert_eq!((snapshot.status, snapshot.advances), (Status::Playing, 1));
        // Heard a block late from 100 short of the end: as far into the next track, then a block.
        assert_eq!(
            snapshot.position,
            near + 2 * BLOCK as i64 - 200_000,
            "the next track was heard on by as much"
        );
    }

    #[test]
    fn a_seek_heard_past_the_end_is_told_on_the_next_track() {
        let next = |link: &mut Link| {
            let track = Some(counted("u", 200_000));
            let end = EndAction::PlayNext;
            push(
                link,
                Command::Next {
                    track,
                    end,
                    coming: false,
                },
            );
        };
        let (mut link, mut renderer) = landing(0, 200_000 - 100, block_heard(10), 11, next);
        while link.changes.try_pop().is_some() {}
        renderer.render(&mut [0.0; 2 * BLOCK], block_heard(11));
        let mut told = None;
        while let Some(change) = link.changes.try_pop() {
            told = Some(change.loads);
        }
        assert_eq!(told, Some(2), "the switch was not queued as a change");
        assert_eq!(
            link.shared.read().loads,
            2,
            "the control side reads the first track"
        );
        assert_eq!(link.shared.map.read().loads, 2, "heard on the first track");
    }

    #[test]
    fn heard_times_hold_across_a_delay_changed_while_stopped() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(counted("t", 400_000)),
            },
        );
        let mut seen = Vec::new();
        let mut block = 0;
        for (seq, delay) in [(2, 0), (4, 2_880), (6, 960)] {
            push(&mut link, Command::OutputDelay { frames: delay });
            push(&mut link, Command::Play { seq });
            seen.extend(wire_and_map(&mut renderer, &link.shared, block..block + 60));
            push(&mut link, Command::Pause { seq: seq + 1 });
            seen.extend(wire_and_map(
                &mut renderer,
                &link.shared,
                block + 60..block + 80,
            ));
            assert!(renderer.core.snapshot().drained);
            block += 80;
        }
        assert_eq!(renderer.core.snapshot().output_delay, 960);
        assert_on_the_wire(&seen);
    }

    #[test]
    fn slot_1_is_bit_identical_with_or_without_a_slot_falling_behind() {
        let run = |with_taps: bool| {
            let (mut link, mut renderer) = Link::new(48_000, 2, 0);
            let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
            push(&mut link, Command::OutputDelay { frames: 4_800 });
            push(
                &mut link,
                Command::Load {
                    seq: 1,
                    track: Some(counted("t", 400_000)),
                },
            );
            push(&mut link, Command::Play { seq: 2 });
            // Never read: their rings fill and drop.
            let mut followers = Vec::new();
            let mut out = vec![0.0; 2 * BLOCK];
            let mut heard = Vec::new();
            for block in 0..400u64 {
                if with_taps && [10, 50, 51, 200].contains(&block) {
                    let (tap, follower) = follow(FollowConfig {
                        source_rate: 48_000,
                        own_rate: 44_100,
                        max_block: 512,
                        ring_frames: 4_096,
                        delay_nanos: 0,
                    });
                    followers.push(follower);
                    let slot = usize::from(block == 51);
                    push(
                        &mut link,
                        Command::Tap {
                            slot,
                            tap: Some(Box::new(tap)),
                        },
                    );
                }
                if with_taps && block == 300 {
                    push(&mut link, Command::Tap { slot: 0, tap: None });
                }
                if block == 150 {
                    push(
                        &mut link,
                        Command::Seek {
                            seq: 3,
                            position: 100_000,
                        },
                    );
                }
                renderer.render(&mut out, block_heard(block));
                let anchor = link.shared.map.read();
                heard.push((out.clone(), anchor));
                while link.tap_returns.try_pop().is_some() {}
            }
            heard
        };
        let (plain, tapped) = (run(false), run(true));
        assert!(plain == tapped, "a tap nobody reads changed slot 1");
    }

    fn small_tap() -> Box<FollowTap> {
        let (tap, _) = follow(FollowConfig {
            source_rate: 48_000,
            own_rate: 48_000,
            max_block: 512,
            ring_frames: 1 << 10,
            delay_nanos: 0,
        });
        Box::new(tap)
    }

    #[test]
    fn two_taps_for_one_slot_in_one_callback_both_come_back() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        for tap in [Some(small_tap()), Some(small_tap()), None] {
            assert!(link
                .commands
                .try_push(Command::Tap { slot: 0, tap })
                .is_ok());
        }
        renderer.render(&mut [0.0; 512], 0);
        assert_eq!(std::iter::from_fn(|| link.tap_returns.try_pop()).count(), 2);
        assert_eq!(link.shared.tap_overflows.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_tap_for_no_slot_comes_back() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let tap = Some(small_tap());
        let slot = MAX_TAPS;
        assert!(link.commands.try_push(Command::Tap { slot, tap }).is_ok());
        let rendered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            renderer.render(&mut [0.0; 512], 0)
        }));
        // Debug builds stop at the assertion; the tap still is not freed there.
        assert_eq!(rendered.is_err(), cfg!(debug_assertions));
        assert_eq!(std::iter::from_fn(|| link.tap_returns.try_pop()).count(), 1);
    }

    #[test]
    fn taps_wait_for_room_in_their_return_queue() {
        let tap = || Command::Tap {
            slot: 0,
            tap: Some(small_tap()),
        };
        assert!(has_room(&tap(), 0, TAP_RETURNS - 1));
        assert!(!has_room(&tap(), 0, TAP_RETURNS));
        let none = Command::Tap { slot: 0, tap: None };
        assert!(has_room(&none, 0, TAP_RETURNS));
        assert!(has_room(&Command::Halt, RETURN_QUEUE, TAP_RETURNS));
    }

    #[test]
    fn an_empty_callback_keeps_the_latency_and_a_guess_is_told_apart() {
        let health = Health::default();
        assert_eq!(health.latency(), None);
        health.note_latency(12_000_000, 480);
        health.note_latency(0, 0);
        assert_eq!(health.latency(), Some((12_000_000, 480)));
        assert!(health.latency_reported());
        health.note_guessed_latency(10_000_000, 480);
        assert_eq!(health.latency(), Some((10_000_000, 480)));
        assert!(!health.latency_reported());
    }

    #[test]
    fn a_new_core_is_built_with_the_delay() {
        for (rate, frames) in [(44_100, 13_230), (48_000, 14_400), (96_000, 28_800)] {
            let (link, _renderer) = Link::new(rate, 2, 300_000_000);
            let applied = link.shared.read().snapshot;
            assert_eq!(applied.output_delay, frames, "at {rate} Hz");
            assert!(applied.drained);
        }
    }

    #[test]
    fn a_loop_sent_for_the_track_before_a_switch_is_dropped() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let mut out = vec![0.0; 2 * 512];
        let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(music("x", 4_800)),
            },
        );
        push(
            &mut link,
            Command::Next {
                track: Some(music("y", 48_000)),
                end: EndAction::PlayNext,
                coming: false,
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        while renderer.core.snapshot().advances == 0 {
            renderer.render(&mut out, 0);
        }
        // Track x was number 1, y is number 2.
        let span = Some((9_600, 19_200));
        push(&mut link, Command::Loop { loads: 1, span });
        renderer.render(&mut out, 0);
        assert_eq!(renderer.core.snapshot().loop_span, None);
        push(&mut link, Command::Loop { loads: 2, span });
        renderer.render(&mut out, 0);
        assert_eq!(renderer.core.snapshot().loop_span, span);
    }

    #[test]
    fn a_slot_that_failed_to_load_says_why() {
        for (error, reason) in [
            (
                MediaError::Unsupported("no audio track".into()),
                AuxFailure::NoAudio,
            ),
            (MediaError::NoAudio, AuxFailure::NoAudio),
            (MediaError::Io("gone".into()), AuxFailure::Unreadable),
            (MediaError::Decode("bad frame".into()), AuxFailure::Damaged),
            (MediaError::CacheDiskFull, AuxFailure::DiskFull),
            (
                MediaError::TooLong {
                    limit_seconds: 14_400,
                },
                AuxFailure::TooLong,
            ),
            (
                MediaError::NoLength {
                    limit_seconds: 5_400,
                },
                AuxFailure::TooLong,
            ),
            (
                MediaError::Cache(CacheFault::Write, "there is no cache folder".into()),
                AuxFailure::Unreadable,
            ),
        ] {
            assert_eq!(aux_failure(&error), reason, "{error:?}");
        }
    }

    #[test]
    fn a_media_problem_names_its_reason_and_keeps_the_words() {
        let problem = |error: MediaError| {
            let made = MediaProblem::from(&error);
            assert_eq!(made.message, error.to_string(), "{error:?}");
            (made.reason, made.limit_seconds)
        };
        use MediaReason::*;
        assert_eq!(problem(MediaError::CacheDiskFull), (Some(DiskFull), None));
        assert_eq!(problem(MediaError::NoAudio), (Some(NoAudio), None));
        assert_eq!(
            problem(MediaError::TooLong {
                limit_seconds: 14_400
            }),
            (Some(TooLong), Some(14_400))
        );
        assert_eq!(
            problem(MediaError::NoLength {
                limit_seconds: 5_400
            }),
            (Some(NoLength), Some(5_400))
        );
        for (fault, reason) in [
            (CacheFault::Read, CacheRead),
            (CacheFault::TooLarge, CacheTooLarge),
            (CacheFault::Write, CacheWrite),
        ] {
            assert_eq!(
                problem(MediaError::Cache(fault, "why".into())),
                (Some(reason), None)
            );
        }
        for other in [
            MediaError::Io("gone".into()),
            MediaError::Unsupported("no audio track".into()),
            MediaError::Decode("bad frame".into()),
            MediaError::Cancelled,
        ] {
            assert_eq!(problem(other), (None, None));
        }
        assert_eq!(
            MediaProblem::plain("the track has no sample rate"),
            MediaProblem {
                message: "the track has no sample rate".into(),
                reason: None,
                limit_seconds: None,
            }
        );
    }

    #[test]
    fn a_slot_mix_sent_for_the_track_before_a_switch_is_dropped() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let mut out = vec![0.0; 2 * 512];
        let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(music("x", 4_800)),
            },
        );
        push(
            &mut link,
            Command::Next {
                track: Some(music("y", 48_000)),
                end: EndAction::PlayNext,
                coming: false,
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        while renderer.core.snapshot().advances == 0 {
            renderer.render(&mut out, 0);
        }
        renderer.render(&mut out, 0);
        let silent = [
            SlotMix {
                gain_db: -60.0,
                ..SlotMix::default()
            },
            SlotMix::default(),
            SlotMix::default(),
        ];
        push(
            &mut link,
            Command::SlotMix {
                loads: 1,
                mix: silent,
            },
        );
        renderer.render(&mut out, 0);
        assert!(out.iter().all(|&v| v == 0.1), "{:?}", &out[..8]);
        push(
            &mut link,
            Command::SlotMix {
                loads: 2,
                mix: silent,
            },
        );
        renderer.render(&mut out, 0);
        assert_eq!(out[out.len() - 1], 0.0);
    }

    #[test]
    fn b_goes_with_the_anchors_only_while_it_is_ahead() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let mut out = vec![0.0; 2 * 4_800];
        let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(music("x", 480_000)),
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        renderer.render(&mut out, 1_000);
        let ahead = Some((96_000, 192_000));
        push(
            &mut link,
            Command::Loop {
                loads: 1,
                span: ahead,
            },
        );
        renderer.render(&mut out, 2_000);
        assert_eq!(renderer.shared.map.in_effect(2_000).loop_end, Some(192_000));
        // Behind the playhead, at 9 600: it plays on, and B holds nothing back.
        let behind = Some((0, 4_800));
        push(
            &mut link,
            Command::Loop {
                loads: 1,
                span: behind,
            },
        );
        renderer.render(&mut out, 3_000);
        assert_eq!(renderer.core.snapshot().loop_span, behind);
        assert_eq!(renderer.shared.map.in_effect(3_000).loop_end, None);
    }

    #[test]
    fn a_stop_at_the_end_past_a_loop_behind_it_holds_no_b() {
        let (mut link, mut renderer) = Link::new(48_000, 2, 0);
        let mut out = vec![0.0; 2 * 4_800];
        let push = |link: &mut Link, command| assert!(link.commands.try_push(command).is_ok());
        push(
            &mut link,
            Command::Load {
                seq: 1,
                track: Some(music("x", 7_200)),
            },
        );
        push(&mut link, Command::Play { seq: 2 });
        renderer.render(&mut out, 0);
        let behind = Some((0, 2_400));
        push(
            &mut link,
            Command::Loop {
                loads: 1,
                span: behind,
            },
        );
        renderer.render(&mut out, 100_000_000);
        assert_eq!(renderer.core.snapshot().status, Status::Stopped);
        let stop = renderer.shared.map.in_effect(200_000_000);
        assert!(!stop.anchor.playing, "{stop:?}");
        assert_eq!(stop.loop_end, None);
    }

    #[test]
    fn the_system_clock_is_read_again_at_each_report() {
        let start = UNIX_EPOCH + Duration::from_secs(1_000);
        let elapsed = Duration::from_secs(5);
        let before = unix_ms_at(5e9, elapsed, start + elapsed).unwrap();
        assert_eq!(before, 1_005_000.0);
        // Ten seconds of sleep: the system clock moved on, the monotonic one did not.
        let after = unix_ms_at(5e9, elapsed, start + elapsed + Duration::from_secs(10)).unwrap();
        assert_eq!(after, 1_015_000.0);
    }

    #[test]
    fn a_system_clock_before_1970_gives_no_time() {
        let before_1970 = UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(unix_ms_at(0.0, Duration::ZERO, before_1970), None);
    }

    fn mtc(enabled: bool, port: Option<&str>, offset_frames: i32) -> MtcConfig {
        MtcConfig {
            enabled,
            port: port.map(str::to_string),
            offset_frames,
        }
    }

    #[test]
    fn saving_the_same_mtc_settings_changes_nothing() {
        let old = mtc(true, Some("loopMIDI"), 4);
        let same = mtc(true, Some("loopMIDI"), 4);
        assert_eq!(mtc_change(true, Some(&old), &same), Change::Nothing);
    }

    #[test]
    fn a_new_mtc_offset_feeds_the_sender_again_on_the_same_port() {
        let old = mtc(true, None, 0);
        assert_eq!(
            mtc_change(true, Some(&old), &mtc(true, None, 25)),
            Change::Refeed
        );
    }

    #[test]
    fn a_failed_port_another_port_or_off_opens_again() {
        let old = mtc(true, None, 0);
        let reopen = |running, old: Option<&MtcConfig>, new: MtcConfig| {
            assert_eq!(mtc_change(running, old, &new), Change::Reopen, "{new:?}");
        };
        reopen(false, Some(&old), mtc(true, None, 0));
        reopen(true, Some(&old), mtc(true, Some("loopMIDI"), 0));
        reopen(true, Some(&old), mtc(false, None, 0));
        reopen(true, None, mtc(true, None, 0));
    }

    #[test]
    fn the_bottom_of_the_volume_slider_is_silence() {
        let levels = |volume_db| Levels {
            volume_db,
            ltc_level_db: -18.0,
            ltc_muted: false,
        };
        assert_eq!(gains(levels(-60.0)).0, 0.0);
        assert!(gains(levels(-59.0)).0 > 0.0);
        assert_eq!(gains(levels(0.0)).0, 1.0);
    }

    #[test]
    fn art_net_reopens_only_for_a_new_interface_or_target() {
        use crate::outputs::artnet::ArtnetTarget;
        use std::net::Ipv4Addr;
        let old = ArtnetConfig {
            enabled: true,
            interface: Some("en0".into()),
            target: ArtnetTarget::Broadcast,
            offset_frames: 0,
        };
        assert_eq!(artnet_change(true, Some(&old), &old), Change::Nothing);
        let later = ArtnetConfig {
            offset_frames: 3,
            ..old.clone()
        };
        assert_eq!(artnet_change(true, Some(&old), &later), Change::Refeed);
        let unicast = ArtnetConfig {
            target: ArtnetTarget::Unicast(Ipv4Addr::new(10, 0, 0, 5)),
            ..old.clone()
        };
        assert_eq!(artnet_change(true, Some(&old), &unicast), Change::Reopen);
        let other = ArtnetConfig {
            interface: None,
            ..old.clone()
        };
        assert_eq!(artnet_change(true, Some(&old), &other), Change::Reopen);
    }

    fn quiet_until_gone(watchdog: &mut Watchdog, from: Instant, step: Duration) -> Duration {
        let mut at = from;
        while !watchdog.check(5, at) {
            at += step;
            assert!(at - from < Duration::from_secs(60));
        }
        at - from
    }

    fn reports_on(tick: Duration, ticks: u32) -> u32 {
        let start = Instant::now();
        let mut due = start;
        let mut reports = 0;
        for k in 0..=ticks {
            let now = start + tick * k;
            if now >= due {
                due = next_report(due, now);
                reports += 1;
            }
        }
        reports
    }

    #[test]
    fn an_applied_delay_builds_the_same_delay_again() {
        for rate in [44_100, 48_000, 96_000] {
            for frames in 0..10_000 {
                assert_eq!(
                    delay_frames(frames_nanos(frames, rate), rate),
                    frames,
                    "{rate}"
                );
            }
        }
    }

    #[test]
    fn playing_reports_keep_50_ms_of_real_time_on_late_ticks() {
        for tick_ms in [10, 13, 29, 43] {
            let ticks = 10_000 / tick_ms;
            let expected = ticks * tick_ms / 50 + 1;
            let reports = reports_on(Duration::from_millis(u64::from(tick_ms)), ticks);
            assert!(
                reports.abs_diff(expected) <= 1,
                "{tick_ms} ms ticks: {reports} reports, expected {expected}"
            );
        }
    }

    /// Ticks of 10 ms while playing, each with this least lead in ms, no hole, no restart.
    fn ticks(link: &mut MusicLink, from: Instant, leads: &[f64]) -> Option<Duration> {
        for (n, lead) in leads.iter().enumerate() {
            let now = from + Duration::from_millis(10 * n as u64);
            link.playing_tick(now, Some(lead * 1e6), false, 0, true, true);
            if link.phase == MusicPhase::Behind {
                return Some(now - from);
            }
        }
        None
    }

    #[test]
    fn restarts_while_joining_do_not_count_once_in() {
        let from = Instant::now();
        let joining = MusicPhase::Joining {
            since: from,
            good_since: None,
        };
        let mut link = MusicLink::new(Arc::default(), Arc::default(), joining);
        let at = |ms: u64| from + Duration::from_millis(ms);
        let mut ms = 0;
        while link.phase != MusicPhase::In {
            let restarts = u64::from(ms == 900 || ms == 950);
            link.playing_tick(at(ms), Some(10e6), false, restarts, true, true);
            ms += 10;
        }
        assert!(ms < 1100, "joined after {ms} ms");
        link.playing_tick(at(ms), Some(10e6), false, 1, true, true);
        assert_eq!(link.phase, MusicPhase::In);
    }

    #[test]
    fn restarts_on_ticks_the_tap_dropped_frames_do_not_put_a_slot_behind() {
        let from = Instant::now();
        let at = |ms: u64| from + Duration::from_millis(ms);
        let ticks = |own_fault: bool| {
            let mut link = MusicLink::new(Arc::default(), Arc::default(), MusicPhase::In);
            for ms in (0..400).step_by(100) {
                link.playing_tick(at(ms), Some(10e6), true, 1, own_fault, true);
            }
            link.phase
        };
        // A full ring is slot 1's doing: what runs dry after it is not the slot's own fault.
        assert_eq!(ticks(false), MusicPhase::In);
        assert_eq!(ticks(true), MusicPhase::Behind);
    }

    #[test]
    fn a_ready_slot_goes_in_only_with_its_delay_planned_and_applied() {
        let now = Instant::now();
        let tick = |planned, delay_ready| {
            let mut link = MusicLink::new(Arc::default(), Arc::default(), MusicPhase::Ready);
            link.planned = planned;
            link.playing_tick(now, Some(10e6), false, 0, true, delay_ready);
            link.phase
        };
        assert_eq!(tick(true, true), MusicPhase::In);
        let joining = MusicPhase::Joining {
            since: now,
            good_since: None,
        };
        assert_eq!(
            tick(false, true),
            joining,
            "need found after the last quiet tick"
        );
        assert_eq!(tick(true, false), joining, "delay not applied yet");
    }

    #[test]
    fn a_delay_change_and_a_new_slot_1_device_in_one_tick_count_the_delay_once() {
        let ms = |ms: f64| ms * 1e6;
        let mut need = Some(KeptNeed {
            nanos: ms(50.0),
            music: Some("a".into()),
            latency_1: 10_000_000,
            delay_ms: 0,
        });
        // 20 ms later on its own, it has 20 ms more to spare: 30 ms, under the 40 reported.
        keep_need(
            &mut need,
            Some((ms(40.0), 10_000_000)),
            &Some("b".into()),
            20,
        );
        let kept = need.unwrap();
        assert!(
            (kept.nanos - ms(40.0)).abs() < 1.0,
            "{} ms",
            kept.nanos / 1e6
        );
        assert_eq!(kept.delay_ms, 20);
    }

    #[test]
    fn music_is_detached_only_once_its_fade_out_was_sent_and_heard() {
        let from = Instant::now();
        let mut link = MusicLink::new(Arc::default(), Arc::default(), MusicPhase::In);
        link.off_at = Some(from);
        let late = from + MUSIC_DETACH * 4;
        let block = Duration::from_millis(5);
        assert!(!link.detach_due(late, block), "the fade-out was never sent");
        link.muted(late);
        assert!(!link.detach_due(late + MUSIC_DETACH / 2, block));
        assert!(link.detach_due(late + MUSIC_DETACH + 2 * block, block));
        // A device that calls back every 100 ms has not rendered the fade yet.
        let block = Duration::from_millis(100);
        assert!(!link.detach_due(late + MUSIC_DETACH, block));
        assert!(!link.detach_due(late + MUSIC_DETACH + block, block));
        assert!(link.detach_due(late + MUSIC_DETACH + 2 * block, block));
    }

    #[test]
    fn a_joining_link_starts_muted() {
        let joining = MusicPhase::Joining {
            since: Instant::now(),
            good_since: None,
        };
        for (phase, on) in [
            (MusicPhase::Ready, true),
            (MusicPhase::In, true),
            (joining, false),
        ] {
            assert_eq!(MusicLink::new(Arc::default(), Arc::default(), phase).on, on);
        }
    }

    #[test]
    fn a_higher_delay_still_applied_leaves_room_for_the_planned_one() {
        assert!(delay_in_place(4_800, 4_800));
        assert!(
            delay_in_place(9_600, 4_800),
            "a lower delay waits for the drain"
        );
        assert!(!delay_in_place(2_400, 4_800));
    }

    #[test]
    fn only_a_dip_that_lasts_500_ms_sets_the_need_of_a_slot_behind() {
        let ms = |ms: f64| ms * 1e6;
        let applied = ms(60.0);
        let from = Instant::now();
        let needs = |leads: &dyn Fn(u64) -> f64| {
            let mut link = MusicLink::new(Arc::default(), Arc::default(), MusicPhase::Behind);
            (0..=60u64)
                .map(|n| {
                    let now = from + Duration::from_millis(10 * n);
                    (10 * n, link.behind_need(now, Some(leads(n)), true, applied))
                })
                .collect::<Vec<_>>()
        };
        // One bad reading as it went behind, then room: the room is what counts.
        for (at, need) in needs(&|n| if n == 0 { ms(-15.0) } else { ms(2.0) }) {
            if at < 500 {
                assert_eq!(need, None, "at {at} ms");
            } else {
                assert_eq!(need, Some(applied - ms(2.0)), "at {at} ms");
            }
        }
        for (at, need) in needs(&|_| ms(-15.0)) {
            let want = (at >= 500).then_some(applied + ms(15.0));
            assert_eq!(need, want, "at {at} ms");
        }
        // One reading and then none of its own fault is not a dip that lasts.
        let mut link = MusicLink::new(Arc::default(), Arc::default(), MusicPhase::Behind);
        assert_eq!(link.behind_need(from, Some(ms(-15.0)), true, applied), None);
        for n in 1..=100u64 {
            let now = from + Duration::from_millis(10 * n);
            let need = link.behind_need(now, Some(ms(-15.0)), false, applied);
            assert_eq!(need, None, "at {} ms", 10 * n);
        }
        // Nor two of its own fault with only the tap's drops between them.
        let now = from + Duration::from_millis(1_010);
        assert_eq!(link.behind_need(now, Some(ms(-15.0)), true, applied), None);
    }

    #[test]
    fn a_lead_under_3_ms_for_500_ms_puts_a_slot_behind() {
        let link = || MusicLink::new(Arc::default(), Arc::default(), MusicPhase::In);
        let from = Instant::now();
        let behind = ticks(&mut link(), from, &[2.0; 80]);
        assert_eq!(behind, Some(Duration::from_millis(500)));
        // One reading with room starts the 500 ms again.
        let mut leads = [2.0; 100];
        leads[30] = 4.0;
        let behind = ticks(&mut link(), from, &leads);
        assert_eq!(behind, Some(Duration::from_millis(810)));
        assert_eq!(ticks(&mut link(), from, &[3.0; 100]), None);
        // A dip of 150 ms, then room again.
        let mut dip = [4.0; 100];
        dip[10..25].fill(2.0);
        assert_eq!(ticks(&mut link(), from, &dip), None);
    }

    #[test]
    fn a_delay_changed_while_the_chase_holds_keeps_the_lead() {
        let ms = |ms: u64| ms * 1_000_000;
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} against {b}");
        close(shifted_lead(0.12, 0, ms(300)), 0.42);
        close(shifted_lead(0.42, ms(300), ms(60)), 0.18);
        close(shifted_lead(0.1, ms(500), 0), 0.0);
        close(shifted_lead(0.6, 0, ms(500)), MAX_CHASE_LEAD + 0.5);
    }

    #[test]
    fn a_stall_does_not_send_a_burst_of_reports() {
        let start = Instant::now();
        let woke = start + Duration::from_secs(1);
        assert_eq!(next_report(start, woke), woke + PLAYING_REPORT);
    }

    #[test]
    fn a_quiet_device_is_gone_after_two_seconds() {
        let start = Instant::now();
        let mut watchdog = Watchdog::new(start);
        assert!(!watchdog.check(5, start));
        let quiet = quiet_until_gone(&mut watchdog, start, CONTROL_TICK);
        assert!(quiet >= DEVICE_SILENCE && quiet < DEVICE_SILENCE + 2 * CONTROL_TICK);
    }

    #[test]
    fn a_stalled_control_thread_is_not_a_lost_device() {
        let start = Instant::now();
        let mut watchdog = Watchdog::new(start);
        assert!(!watchdog.check(5, start));
        let woke = start + Duration::from_secs(3);
        assert!(!watchdog.check(5, woke));
        let quiet = quiet_until_gone(&mut watchdog, woke, CONTROL_TICK);
        assert!(quiet >= DEVICE_SILENCE);
    }

    #[test]
    fn callbacks_moving_keep_the_device() {
        let start = Instant::now();
        let mut watchdog = Watchdog::new(start);
        for tick in 0..1_000u32 {
            assert!(!watchdog.check(u64::from(tick), start + CONTROL_TICK * tick));
        }
    }
}
