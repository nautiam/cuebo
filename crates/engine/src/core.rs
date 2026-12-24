//! The transport and what it sounds like: music and LTC, rendered from the sample counter.
//! Runs on the audio thread, so nothing in `apply` or `render` allocates, locks or frees.

use std::sync::Arc;

use timecode::ltc::{dbfs_to_amplitude, render_ltc, DEFAULT_LTC_LEVEL_DBFS};
use timecode::{frame_at_sample, sample_at_frame, FrameRate};

use crate::block_stream::BlockStream;
use crate::media::Media;
use crate::meter::Meter;
use crate::route::{default_routing, mix, ChannelSource, MAX_CHANNELS};
use crate::slot_follow::FollowTap;

/// A device buffer is rendered in blocks of at most this many frames.
const BLOCK_FRAMES: usize = 8192;

/// The music of a track: in memory, or read from disk around the playhead.
#[derive(Clone)]
pub enum Music {
    Memory(Arc<Media>),
    Stream(Arc<BlockStream>),
}

impl From<Media> for Music {
    fn from(media: Media) -> Music {
        Music::Memory(Arc::new(media))
    }
}

impl Music {
    fn run(&self, position: i64, len: usize) -> usize {
        match self {
            Music::Memory(_) => len,
            Music::Stream(stream) => stream.run(position, len),
        }
    }

    // False when a block is not loaded yet, which leaves silence.
    fn read(&self, position: i64, left: &mut [f32], right: &mut [f32]) -> bool {
        match self {
            Music::Memory(media) => {
                for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                    (*l, *r) = sample(media, position + i as i64);
                }
                true
            }
            Music::Stream(stream) => stream.read(position, left, right),
        }
    }
}

/// The volume of a slot, and for slots 2 and 3 where their music starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlotMix {
    /// At the track's `sample_rate`, positive starts later; the engine converts to its rate.
    pub offset_samples: i64,
    pub gain_db: f64,
    pub muted: bool,
}

impl SlotMix {
    /// Silent at the bottom of the slider, as the volume is. The main slot is never muted.
    fn amplitude(&self, main: bool) -> f32 {
        if (self.muted && !main) || self.gain_db.is_nan() || self.gain_db <= SILENT_DB {
            0.0
        } else {
            10f64.powf(self.gain_db.min(0.0) / 20.0) as f32
        }
    }
}

/// The bottom of a fader: the music volume and every slot are off at or below it.
pub(crate) const SILENT_DB: f64 = -60.0;

/// A slot's gain on its way to its target, a straight line over a ramp; and for slots 2 and
/// 3 where their music starts, changed in silence so that the jump is not heard.
#[derive(Clone, Copy, Debug)]
struct Level {
    gain: f32,
    target: f32,
    step: f32,
    offset: i64,
    /// A new offset waits for the gain to reach 0, then the gain comes back up.
    moving_to: Option<(i64, f32)>,
}

impl Level {
    fn at(mix: &SlotMix, main: bool) -> Level {
        let gain = mix.amplitude(main);
        Level {
            gain,
            target: gain,
            step: 0.0,
            offset: mix.offset_samples,
            moving_to: None,
        }
    }

    fn aim(&mut self, target: f32, ramp: usize) {
        self.target = target;
        self.step = (target - self.gain).abs() / ramp as f32;
    }

    fn set(&mut self, mix: &SlotMix, main: bool, ramp: usize, sounding: bool) {
        let target = mix.amplitude(main);
        if main || mix.offset_samples == self.offset {
            self.moving_to = None;
            self.aim(target, ramp);
        } else if !sounding || self.gain == 0.0 {
            self.moving_to = None;
            self.offset = mix.offset_samples;
            if sounding {
                self.aim(target, ramp);
            } else {
                (self.gain, self.target) = (target, target);
            }
        } else {
            self.moving_to = Some((mix.offset_samples, target));
            self.aim(0.0, ramp);
        }
    }

    fn silent(&self) -> bool {
        self.gain == 0.0 && self.target == 0.0 && self.moving_to.is_none()
    }

    /// The next sample is the first at a new offset.
    fn moves(&self) -> bool {
        self.gain == self.target && self.moving_to.is_some()
    }

    fn take_move(&mut self, ramp: usize) {
        if self.moves() {
            if let Some((offset, target)) = self.moving_to.take() {
                self.offset = offset;
                self.aim(target, ramp);
            }
        }
    }

    fn next(&mut self, ramp: usize) -> f32 {
        self.take_move(ramp);
        let gap = self.target - self.gain;
        self.gain = if gap.abs() <= self.step {
            self.target
        } else {
            self.gain + self.step.copysign(gap)
        };
        self.gain
    }
}

/// Slot 2 or 3 across a gap in its stream, as the main music has its own.
#[derive(Clone, Copy, Debug)]
struct AuxFade {
    faded_in: usize,
    fading_out: usize,
    heard: (f32, f32),
    /// Attached while playing: silent and untold until its first block is read, for this many
    /// samples at most, so a cache that never fills is still told.
    waiting: usize,
}

impl AuxFade {
    fn sounding(ramp: usize) -> AuxFade {
        AuxFade {
            faded_in: ramp,
            fading_out: 0,
            heard: (0.0, 0.0),
            waiting: 0,
        }
    }
}

/// A track ready to play; every position is in engine samples, 0 being the first of the music.
pub struct LoadedTrack {
    pub id: String,
    pub media: Option<Music>,
    pub frames: i64,
    pub pre_roll: i64,
    pub rate: FrameRate,
    pub offset_frames: u64,
    /// The music of slots 2 and 3, mixed into the main music.
    pub aux: [Option<Music>; 2],
    /// The main slot first; its offset and mute are not used. Offsets in engine samples.
    pub mix: [SlotMix; 3],
}

impl LoadedTrack {
    fn plays(&self) -> bool {
        self.media.is_some() && self.frames > 0
    }
}

/// What happens when the current track ends while a next one is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAction {
    Stop,
    PlayNext,
    Advance,
}

/// Tracks one command can hand back: a `Load` replaces the current track and the next.
pub type Replaced = [Option<Arc<LoadedTrack>>; 2];

/// The longest delay slot 1 takes on so that slots 2 and 3 can play its music in time.
pub const MAX_OUTPUT_DELAY_MS: u32 = 500;
/// One tap for each LTC slot.
pub const MAX_TAPS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Stopped,
    Playing,
    Paused,
}

pub enum Command {
    Load {
        seq: u64,
        track: Option<Arc<LoadedTrack>>,
    },
    Play {
        seq: u64,
    },
    /// A Play that also runs a track whose music has not come yet: Attach brings it in.
    RunOn {
        seq: u64,
    },
    Pause {
        seq: u64,
    },
    /// A new core takes over a transport told paused: its Load stopped it, it stands paused.
    Hold {
        seq: u64,
    },
    Seek {
        seq: u64,
        position: i64,
    },
    /// A Seek for a core that takes over a running line: `position` is meant to be heard at
    /// `heard_at`, in nanoseconds from the engine's epoch. See `Core::land_seek`.
    SeekHeard {
        seq: u64,
        position: i64,
        heard_at: u64,
        /// Where the line was as it began to run on, `None` for one with no past: see
        /// `round_back`.
        came: Option<i64>,
        /// A Seek, or a Play off a line that stood: heard early, it keeps where it is rather than
        /// stepping back.
        stood: bool,
    },
    ReturnToStart {
        seq: u64,
        enabled: bool,
    },
    /// The track to go on to at the end; a `Load` clears it. Its media may still be decoding.
    Next {
        track: Option<Arc<LoadedTrack>>,
        end: EndAction,
        /// Its music comes later: at the end it runs on into the track, the music joins there.
        coming: bool,
    },
    /// New timing for the current track, same music: LTC follows from the next frame edge and
    /// the music goes on. Handed back unused when another track is current.
    /// `plays_on`: no pause was sent since it was told to play, so a later end plays on from the
    /// old one.
    Retime {
        track: Arc<LoadedTrack>,
        plays_on: bool,
    },
    Routing([ChannelSource; MAX_CHANNELS]),
    Gains {
        music: f32,
        ltc: f32,
    },
    /// A pause the engine decides on itself (the device went away); `seq` stays.
    Halt,
    /// At the end, pause there instead of the end action: a chase that drives holds the
    /// track at its end, and its own hold may come a block too late.
    HoldAtEnd(bool),
    /// New volumes and offsets, in engine samples, for the current track's slots, ramped in.
    /// `loads` as for `Loop`: a mix meant for the track before a switch is dropped.
    SlotMix {
        loads: u64,
        mix: [SlotMix; 3],
    },
    /// The current track again with more of its music, as it comes ready; nothing else
    /// changes. `loads` as for `Loop`: the `Renderer` hands it back if meant for another.
    Attach {
        loads: u64,
        track: Arc<LoadedTrack>,
    },
    /// Engine samples A and B of the current track; at B it goes back to A. A load or the
    /// switch to the next track ends it. `loads`: the number of the track it is for, as the
    /// `Renderer` counts them; it drops a loop sent for another. A `Core` does not look at it.
    Loop {
        loads: u64,
        span: Option<(i64, i64)>,
    },
    /// Slot `slot` (0 = slot 2) gets a tap, or none; the one it had goes back.
    Tap {
        slot: usize,
        tap: Option<Box<FollowTap>>,
    },
    /// Slot 1's own delay in frames; applied once the line is drained, never cutting one.
    OutputDelay {
        frames: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub seq: u64,
    pub status: Status,
    pub position: i64,
    /// Goes up at every break in the sound: load, play, seek, pause, the end.
    pub generation: u64,
    /// Goes up at every switch to the next track at the end.
    pub advances: u64,
    /// The loop of the current track, B not included.
    pub loop_span: Option<(i64, i64)>,
    /// The delay in effect, in frames.
    pub output_delay: usize,
    /// Nothing sounds and nothing is left in the delay line.
    pub drained: bool,
}

/// The jumps one `render` remembers; the time map keeps one more anchor, the callback's own.
pub const MAX_WRAPS: usize = 15;

/// A jump from B to A, into the next track, or a stop at the end: how many frames into the out
/// of `render`, and the transport after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wrap {
    pub frames: usize,
    pub position: i64,
    pub generation: u64,
    pub next_track: bool,
    pub playing: bool,
}

/// The music still sounding after a pause, read on from where it stopped.
struct Tail {
    position: i64,
    done: usize,
    level: f32,
}

pub struct Core {
    rate: u32,
    channels: usize,
    track: Option<Arc<LoadedTrack>>,
    next: Option<Arc<LoadedTrack>>,
    end: EndAction,
    next_coming: bool,
    /// The track a switch left, until the audio side hands it back.
    released: Option<Arc<LoadedTrack>>,
    advances: u64,
    status: Status,
    position: i64,
    seq: u64,
    generation: u64,
    return_to_start: bool,
    hold_at_end: bool,
    started_from: i64,
    routes: [ChannelSource; MAX_CHANNELS],
    music_target: f32,
    music_gain: f32,
    ltc_gain: f32,
    ramp: usize,
    faded_in: usize,
    /// The main music's own fade in after a gap of its stream; the slots do not follow it.
    gap_in: usize,
    tail: Option<Tail>,
    /// LTC stays silent before this sample: the first frame edge after a break.
    ltc_from: i64,
    /// Engine samples, B not included; always at least a frame, within the track.
    loop_span: Option<(i64, i64)>,
    wrapped: bool,
    /// The jumps from B to A in the last `render`, the last `MAX_WRAPS` of them.
    wraps: [Wrap; MAX_WRAPS],
    wrap_count: usize,
    left: Vec<f32>,
    right: Vec<f32>,
    ltc: Vec<f32>,
    meter: Option<Arc<Meter>>,
    /// A block of a stream was missing in this render; one underrun a render at most.
    missed: bool,
    /// The last music sample heard, and what is left of its fade into a gap of a stream.
    heard: (f32, f32),
    fading_out: usize,
    slots: [Level; 3],
    aux_fades: [AuxFade; 2],
    slot_ramp: usize,
    /// The music's level at each frame of the block, which slots 2 and 3 follow too.
    level: Vec<f32>,
    aux_left: Vec<f32>,
    aux_right: Vec<f32>,
    taps: [Option<Box<FollowTap>>; MAX_TAPS],
    released_taps: [Option<Box<FollowTap>>; MAX_TAPS],
    /// Frames rendered so far: the taps' sample count, running when stopped too.
    rendered: i64,
    delay: usize,
    pending_delay: Option<usize>,
    /// Counts the delay changes: the followers start again on each.
    delay_line: u64,
    /// Left, right and LTC, `delay` frames late; `delay_at` is the oldest.
    lines: [Vec<f32>; 3],
    delay_at: usize,
    /// Frames rendered with nothing sounding since the last that sounded.
    silent: usize,
    /// Kept from a `SeekHeard` (its seq first) until the run on or play it waits for plays.
    seek_heard: Option<(u64, u64, Option<i64>, bool)>,
}

impl Core {
    pub fn new(engine_rate: u32, channels: usize) -> Core {
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        for (slot, route) in routes.iter_mut().zip(default_routing(channels)) {
            *slot = route;
        }
        let ramp = (engine_rate / 200).max(1) as usize;
        Core {
            rate: engine_rate,
            channels: channels.max(1),
            track: None,
            next: None,
            end: EndAction::Stop,
            released: None,
            next_coming: false,
            advances: 0,
            status: Status::Stopped,
            position: 0,
            seq: 0,
            generation: 0,
            return_to_start: false,
            hold_at_end: false,
            started_from: 0,
            routes,
            music_target: 1.0,
            music_gain: 1.0,
            ltc_gain: dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS),
            ramp,
            faded_in: ramp,
            gap_in: ramp,
            tail: None,
            ltc_from: 0,
            loop_span: None,
            wrapped: false,
            wraps: [Wrap::default(); MAX_WRAPS],
            wrap_count: 0,
            left: vec![0.0; BLOCK_FRAMES],
            right: vec![0.0; BLOCK_FRAMES],
            ltc: vec![0.0; BLOCK_FRAMES],
            meter: None,
            missed: false,
            heard: (0.0, 0.0),
            fading_out: 0,
            slots: [Level::at(&SlotMix::default(), true); 3],
            aux_fades: [AuxFade::sounding(ramp); 2],
            slot_ramp: (engine_rate / 100).max(1) as usize,
            level: vec![0.0; BLOCK_FRAMES],
            aux_left: vec![0.0; BLOCK_FRAMES],
            aux_right: vec![0.0; BLOCK_FRAMES],
            taps: [None, None],
            released_taps: [None, None],
            rendered: 0,
            delay: 0,
            pending_delay: None,
            delay_line: 0,
            lines: std::array::from_fn(|_| vec![0.0; max_delay_frames(engine_rate).max(1)]),
            delay_at: 0,
            silent: usize::MAX,
            seek_heard: None,
        }
    }

    /// Built with an output delay already in effect, as a core replacing another.
    pub fn with_output_delay(mut self, frames: usize) -> Core {
        self.delay = frames.min(max_delay_frames(self.rate));
        self
    }

    fn drained(&self) -> bool {
        self.status != Status::Playing && self.tail.is_none() && self.silent >= self.delay
    }

    /// The `Renderer` calls it before it publishes what it renders.
    pub fn settle_delay(&mut self) {
        let Some(frames) = self.pending_delay.filter(|_| self.drained()) else {
            return;
        };
        self.pending_delay = None;
        self.delay = frames;
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.delay_at = 0;
        self.delay_line += 1;
        self.generation += 1;
    }

    /// What reaches each output channel is noted here, after the mix.
    pub fn set_meter(&mut self, meter: Arc<Meter>) {
        self.meter = Some(meter);
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            seq: self.seq,
            status: self.status,
            position: self.position,
            generation: self.generation,
            advances: self.advances,
            loop_span: self.loop_span,
            output_delay: self.delay,
            drained: self.drained(),
        }
    }

    pub fn live_taps(&self) -> usize {
        self.taps.iter().flatten().count()
    }

    /// The taps commands replaced, to be dropped away from the audio thread.
    pub fn take_released_taps(&mut self) -> impl Iterator<Item = Box<FollowTap>> + '_ {
        self.released_taps.iter_mut().filter_map(Option::take)
    }

    pub fn engine_rate(&self) -> u32 {
        self.rate
    }

    /// The jumps from B to A in the last `render`, the switch into the next track, and where it
    /// stopped or held at an end, in order; with a loop so short that there were more than
    /// `MAX_WRAPS`, the last ones. After a switch only a stop or hold of that track comes: it has
    /// no loop or next track yet.
    pub fn wraps(&self) -> impl Iterator<Item = Wrap> + '_ {
        let count = self.wrap_count;
        (count.saturating_sub(MAX_WRAPS)..count).map(|index| self.wraps[index % MAX_WRAPS])
    }

    /// The track the last switch left, to be dropped away from the audio thread.
    pub fn take_released(&mut self) -> Option<Arc<LoadedTrack>> {
        self.released.take()
    }

    /// Hands back the tracks a command replaced, to be dropped away from the audio thread.
    pub fn apply(&mut self, command: Command) -> Replaced {
        // A play sent with the seek, as a chase sends them, lands it when it starts.
        let lands_it = matches!(command, Command::Play { seq }
            if self.seek_heard.is_some_and(|(sent, ..)| sent == seq));
        if !lands_it
            && matches!(
                command,
                Command::Load { .. }
                    | Command::Play { .. }
                    | Command::Pause { .. }
                    | Command::Hold { .. }
                    | Command::Halt
                    | Command::Seek { .. }
            )
        {
            self.seek_heard = None;
        }
        match command {
            Command::Load { seq, track } => {
                self.seq = seq;
                let old = std::mem::replace(&mut self.track, track);
                self.take_mix();
                self.tail = None;
                self.status = Status::Stopped;
                self.position = self.first();
                self.started_from = self.position;
                self.generation += 1;
                self.loop_span = None;
                return [old, self.next.take()];
            }
            Command::Next { track, end, coming } => {
                self.end = end;
                self.next_coming = coming;
                return [std::mem::replace(&mut self.next, track), None];
            }
            Command::Play { seq } => {
                self.seq = seq;
                self.play();
            }
            Command::RunOn { seq } => {
                self.seq = seq;
                self.run_on();
            }
            Command::Pause { seq } => {
                self.seq = seq;
                self.pause();
            }
            Command::Hold { seq } => {
                self.seq = seq;
                if self.status == Status::Stopped && self.track.is_some() {
                    self.status = Status::Paused;
                    self.generation += 1;
                }
            }
            Command::Halt => self.pause(),
            Command::Tap { slot, tap } => {
                if let Some(held) = self.taps.get_mut(slot) {
                    // Freeing a tap here would free it on the audio thread.
                    debug_assert!(self.released_taps[slot].is_none(), "taps not taken back");
                    self.released_taps[slot] = std::mem::replace(held, tap);
                }
            }
            Command::OutputDelay { frames } => {
                let frames = frames.min(max_delay_frames(self.rate));
                self.pending_delay = (frames != self.delay).then_some(frames);
                self.settle_delay();
            }
            Command::Seek { seq, position } => self.seek(seq, position),
            Command::SeekHeard {
                seq,
                position,
                heard_at,
                came,
                stood,
            } => {
                self.seek(seq, position);
                self.seek_heard = Some((seq, heard_at, came, stood));
            }
            Command::ReturnToStart { seq, enabled } => {
                self.seq = seq;
                self.return_to_start = enabled;
            }
            Command::HoldAtEnd(enabled) => self.hold_at_end = enabled,
            Command::Retime { track, plays_on } => {
                if !self
                    .track
                    .as_ref()
                    .is_some_and(|current| current.id == track.id)
                {
                    return [Some(track), None];
                }
                let timecode = |track: &LoadedTrack| (track.rate, track.offset_frames);
                let new_timecode = self.track.as_deref().map(timecode) != Some(timecode(&track));
                let ended = self.last() > 0
                    && self.status == Status::Stopped
                    && self.position == self.last();
                let old = self.track.replace(track);
                // With a new length alone, the LTC goes on through its frame.
                if self.status == Status::Playing && new_timecode {
                    self.ltc_from = self.next_frame_edge();
                }
                self.loop_span = self.loop_span.and_then(|(a, b)| self.fit_loop(a, b));
                // Playing past a new end stops there; what stands past it goes back to it.
                self.started_from = self.started_from.min(self.last());
                if self.status != Status::Playing && self.position > self.last() {
                    self.position = self.last();
                    self.generation += 1;
                }
                // Sent while it played, a later end came just after the old one.
                if plays_on && ended && self.position < self.last() && !self.hold_at_end {
                    self.play();
                }
                return [old, None];
            }
            Command::Routing(routes) => self.routes = routes,
            Command::Gains { music, ltc } => {
                self.music_target = music;
                self.ltc_gain = ltc;
            }
            Command::Loop { span, .. } => {
                self.loop_span = span.and_then(|(a, b)| self.fit_loop(a, b));
            }
            Command::SlotMix { mix, .. } => {
                let sounding = self.status == Status::Playing || self.tail.is_some();
                for (index, (level, mix)) in self.slots.iter_mut().zip(&mix).enumerate() {
                    level.set(mix, index == 0, self.slot_ramp, sounding);
                }
            }
            Command::Attach { track, .. } => {
                if !self
                    .track
                    .as_ref()
                    .is_some_and(|current| current.id == track.id)
                {
                    return [Some(track), None];
                }
                if self.status == Status::Playing {
                    let had = self
                        .track
                        .as_ref()
                        .map(|old| old.aux.each_ref().map(Option::is_some));
                    for (index, fade) in self.aux_fades.iter_mut().enumerate() {
                        if track.aux[index].is_some() && had.is_some_and(|had| !had[index]) {
                            *fade = AuxFade {
                                faded_in: 0,
                                waiting: self.rate as usize,
                                ..AuxFade::sounding(self.ramp)
                            };
                        }
                    }
                }
                return [self.track.replace(track), None];
            }
        }
        [None, None]
    }

    fn seek(&mut self, seq: u64, position: i64) {
        self.seq = seq;
        self.position = position.clamp(self.first(), self.last());
        self.started_from = self.position;
        self.generation += 1;
        if self.status == Status::Playing {
            self.restart_sound();
        }
    }

    /// Before the block from `wire` is published: on by as long as it is heard off `heard_at`,
    /// round the loop and up to the end as playing goes.
    pub fn land_seek(&mut self, wire: u64) {
        let Some((_, meant, came, stood)) =
            self.seek_heard.filter(|_| self.status == Status::Playing)
        else {
            return;
        };
        self.seek_heard = None;
        let rate = u64::from(self.rate.max(1));
        let heard = wire + self.delay as u64 * 1_000_000_000 / rate;
        let late = (heard as f64 - meant as f64) * rate as f64 / 1e9;
        let (from, to) = (self.position, self.position + late.round() as i64);
        if to == from || (stood && to < from) {
            return;
        }
        let back = match self.loop_span {
            Some((a, b)) if from < b && to >= b => Some(a + (to - a).rem_euclid(b - a)),
            span => round_back(span, came, from, to),
        };
        let over = to - self.last();
        let plays_on = self.end == EndAction::PlayNext && !self.hold_at_end && self.next_runs();
        self.position = if let Some(position) = back {
            position
        } else if over > 0 && plays_on && self.switch() {
            // As playing through goes on into the next track, but not past it; the first
            // sound of the line still fades in, as any landing does.
            self.faded_in = 0;
            (self.first() + over).min(self.last())
        } else {
            to.clamp(self.first(), self.last())
        };
        self.ltc_from = self.next_frame_edge();
    }

    fn take_mix(&mut self) {
        self.aux_fades = [AuxFade::sounding(self.ramp); 2];
        if let Some(track) = &self.track {
            for (index, (level, mix)) in self.slots.iter_mut().zip(&track.mix).enumerate() {
                *level = Level::at(mix, index == 0);
            }
        }
    }

    fn fit_loop(&self, a: i64, b: i64) -> Option<(i64, i64)> {
        let track = self.track.as_ref()?;
        fit_loop(a, b, track.frames, self.rate, track.rate)
    }

    fn first(&self) -> i64 {
        self.track.as_ref().map_or(0, |track| -track.pre_roll)
    }

    fn last(&self) -> i64 {
        self.track.as_ref().map_or(0, |track| track.frames)
    }

    fn play(&mut self) {
        let plays = self.track.as_ref().is_some_and(|track| track.plays());
        self.start(plays);
    }

    /// At its end the line it runs on is over: its end action plays, where a play would start
    /// the track again.
    fn run_on(&mut self) {
        let runs = self.track.as_ref().is_some_and(|track| track.frames > 0);
        let at_end = runs && self.position >= self.last();
        if at_end {
            self.position = self.last() - 1;
        }
        self.start(runs);
        if at_end {
            self.started_from = self.first();
        }
    }

    fn start(&mut self, may: bool) {
        self.settle_delay();
        if !may || self.status == Status::Playing {
            return;
        }
        if self.position >= self.last() {
            self.position = self.first();
        }
        self.started_from = self.position;
        self.status = Status::Playing;
        self.generation += 1;
        self.tail = None;
        self.restart_sound();
    }

    fn pause(&mut self) {
        if self.status != Status::Playing {
            return;
        }
        self.tail = Some(Tail {
            position: self.position,
            done: 0,
            level: self.fade_in_level(self.faded_in),
        });
        self.stop(Status::Paused, self.position);
    }

    fn stop(&mut self, status: Status, position: i64) {
        self.status = status;
        self.position = if self.return_to_start {
            self.started_from
        } else {
            position
        };
        self.generation += 1;
    }

    fn restart_sound(&mut self) {
        // The fade-in starts from silence, so the volume can jump to its target unheard.
        self.music_gain = self.music_target;
        self.faded_in = 0;
        self.gap_in = self.ramp;
        self.fading_out = 0;
        self.ltc_from = self.next_frame_edge();
    }

    fn next_frame_edge(&self) -> i64 {
        match &self.track {
            Some(track) => {
                let frame = frame_at_sample(self.position, self.rate, track.rate);
                let edge = sample_at_frame(frame, self.rate, track.rate);
                if edge == self.position {
                    edge
                } else {
                    sample_at_frame(frame + 1, self.rate, track.rate)
                }
            }
            None => self.position,
        }
    }

    fn next_runs(&self) -> bool {
        self.next
            .as_ref()
            .is_some_and(|next| next.plays() || (self.next_coming && next.frames > 0))
    }

    // At the end of the track, with a next one set: carry on into it, or wait at its start.
    fn switch(&mut self) -> bool {
        if self.end == EndAction::Stop || self.next.is_none() {
            return false;
        }
        let runs = self.next_runs();
        self.next_coming = false;
        let next = self.next.take();
        // Freed here, a track left in the slot would be dropped on the audio thread.
        debug_assert!(self.released.is_none());
        self.released = std::mem::replace(&mut self.track, next);
        self.take_mix();
        self.loop_span = None;
        self.advances += 1;
        self.generation += 1;
        self.position = self.first();
        self.started_from = self.position;
        let plays = self.track.as_ref().is_some_and(|track| track.plays());
        if self.end == EndAction::PlayNext && runs {
            // No fade-in: the next track starts as written, right after the last one. Music
            // that comes later fades in where it lands.
            self.faded_in = if plays { self.ramp } else { 0 };
            self.ltc_from = self.next_frame_edge();
        } else {
            self.status = Status::Stopped;
        }
        true
    }

    fn fade_in_level(&self, done: usize) -> f32 {
        if done >= self.ramp {
            1.0
        } else {
            done as f32 / self.ramp as f32
        }
    }

    // Moves the music gain toward its target by at most one ramp's worth per sample.
    fn next_gain(&mut self) -> f32 {
        let step = 1.0 / self.ramp as f32;
        let gap = self.music_target - self.music_gain;
        self.music_gain = if gap.abs() <= step {
            self.music_target
        } else {
            self.music_gain + step.copysign(gap)
        };
        self.music_gain
    }

    /// As `render`, and writes the taps with when each frame is heard: `heard_at` for the
    /// first frame of `out`.
    pub fn render_heard(&mut self, out: &mut [f32], heard_at: u64) {
        self.render_at(out, Some(heard_at));
    }

    /// `out` is interleaved, its length a multiple of the device's channel count.
    pub fn render(&mut self, out: &mut [f32]) {
        self.render_at(out, None);
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    fn render_at(&mut self, out: &mut [f32], heard_at: Option<u64>) {
        self.settle_delay();
        let channels = self.channels;
        // A partial frame at the end has no channel to belong to: silence.
        let whole = out.len() / channels * channels;
        let (out, partial) = out.split_at_mut(whole);
        partial.fill(0.0);
        self.wrap_count = 0;
        self.missed = false;
        let head = self
            .tail
            .as_ref()
            .map_or(self.position, |tail| tail.position);
        if let Some(track) = &self.track {
            if let Some(Music::Stream(stream)) = &track.media {
                stream.set_playhead(head);
            }
            for (music, level) in track.aux.iter().zip(&self.slots[1..]) {
                if let Some(Music::Stream(stream)) = music {
                    stream.set_playhead(head - level.offset);
                }
            }
        }
        let mut base = 0;
        for chunk in out.chunks_mut(BLOCK_FRAMES * channels) {
            let n = chunk.len() / channels;
            self.left[..n].fill(0.0);
            self.right[..n].fill(0.0);
            self.ltc[..n].fill(0.0);
            let sounding = self.status == Status::Playing || self.tail.is_some();
            if self.status == Status::Playing {
                let mut done = 0;
                while done < n && self.status == Status::Playing {
                    let advances = self.advances;
                    done += self.render_playing(done, n - done);
                    let playing = self.status == Status::Playing;
                    let next_track = self.advances != advances && playing;
                    // Stopped or held at an end, or at the start of a next track it does not play
                    // on into: the senders must not run on past it.
                    if std::mem::take(&mut self.wrapped) || next_track || !playing {
                        self.wraps[self.wrap_count % MAX_WRAPS] = Wrap {
                            frames: base + done,
                            position: self.position,
                            generation: self.generation,
                            next_track,
                            playing,
                        };
                        self.wrap_count += 1;
                    }
                }
            } else {
                self.render_tail(n);
            }
            self.silent = if sounding {
                0
            } else {
                self.silent.saturating_add(n)
            };
            if let Some(heard_at) = heard_at {
                self.write_taps(n, base, heard_at);
            }
            if self.delay > 0 {
                self.delay_lanes(n);
            }
            mix(
                chunk,
                channels,
                &self.routes,
                &self.left[..n],
                &self.right[..n],
                &self.ltc[..n],
            );
            if let Some(meter) = &self.meter {
                meter.note_block(chunk, channels);
            }
            base += n;
        }
        self.rendered += base as i64;
    }

    // What the taps get is the mix before the delay, heard when slot 1 will play it.
    fn write_taps(&mut self, n: usize, base: usize, heard_at: u64) {
        let late = (self.delay + base) as u64 * 1_000_000_000 / u64::from(self.rate.max(1));
        let first = self.rendered + base as i64;
        for tap in self.taps.iter_mut().flatten() {
            tap.write(
                &self.left[..n],
                &self.right[..n],
                first,
                heard_at + late,
                self.delay_line,
            );
        }
    }

    fn delay_lanes(&mut self, n: usize) {
        let [left_line, right_line, ltc_line] = &mut self.lines;
        let mut at = self.delay_at;
        for i in 0..n {
            std::mem::swap(&mut self.left[i], &mut left_line[at]);
            std::mem::swap(&mut self.right[i], &mut right_line[at]);
            std::mem::swap(&mut self.ltc[i], &mut ltc_line[at]);
            at += 1;
            if at == self.delay {
                at = 0;
            }
        }
        self.delay_at = at;
    }

    // The track is taken out and put back so that it can be read while `self` changes,
    // with no reference count touched on the audio thread.
    // Renders up to `n` frames from `at` in the block; stops early at the end of the track.
    fn render_playing(&mut self, at: usize, n: usize) -> usize {
        let Some(track) = self.track.take() else {
            return n;
        };
        let looping = self.loop_span.filter(|&(_, b)| self.position < b);
        let end = looping.map_or(track.frames, |(_, b)| b);
        let active = (end - self.position).clamp(0, n as i64) as usize;
        match &track.media {
            Some(music) => {
                let mut done = 0;
                while done < active {
                    let position = self.position + done as i64;
                    let run = music.run(position, active - done);
                    let (from, to) = (at + done, at + done + run);
                    let fresh = music.read(
                        position,
                        &mut self.left[from..to],
                        &mut self.right[from..to],
                    );
                    if !fresh && self.faded_in > 0 && self.gap_in > 0 {
                        self.fading_out = self.ramp;
                    }
                    for i in from..to {
                        let level = self.next_gain() * self.fade_in_level(self.faded_in);
                        self.faded_in = (self.faded_in + 1).min(self.ramp);
                        self.level[i] = level;
                        let level = level
                            * self.fade_in_level(self.gap_in)
                            * self.slots[0].next(self.slot_ramp);
                        self.gap_in = (self.gap_in + 1).min(self.ramp);
                        self.left[i] *= level;
                        self.right[i] *= level;
                    }
                    if fresh {
                        self.fading_out = 0;
                        self.heard = (self.left[to - 1], self.right[to - 1]);
                    } else {
                        // No music to fade out: the last sample heard goes down instead of a cut.
                        for i in from..to {
                            if self.fading_out == 0 {
                                break;
                            }
                            self.fading_out -= 1;
                            let level = self.fading_out as f32 / self.ramp as f32;
                            (self.left[i], self.right[i]) =
                                (self.heard.0 * level, self.heard.1 * level);
                        }
                        // What comes after the gap fades in; the slots go on as they were.
                        self.gap_in = 0;
                        self.note_miss(music);
                    }
                    done += run;
                }
            }
            // Nothing heard yet: music attached later fades in.
            None => self.level[at..at + active].fill(0.0),
        }
        self.mix_aux(&track, at, active);
        let skip = (self.ltc_from - self.position).clamp(0, active as i64) as usize;
        if skip < active && self.ltc_gain != 0.0 {
            render_ltc(
                &mut self.ltc[at + skip..at + active],
                self.position + skip as i64,
                track.offset_frames,
                self.rate,
                track.rate,
                self.ltc_gain,
            );
        }
        self.position += active as i64;
        let ended = self.position >= track.frames;
        self.track = Some(track);
        if let Some((a, _)) = looping.filter(|&(_, b)| self.position == b) {
            // No fade: the jump is meant to be sample-exact.
            self.position = a;
            self.generation += 1;
            self.ltc_from = self.next_frame_edge();
            self.wrapped = true;
            return active;
        }
        if ended && self.hold_at_end {
            // Not to the start: the timecode stands past the end, and the chase holds there.
            self.status = Status::Paused;
            self.position = self.last();
            self.generation += 1;
        } else if ended && !self.switch() {
            let frames = self.last();
            self.stop(Status::Stopped, frames);
        }
        active
    }

    // Slots 2 and 3, read at the position less their offset, added to the music.
    fn mix_aux(&mut self, track: &LoadedTrack, at: usize, active: usize) {
        for (index, music) in track.aux.iter().enumerate() {
            let Some(music) = music else {
                continue;
            };
            let slot = index + 1;
            if self.slots[slot].silent() {
                continue;
            }
            let mut done = 0;
            while done < active {
                self.slots[slot].take_move(self.slot_ramp);
                let position = self.position + done as i64 - self.slots[slot].offset;
                let run = music.run(position, active - done);
                let fresh = music.read(
                    position,
                    &mut self.aux_left[..run],
                    &mut self.aux_right[..run],
                );
                let mut fade = self.aux_fades[index];
                if fresh {
                    fade.waiting = 0;
                    fade.fading_out = 0;
                } else {
                    if fade.faded_in > 0 {
                        fade.fading_out = self.ramp;
                    }
                    fade.faded_in = 0;
                    if fade.waiting == 0 {
                        self.note_miss(music);
                    }
                    fade.waiting = fade.waiting.saturating_sub(run);
                }
                let mut used = 0;
                while used < run {
                    // From here on the music is read at the new offset.
                    if used > 0 && self.slots[slot].moves() {
                        break;
                    }
                    let (l, r) = if fresh {
                        let level = self.fade_in_level(fade.faded_in);
                        fade.faded_in = (fade.faded_in + 1).min(self.ramp);
                        fade.heard = (self.aux_left[used] * level, self.aux_right[used] * level);
                        fade.heard
                    } else if fade.fading_out > 0 {
                        fade.fading_out -= 1;
                        let level = fade.fading_out as f32 / self.ramp as f32;
                        (fade.heard.0 * level, fade.heard.1 * level)
                    } else {
                        (0.0, 0.0)
                    };
                    let gain = self.slots[slot].next(self.slot_ramp);
                    let i = at + done + used;
                    let gain = gain * self.level[i];
                    self.left[i] += l * gain;
                    self.right[i] += r * gain;
                    used += 1;
                }
                self.aux_fades[index] = fade;
                done += used;
            }
        }
    }

    fn note_miss(&mut self, music: &Music) {
        if let Music::Stream(stream) = music {
            if !std::mem::replace(&mut self.missed, true) {
                stream.note_underrun();
            }
        }
    }

    fn render_tail(&mut self, n: usize) {
        if self.tail.is_none() {
            return;
        }
        let Some(track) = self.track.take() else {
            return;
        };
        let Some(media) = &track.media else {
            self.tail = None;
            self.track = Some(track);
            return;
        };
        let ramp = self.ramp;
        let ramp_of_slots = self.slot_ramp;
        let span = self.loop_span;
        for i in 0..n {
            let Some(tail) = self.tail.as_mut() else {
                break;
            };
            let level = tail.level * (ramp - tail.done) as f32 / ramp as f32;
            let (mut l, mut r) = ([0.0], [0.0]);
            if !media.read(tail.position, &mut l, &mut r) {
                if let Music::Stream(stream) = media {
                    if !std::mem::replace(&mut self.missed, true) {
                        stream.note_underrun();
                    }
                }
            }
            let (mut l, mut r) = (l[0] * self.slots[0].next(self.slot_ramp), r[0]);
            r *= self.slots[0].gain;
            let at = tail.position;
            for (music, slot) in track.aux.iter().zip(&mut self.slots[1..]) {
                let Some(music) = music.as_ref().filter(|_| !slot.silent()) else {
                    continue;
                };
                let gain = slot.next(ramp_of_slots);
                let (mut al, mut ar) = ([0.0], [0.0]);
                if !music.read(at - slot.offset, &mut al, &mut ar) {
                    if let Music::Stream(stream) = music {
                        if !std::mem::replace(&mut self.missed, true) {
                            stream.note_underrun();
                        }
                    }
                }
                (l, r) = (l + al[0] * gain, r + ar[0] * gain);
            }
            let Some(tail) = self.tail.as_mut() else {
                break;
            };
            tail.position += 1;
            // As the music would have: past B comes A.
            if let Some((a, _)) = span.filter(|&(_, b)| tail.position == b) {
                tail.position = a;
            }
            tail.done += 1;
            if tail.done >= ramp {
                self.tail = None;
            }
            let gain = self.next_gain();
            self.left[i] = l * level * gain;
            self.right[i] = r * level * gain;
        }
        self.track = Some(track);
    }
}

fn max_delay_frames(rate: u32) -> usize {
    (u64::from(MAX_OUTPUT_DELAY_MS) * u64::from(rate) / 1000) as usize
}

/// Back from `at` to `to`, past A: a line goes round to near B only if it `came` from in the
/// loop. One that came into it from before A is still before A, as the core plays it.
pub(crate) fn round_back(
    span: Option<(i64, i64)>,
    came: Option<i64>,
    at: i64,
    to: i64,
) -> Option<i64> {
    // A line with no past has no tail of the loop to go back onto.
    let came = came?;
    let (a, b) = span.filter(|&(a, b)| b > a && (a..b).contains(&at) && (a..b).contains(&came))?;
    (to < a).then(|| a + (to - a).rem_euclid(b - a))
}

/// A and B in order, within the track; `None` when shorter than a frame, which the LTC could
/// not show. `frames` and the span are in engine samples.
pub(crate) fn fit_loop(
    a: i64,
    b: i64,
    frames: i64,
    engine_rate: u32,
    rate: FrameRate,
) -> Option<(i64, i64)> {
    let (a, b) = (a.min(b).max(0), a.max(b).min(frames));
    let (num, den) = rate.exact();
    let long_enough =
        i128::from(b - a) * i128::from(num) >= i128::from(engine_rate) * i128::from(den);
    (b > a && long_enough).then_some((a, b))
}

fn sample(media: &Media, position: i64) -> (f32, f32) {
    match usize::try_from(position) {
        Ok(at) if at < media.left.len() => (media.left[at], media.right[at]),
        _ => (0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_stream::{BlockSource, Streams, Window};
    use crate::slot_follow::{follow, FollowConfig, Follower};
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use timecode::ltc::LtcDecoder;
    use timecode::Timecode;

    const SR: u32 = 48_000;

    #[derive(Clone, Copy, Debug)]
    enum Kind {
        Memory,
        Stream,
    }

    const KINDS: [Kind; 2] = [Kind::Memory, Kind::Stream];

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "waited too long: {what}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    // Blocks that split the tracks below unevenly, all of them loaded before the test reads.
    fn whole(frames: usize) -> Window {
        Window {
            block_frames: 64,
            ahead: frames,
            ahead_while_building: frames,
            behind: 0,
        }
    }

    fn source(kind: Kind, media: Media) -> Music {
        match kind {
            Kind::Memory => media.into(),
            Kind::Stream => {
                let window = whole(media.left.len());
                let stream = BlockStream::start(Arc::new(media), window, Arc::default()).unwrap();
                wait("the whole track", || stream.ready(0));
                Music::Stream(Arc::new(stream))
            }
        }
    }

    fn counting(from: f32, len: usize) -> Media {
        let values: Vec<f32> = (0..len).map(|i| from + i as f32).collect();
        Media {
            sample_rate: SR,
            right: values.clone().into_boxed_slice(),
            left: values.into_boxed_slice(),
        }
    }

    fn track(id: &str, media: Option<Music>, frames: i64, pre_roll: i64) -> Arc<LoadedTrack> {
        Arc::new(LoadedTrack {
            id: id.into(),
            media,
            frames,
            pre_roll,
            rate: FrameRate::F30,
            offset_frames: 0,
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        })
    }

    fn played(kind: Kind, id: &str, from: f32, len: usize, pre_roll: i64) -> Arc<LoadedTrack> {
        track(
            id,
            Some(source(kind, counting(from, len))),
            len as i64,
            pre_roll,
        )
    }

    fn core() -> Core {
        let mut core = Core::new(SR, 2);
        core.apply(Command::Gains {
            music: 1.0,
            ltc: 0.0,
        });
        core
    }

    fn load(core: &mut Core, track: &Arc<LoadedTrack>) {
        core.apply(Command::Load {
            seq: 1,
            track: Some(track.clone()),
        });
    }

    fn next(
        core: &mut Core,
        track: &Arc<LoadedTrack>,
        end: EndAction,
    ) -> [Option<Arc<LoadedTrack>>; 2] {
        core.apply(Command::Next {
            track: Some(track.clone()),
            end,
            coming: false,
        })
    }

    /// The left channel of `frames` frames, rendered in blocks of `block`.
    fn left(core: &mut Core, frames: usize, block: usize) -> Vec<f32> {
        let mut all = Vec::new();
        let mut out = vec![0.0; block * 2];
        while all.len() < frames {
            core.render(&mut out);
            all.extend(out.iter().step_by(2));
        }
        all.truncate(frames);
        all
    }

    fn counted(range: std::ops::RangeInclusive<i32>) -> Vec<f32> {
        range.map(|v| v as f32).collect()
    }

    #[test]
    fn a_hold_at_the_end_inside_a_buffer_is_its_last_wrap() {
        let mut core = core();
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        core.apply(Command::HoldAtEnd(true));
        core.apply(Command::Play { seq: 2 });
        let generation = core.snapshot().generation;
        core.render(&mut [0.0; 2 * 1536]);
        let wraps: Vec<Wrap> = core.wraps().collect();
        let held = Wrap {
            frames: 1000,
            position: core.snapshot().position,
            generation: generation + 1,
            next_track: false,
            playing: false,
        };
        assert_eq!(wraps, [held]);
        assert_eq!(core.snapshot().status, Status::Paused);
    }

    #[test]
    fn a_switch_inside_a_buffer_into_a_track_shorter_than_it_is_followed_by_its_stop() {
        let mut core = core();
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        let b = played(Kind::Memory, "b", 2001.0, 100, 0);
        next(&mut core, &b, EndAction::PlayNext);
        core.apply(Command::Play { seq: 2 });
        let generation = core.snapshot().generation;
        core.render(&mut [0.0; 2 * 1536]);
        let wraps: Vec<Wrap> = core.wraps().collect();
        let switch = Wrap {
            frames: 1000,
            position: 0,
            generation: generation + 1,
            next_track: true,
            playing: true,
        };
        let stop = Wrap {
            frames: 1100,
            position: core.snapshot().position,
            generation: generation + 2,
            next_track: false,
            playing: false,
        };
        assert_eq!(wraps, [switch, stop]);
        assert_eq!(core.snapshot().status, Status::Stopped);
    }

    #[test]
    fn play_next_continues_on_the_next_sample() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            let b = played(kind, "b", 2001.0, 500, 0);
            next(&mut core, &b, EndAction::PlayNext);
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 1500, 256);
            let mut expected = counted(1..=1000);
            expected.extend(counted(2001..=2500));
            // The fade-in of the first play shapes A's opening samples only.
            let ramp = core.ramp;
            assert_eq!(heard[ramp..], expected[ramp..], "{kind:?}");
            assert_eq!(core.snapshot().advances, 1, "{kind:?}");
        }
    }

    #[test]
    fn the_next_pre_roll_is_silent_then_the_music_starts() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            let b = played(kind, "b", 2001.0, 500, 480);
            next(&mut core, &b, EndAction::PlayNext);
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 1980, 256);
            let ramp = core.ramp;
            assert_eq!(heard[ramp..1000], counted(1..=1000)[ramp..], "{kind:?}");
            assert!(heard[1000..1480].iter().all(|&v| v == 0.0), "{kind:?}");
            assert_eq!(heard[1480..], counted(2001..=2500)[..], "{kind:?}");
        }
    }

    #[test]
    fn ltc_after_the_switch_is_the_next_tracks_timecode() {
        for kind in KINDS {
            ltc_after_the_switch(kind);
        }
    }

    fn ltc_after_the_switch(kind: Kind) {
        let rate = FrameRate::F30;
        let at = |tc: &str| {
            Timecode::parse(tc, rate)
                .unwrap()
                .to_frame_number(rate)
                .unwrap()
        };
        let a = Arc::new(LoadedTrack {
            id: "a".into(),
            media: Some(source(kind, counting(0.0, 24_000))),
            frames: 24_000,
            pre_roll: 0,
            rate,
            offset_frames: at("01:00:00:00"),
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        });
        let b = Arc::new(LoadedTrack {
            id: "b".into(),
            media: Some(source(kind, counting(0.0, 24_000))),
            frames: 24_000,
            pre_roll: 9_600,
            rate,
            offset_frames: at("02:00:00:00"),
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        });
        let mut core = Core::new(SR, 1);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        routes[0] = ChannelSource::Ltc;
        core.apply(Command::Routing(routes));
        core.apply(Command::Gains {
            music: 1.0,
            ltc: 0.5,
        });
        load(&mut core, &a);
        next(&mut core, &b, EndAction::PlayNext);
        core.apply(Command::Play { seq: 2 });
        let mut ltc = Vec::new();
        let mut out = vec![0.0; 1000];
        while ltc.len() < 24_000 + 9_600 + 24_000 {
            core.render(&mut out);
            ltc.extend_from_slice(&out);
        }
        let frames = LtcDecoder::new(SR).push(&ltc);
        let names: Vec<(u64, String)> = frames
            .iter()
            .map(|f| (f.end_sample, f.timecode.to_string()))
            .collect();
        let before: Vec<&str> = names
            .iter()
            .filter(|(end, _)| *end <= 24_000)
            .map(|(_, n)| n.as_str())
            .collect();
        let after: Vec<&str> = names
            .iter()
            .filter(|(end, _)| *end > 24_000)
            .map(|(_, n)| n.as_str())
            .collect();
        assert_eq!(before.last(), Some(&"01:00:00:14"), "{names:?}");
        assert_eq!(after.first(), Some(&"01:59:59:24"), "{names:?}");
        assert_eq!(
            names.iter().find(|(end, _)| *end > 24_000).unwrap().0,
            24_000 + 1_600
        );
        for pair in after.windows(2) {
            let (x, y) = (
                Timecode::parse(pair[0], rate)
                    .unwrap()
                    .to_frame_number(rate)
                    .unwrap(),
                Timecode::parse(pair[1], rate)
                    .unwrap()
                    .to_frame_number(rate)
                    .unwrap(),
            );
            assert_eq!(y, x + 1, "{names:?}");
        }
        assert!(after.len() >= 6 + 15 - 2, "{names:?}");
    }

    #[test]
    fn advance_stops_at_the_start_of_the_next_track() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            let b = played(kind, "b", 2001.0, 500, 480);
            next(&mut core, &b, EndAction::Advance);
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 2000, 256);
            assert!(heard[1000..].iter().all(|&v| v == 0.0), "{kind:?}");
            let snapshot = core.snapshot();
            assert_eq!(snapshot.status, Status::Stopped, "{kind:?}");
            assert_eq!(snapshot.position, -480, "{kind:?}");
            assert_eq!(snapshot.advances, 1, "{kind:?}");
        }
    }

    #[test]
    fn held_at_the_end_it_pauses_there_and_goes_on_to_no_next() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            core.apply(Command::ReturnToStart {
                seq: 2,
                enabled: true,
            });
            next(
                &mut core,
                &played(kind, "b", 2001.0, 500, 0),
                EndAction::PlayNext,
            );
            core.apply(Command::HoldAtEnd(true));
            core.apply(Command::Play { seq: 3 });
            let heard = left(&mut core, 1500, 256);
            assert!(heard[1000..].iter().all(|&v| v == 0.0), "{kind:?}");
            let snapshot = core.snapshot();
            assert_eq!(snapshot.status, Status::Paused, "{kind:?}");
            assert_eq!(snapshot.position, 1000, "{kind:?}");
            assert_eq!(snapshot.advances, 0, "{kind:?}");
        }
    }

    #[test]
    fn let_go_at_the_end_it_goes_on_to_the_next() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            next(
                &mut core,
                &played(kind, "b", 2001.0, 500, 0),
                EndAction::PlayNext,
            );
            core.apply(Command::HoldAtEnd(true));
            core.apply(Command::HoldAtEnd(false));
            core.apply(Command::Play { seq: 2 });
            left(&mut core, 1500, 256);
            assert_eq!(core.snapshot().advances, 1, "{kind:?}");
        }
    }

    #[test]
    fn advance_ignores_return_to_start() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            core.apply(Command::ReturnToStart {
                seq: 2,
                enabled: true,
            });
            core.apply(Command::Seek {
                seq: 3,
                position: 300,
            });
            let b = played(kind, "b", 2001.0, 500, 480);
            next(&mut core, &b, EndAction::Advance);
            core.apply(Command::Play { seq: 4 });
            left(&mut core, 1000, 256);
            let snapshot = core.snapshot();
            assert_eq!(snapshot.status, Status::Stopped, "{kind:?}");
            assert_eq!(snapshot.position, -480, "{kind:?}");
        }
    }

    #[test]
    fn stop_keeps_todays_end() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            next(
                &mut core,
                &played(kind, "b", 2001.0, 500, 0),
                EndAction::Stop,
            );
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 1500, 256);
            assert!(heard[1000..].iter().all(|&v| v == 0.0), "{kind:?}");
            let snapshot = core.snapshot();
            assert_eq!(snapshot.status, Status::Stopped, "{kind:?}");
            assert_eq!(snapshot.position, 1000, "{kind:?}");
            assert_eq!(snapshot.advances, 0, "{kind:?}");
        }
    }

    #[test]
    fn a_load_clears_the_next_track() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            let b = played(kind, "b", 2001.0, 500, 0);
            next(&mut core, &b, EndAction::PlayNext);
            let returned = core.apply(Command::Load {
                seq: 2,
                track: Some(played(kind, "c", 3001.0, 400, 0)),
            });
            assert!(returned
                .iter()
                .flatten()
                .any(|track| Arc::ptr_eq(track, &b)));
            core.apply(Command::Play { seq: 3 });
            let heard = left(&mut core, 1000, 256);
            assert!(heard[400..].iter().all(|&v| v == 0.0), "{kind:?}");
            let snapshot = core.snapshot();
            assert_eq!(snapshot.status, Status::Stopped, "{kind:?}");
            assert_eq!(snapshot.position, 400, "{kind:?}");
            assert_eq!(snapshot.advances, 0, "{kind:?}");
        }
    }

    #[test]
    fn a_new_next_replaces_and_hands_back_the_old() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            let b = played(kind, "b", 2001.0, 500, 0);
            assert!(next(&mut core, &b, EndAction::PlayNext)
                .iter()
                .all(Option::is_none));
            let c = played(kind, "c", 3001.0, 500, 0);
            let returned = next(&mut core, &c, EndAction::PlayNext);
            assert!(returned
                .iter()
                .flatten()
                .any(|track| Arc::ptr_eq(track, &b)));
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 1500, 256);
            assert_eq!(heard[1000..], counted(3001..=3500)[..], "{kind:?}");
        }
    }

    /// Frames come from `media` once `open` is set; before that the disk has not answered.
    struct Late {
        media: Media,
        open: AtomicBool,
    }

    impl BlockSource for Late {
        fn frames(&self) -> u64 {
            self.media.frames()
        }

        fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize> {
            if !self.open.load(Ordering::Acquire) {
                return Err(io::Error::other("not yet"));
            }
            self.media.read(first, out, scratch)
        }
    }

    // Channel 0 the music's left, channel 1 the LTC; played for `frames` in blocks of 256.
    fn music_and_ltc(core: &mut Core, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut music, mut ltc) = (Vec::new(), Vec::new());
        let mut out = vec![0.0; 256 * 2];
        while music.len() < frames {
            core.render(&mut out);
            music.extend(out.iter().step_by(2));
            ltc.extend(out.iter().skip(1).step_by(2));
        }
        (music, ltc)
    }

    fn with_ltc(track: &Arc<LoadedTrack>) -> Core {
        let mut core = Core::new(SR, 2);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        (routes[0], routes[1]) = (ChannelSource::Left, ChannelSource::Ltc);
        core.apply(Command::Routing(routes));
        core.apply(Command::Gains {
            music: 1.0,
            ltc: 0.5,
        });
        load(&mut core, track);
        core.apply(Command::Play { seq: 2 });
        core
    }

    /// Channel 0 the music's left, channel 1 the LTC, with `delay` set before Play.
    fn delayed(track: &Arc<LoadedTrack>, delay: usize) -> Core {
        let mut core = Core::new(SR, 2);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        (routes[0], routes[1]) = (ChannelSource::Left, ChannelSource::Ltc);
        core.apply(Command::Routing(routes));
        core.apply(Command::Gains {
            music: 1.0,
            ltc: 0.5,
        });
        core.apply(Command::OutputDelay { frames: delay });
        load(&mut core, track);
        core
    }

    fn tap() -> (Box<FollowTap>, Follower) {
        let (tap, follower) = follow(FollowConfig {
            source_rate: SR,
            own_rate: SR,
            max_block: 512,
            ring_frames: 1 << 17,
            delay_nanos: 0,
        });
        (Box::new(tap), follower)
    }

    /// Renders `frames` in blocks of 256 with taps written, from heard time 1 s.
    fn heard(core: &mut Core, frames: usize, from: &mut u64) -> Vec<f32> {
        let mut all = Vec::new();
        let mut out = vec![0.0; 256 * 2];
        while all.len() < frames * 2 {
            core.render_heard(
                &mut out,
                1_000_000_000 + *from * 1_000_000_000 / u64::from(SR),
            );
            *from += 256;
            all.extend_from_slice(&out);
        }
        all
    }

    #[test]
    fn a_delay_plays_the_same_samples_that_many_frames_later() {
        let track = played(Kind::Memory, "t", 1.0, 30_000, 0);
        let (mut plain, mut late) = (delayed(&track, 0), delayed(&track, 480));
        plain.apply(Command::Play { seq: 2 });
        late.apply(Command::Play { seq: 2 });
        assert_eq!(late.snapshot().output_delay, 480);
        let (music, ltc) = music_and_ltc(&mut plain, 8_192);
        let (late_music, late_ltc) = music_and_ltc(&mut late, 8_192 + 480);
        assert!(late_music[..480]
            .iter()
            .chain(&late_ltc[..480])
            .all(|&v| v == 0.0));
        assert_eq!(&late_music[480..480 + 8_192], &music[..8_192]);
        assert_eq!(&late_ltc[480..480 + 8_192], &ltc[..8_192]);
        assert!(ltc.iter().any(|&v| v != 0.0));
    }

    /// Play, a seek, a loop, a pause with its tail.
    fn scripted(core: &mut Core) -> Vec<f32> {
        let mut from = 0;
        core.apply(Command::Play { seq: 2 });
        let mut out = heard(core, 4_096, &mut from);
        core.apply(Command::Seek {
            seq: 3,
            position: 12_000,
        });
        out.extend(heard(core, 4_096, &mut from));
        core.apply(Command::Loop {
            loads: 1,
            span: Some((14_000, 15_600)),
        });
        out.extend(heard(core, 8_192, &mut from));
        core.apply(Command::Pause { seq: 4 });
        out.extend(heard(core, 2_048, &mut from));
        out
    }

    #[test]
    fn a_tap_with_no_delay_leaves_the_output_bit_for_bit() {
        let track = played(Kind::Memory, "t", 1.0, 30_000, 0);
        let mut plain = delayed(&track, 0);
        let mut tapped = delayed(&track, 0);
        let (mut followers, mut taps) = (Vec::new(), Vec::new());
        for slot in 0..MAX_TAPS {
            let (tap, follower) = tap();
            taps.push(tap.dropped_frames());
            followers.push(follower);
            tapped.apply(Command::Tap {
                slot,
                tap: Some(tap),
            });
        }
        let (a, b) = (scripted(&mut plain), scripted(&mut tapped));
        assert!(a == b, "the taps changed the output");
        assert!(a.iter().any(|&v| v != 0.0));
    }

    #[test]
    fn a_new_delay_waits_until_the_line_is_silent() {
        let track = played(Kind::Memory, "t", 1.0, 60_000, 0);
        let mut from = 0;
        // While playing: kept for later.
        let mut core = delayed(&track, 0);
        core.apply(Command::Play { seq: 2 });
        heard(&mut core, 1_024, &mut from);
        core.apply(Command::OutputDelay { frames: 480 });
        heard(&mut core, 1_024, &mut from);
        assert_eq!(core.snapshot().output_delay, 0);
        // Paused at once: the last 480 frames and the fade still come out, then it applies.
        let (mut reference, mut changed) = (delayed(&track, 480), delayed(&track, 480));
        let (mut a, mut b) = (0, 0);
        for core in [&mut reference, &mut changed] {
            core.apply(Command::Play { seq: 2 });
        }
        heard(&mut reference, 2_048, &mut a);
        heard(&mut changed, 2_048, &mut b);
        reference.apply(Command::Pause { seq: 3 });
        changed.apply(Command::Pause { seq: 3 });
        changed.apply(Command::OutputDelay { frames: 0 });
        let tail = heard(&mut reference, 1_024, &mut a);
        assert_eq!(heard(&mut changed, 1_024, &mut b), tail);
        // The line (480 frames) and the fade (240) still sound.
        assert!(tail[2 * 720..].iter().all(|&v| v == 0.0) && tail.iter().any(|&v| v != 0.0));
        assert!(changed.snapshot().drained);
        // Applied at the next render, or at a Play that finds the line drained.
        changed.apply(Command::Play { seq: 4 });
        assert_eq!(changed.snapshot().output_delay, 0);
        let restarted = heard(&mut changed, 256, &mut b);
        assert!(restarted.iter().step_by(2).take(256).any(|&v| v != 0.0));
    }

    #[test]
    fn a_play_before_the_line_drains_cuts_nothing_and_the_delay_waits() {
        let track = played(Kind::Memory, "t", 1.0, 60_000, 0);
        let (mut reference, mut changed) = (delayed(&track, 480), delayed(&track, 480));
        let (mut a, mut b) = (0, 0);
        let mut runs = [Vec::new(), Vec::new()];
        for ((core, change), (from, run)) in [(&mut reference, false), (&mut changed, true)]
            .into_iter()
            .zip([&mut a, &mut b].into_iter().zip(&mut runs))
        {
            core.apply(Command::Play { seq: 2 });
            run.extend(heard(core, 2_048, from));
            core.apply(Command::Pause { seq: 3 });
            if change {
                core.apply(Command::OutputDelay { frames: 0 });
            }
            run.extend(heard(core, 256, from));
            core.apply(Command::Play { seq: 4 });
            run.extend(heard(core, 4_096, from));
        }
        assert!(runs[0] == runs[1], "the play cut the line");
        assert_eq!(changed.snapshot().output_delay, 480);
        changed.apply(Command::Pause { seq: 5 });
        heard(&mut changed, 2_048, &mut b);
        assert_eq!(changed.snapshot().output_delay, 0);
    }

    #[test]
    fn a_play_right_after_the_line_drains_applies_the_delay_first() {
        let track = played(Kind::Memory, "t", 1.0, 60_000, 0);
        let mut from = 0;
        let mut core = delayed(&track, 480);
        core.apply(Command::Play { seq: 2 });
        heard(&mut core, 2_048, &mut from);
        core.apply(Command::Pause { seq: 3 });
        core.apply(Command::OutputDelay { frames: 960 });
        let mut out = vec![0.0; 16 * 2];
        // Rendering stops in the callback where the line drains, before a new one settles it.
        while !core.snapshot().drained {
            core.render_heard(&mut out, from * 1_000_000_000 / u64::from(SR));
            from += 16;
        }
        assert_eq!(core.snapshot().output_delay, 480);
        core.apply(Command::Play { seq: 4 });
        assert_eq!(core.snapshot().output_delay, 960);
    }

    #[test]
    fn drained_is_published_once_the_line_is_empty() {
        let track = played(Kind::Memory, "t", 1.0, 60_000, 0);
        let mut from = 0;
        let mut core = delayed(&track, 480);
        assert!(core.snapshot().drained);
        core.apply(Command::Play { seq: 2 });
        assert!(!core.snapshot().drained);
        heard(&mut core, 2_048, &mut from);
        core.apply(Command::Pause { seq: 3 });
        heard(&mut core, 512, &mut from);
        assert!(
            !core.snapshot().drained,
            "the fade and the line are still sounding"
        );
        heard(&mut core, 512, &mut from);
        assert!(core.snapshot().drained);
    }

    #[test]
    fn the_taps_get_the_mix_before_the_delay() {
        let track = played(Kind::Memory, "t", 1.0, 60_000, 0);
        let mut core = delayed(&track, 480);
        let (tap, mut follower) = tap();
        core.apply(Command::Tap {
            slot: 1,
            tap: Some(tap),
        });
        let mut from = 0;
        let mut out = heard(&mut core, 512, &mut from);
        core.apply(Command::Play { seq: 2 });
        out.extend(heard(&mut core, 4_096, &mut from));
        core.apply(Command::Pause { seq: 3 });
        out.extend(heard(&mut core, 1_024, &mut from));
        let (marks, frames) = follower.drain_for_test();
        let mut next = 0;
        for (first, len, heard_at) in marks {
            assert_eq!(first, next, "the tap's frames run on, stopped or not");
            let due = 1e9 + (first + 480) as f64 * 1e9 / f64::from(SR);
            assert!((heard_at as f64 - due).abs() < 1e3, "{first}: {heard_at}");
            next += len as i64;
        }
        assert!(next as usize > out.len() / 2 - 32);
        for (n, frame) in frames.iter().enumerate().take(out.len() / 2 - 480) {
            assert_eq!(frame[0], out[(n + 480) * 2], "frame {n}");
        }
        assert!(frames.iter().any(|frame| frame[0] != 0.0));
    }

    #[test]
    fn two_tap_commands_in_one_callback_both_come_back() {
        let mut core = core();
        let (a, _fa) = tap();
        let (b, _fb) = tap();
        let (c, _fc) = tap();
        let ids = [a.dropped_frames(), b.dropped_frames()];
        let mut back = Vec::new();
        for command in [
            Command::Tap {
                slot: 0,
                tap: Some(a),
            },
            Command::Tap {
                slot: 0,
                tap: Some(b),
            },
            Command::Tap {
                slot: 1,
                tap: Some(c),
            },
            Command::Tap { slot: 0, tap: None },
        ] {
            core.apply(command);
            back.extend(core.take_released_taps());
        }
        assert_eq!(back.len(), 2);
        for (tap, id) in back.iter().zip(&ids) {
            assert!(Arc::ptr_eq(&tap.dropped_frames(), id));
        }
    }

    #[test]
    fn a_block_late_from_disk_is_silence_then_the_music_fades_back_in() {
        let (frames, late) = (4_096, 1_024);
        let memory = track("a", Some(counting(1.0, frames).into()), frames as i64, 0);
        let (_, ltc_heard) = music_and_ltc(&mut with_ltc(&memory), 2 * late);

        let source = Arc::new(Late {
            media: counting(1.0, frames),
            open: AtomicBool::new(false),
        });
        let streams = Arc::new(Streams::default());
        let stream = BlockStream::start(source.clone(), whole(frames), streams.clone()).unwrap();
        let stream = Arc::new(stream);
        let streamed = track("a", Some(Music::Stream(stream.clone())), frames as i64, 0);
        let mut core = with_ltc(&streamed);
        let (music, ltc) = music_and_ltc(&mut core, late);
        assert!(music.iter().all(|&v| v == 0.0));
        assert_eq!(
            core.snapshot().position,
            late as i64,
            "the transport kept going"
        );
        // One for each render that met a missing block.
        assert_eq!(streams.underruns(), (late / 256) as u64);

        source.open.store(true, Ordering::Release);
        wait("the blocks at the playhead", || stream.ready(late as i64));
        let (after, ltc_after) = music_and_ltc(&mut core, late);
        let ramp = core.ramp;
        let faded: Vec<f32> = (0..late)
            .map(|i| {
                let value = (late + 1 + i) as f32;
                if i < ramp {
                    value * (i as f32 / ramp as f32)
                } else {
                    value
                }
            })
            .collect();
        assert_eq!(after, faded);
        assert_eq!(streams.underruns(), (late / 256) as u64);
        // The LTC never noticed.
        assert_eq!([ltc, ltc_after].concat(), ltc_heard);
    }

    #[test]
    fn the_playhead_reaches_the_stream_while_stopped_too() {
        let frames = 4_096;
        let window = Window {
            block_frames: 64,
            ahead: 64,
            ahead_while_building: 64,
            behind: 0,
        };
        let stream = BlockStream::start(Arc::new(counting(1.0, frames)), window, Arc::default());
        let stream = Arc::new(stream.unwrap());
        let mut core = core();
        let a = track("a", Some(Music::Stream(stream.clone())), frames as i64, 0);
        load(&mut core, &a);
        core.apply(Command::Seek {
            seq: 2,
            position: 3_000,
        });
        core.render(&mut [0.0; 64]);
        wait("the blocks at the seek", || stream.ready(3_000));
    }

    #[test]
    fn play_next_without_music_waits_stopped() {
        for kind in KINDS {
            let mut core = core();
            load(&mut core, &played(kind, "a", 1.0, 1000, 0));
            next(&mut core, &track("b", None, 500, 480), EndAction::PlayNext);
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 2000, 256);
            assert!(heard[1000..].iter().all(|&v| v == 0.0), "{kind:?}");
            let snapshot = core.snapshot();
            assert_eq!(snapshot.status, Status::Stopped, "{kind:?}");
            assert_eq!(snapshot.position, -480, "{kind:?}");
            assert_eq!(snapshot.advances, 1, "{kind:?}");
        }
    }

    fn coming(core: &mut Core, track: &Arc<LoadedTrack>) {
        core.apply(Command::Next {
            track: Some(track.clone()),
            end: EndAction::PlayNext,
            coming: true,
        });
    }

    #[test]
    fn play_next_whose_music_comes_runs_on_into_it_and_takes_it_where_it_is() {
        let mut core = core();
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        coming(&mut core, &track("b", None, 2000, 0));
        core.apply(Command::Play { seq: 2 });
        let heard = left(&mut core, 1536, 256);
        assert!(heard[1000..].iter().all(|&v| v == 0.0));
        let snapshot = core.snapshot();
        assert_eq!(snapshot.status, Status::Playing);
        assert_eq!((snapshot.advances, snapshot.position), (1, 536));
        core.apply(Command::Attach {
            loads: 2,
            track: played(Kind::Memory, "b", 2001.0, 2000, 0),
        });
        let heard = left(&mut core, 512, 256);
        let ramp = core.ramp;
        assert_eq!(heard[0], 0.0);
        assert_eq!(heard[ramp..], counted(2537..=3048)[ramp..]);
    }

    #[test]
    fn a_load_after_running_on_into_a_coming_next_hands_its_late_music_back() {
        let mut core = core();
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        coming(&mut core, &track("b", None, 2000, 0));
        core.apply(Command::Play { seq: 2 });
        left(&mut core, 1280, 256);
        load(&mut core, &played(Kind::Memory, "c", 5001.0, 1000, 0));
        let late = played(Kind::Memory, "b", 2001.0, 2000, 0);
        let back = core.apply(Command::Attach {
            loads: 2,
            track: late.clone(),
        });
        assert!(back[0]
            .as_ref()
            .is_some_and(|track| Arc::ptr_eq(track, &late)));
        core.apply(Command::Play { seq: 3 });
        let heard = left(&mut core, 512, 256);
        let ramp = core.ramp;
        assert_eq!(heard[ramp..], counted(5001..=5512)[ramp..]);
    }

    #[test]
    fn a_coming_next_whose_music_never_comes_stops_at_its_end() {
        let mut core = core();
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        coming(&mut core, &track("b", None, 500, 0));
        core.apply(Command::Play { seq: 2 });
        left(&mut core, 1536, 256);
        let snapshot = core.snapshot();
        assert_eq!(snapshot.status, Status::Stopped);
        assert_eq!((snapshot.advances, snapshot.position), (1, 500));
    }

    #[test]
    fn a_coming_next_with_no_frames_waits_stopped_as_one_that_does_not_play() {
        let mut core = core();
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        coming(&mut core, &track("b", None, 0, 480));
        core.apply(Command::Play { seq: 2 });
        left(&mut core, 1256, 256);
        let snapshot = core.snapshot();
        assert_eq!(snapshot.status, Status::Stopped);
        assert_eq!((snapshot.advances, snapshot.position), (1, -480));
    }

    #[test]
    fn the_switch_hands_the_old_track_back() {
        for kind in KINDS {
            let mut core = core();
            let a = played(kind, "a", 1.0, 1000, 0);
            load(&mut core, &a);
            next(
                &mut core,
                &played(kind, "b", 2001.0, 500, 0),
                EndAction::PlayNext,
            );
            core.apply(Command::Play { seq: 2 });
            left(&mut core, 768, 256);
            assert!(core.take_released().is_none(), "{kind:?}");
            left(&mut core, 256, 256);
            let released = core.take_released().expect("A handed back");
            assert!(Arc::ptr_eq(&released, &a), "{kind:?}");
            assert!(core.take_released().is_none(), "{kind:?}");
        }
    }

    // A seek, a loop's wrap, then a pause whose fade-out crosses B.
    fn seek_wrap_and_pause(kind: Kind) -> Vec<f32> {
        let mut core = core();
        load(&mut core, &played(kind, "a", 1.0, 4_000, 0));
        core.apply(Command::Play { seq: 2 });
        let mut heard = left(&mut core, 768, 256);
        core.apply(Command::Seek {
            seq: 3,
            position: 3_000,
        });
        heard.extend(left(&mut core, 512, 256));
        core.apply(Command::Loop {
            loads: 0,
            span: Some((1_000, 3_600)),
        });
        heard.extend(left(&mut core, 512, 256));
        core.apply(Command::Seek {
            seq: 4,
            position: 3_500,
        });
        heard.extend(left(&mut core, 64, 64));
        core.apply(Command::Pause { seq: 5 });
        heard.extend(left(&mut core, 512, 256));
        heard
    }

    #[test]
    fn a_streamed_track_seeks_wraps_and_pauses_as_one_in_memory() {
        let memory = seek_wrap_and_pause(Kind::Memory);
        let ramp = Core::new(SR, 2).ramp;
        assert!(memory[768 + ramp] > 3_000.0);
        assert!(memory[1_280..1_792].contains(&1_001.0));
        // The fade-out runs from 3_564; 36 samples on it meets B and goes on from A.
        let tail = 1_856;
        assert!(memory[tail + 36] < memory[tail + 35] / 2.0);
        assert!(memory[tail + ramp..].iter().all(|&v| v == 0.0));
        assert_eq!(seek_wrap_and_pause(Kind::Stream), memory);
    }

    /// The frames in `hole` never read.
    struct Holed {
        media: Media,
        hole: std::ops::Range<u64>,
    }

    impl BlockSource for Holed {
        fn frames(&self) -> u64 {
            self.media.frames()
        }

        fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> io::Result<usize> {
            if self.hole.contains(&first) {
                return Err(io::Error::other("not there"));
            }
            self.media.read(first, out, scratch)
        }
    }

    #[test]
    fn a_seek_into_a_gap_while_fading_out_of_another_is_silent() {
        let (frames, hole) = (4_096, 1_024..2_048);
        let media = Media {
            sample_rate: SR,
            left: vec![0.5; frames].into_boxed_slice(),
            right: vec![0.5; frames].into_boxed_slice(),
        };
        let source = Arc::new(Holed {
            media,
            hole: hole.start as u64..hole.end as u64,
        });
        let stream = BlockStream::start(source, whole(frames), Arc::default()).unwrap();
        let read = |at: i64| stream.read(at, &mut [0.0], &mut [0.0]);
        wait("the blocks around the hole", || {
            [0, 1_023, 2_048, 4_095].into_iter().all(read)
        });
        let mut core = core();
        let stream = Music::Stream(Arc::new(stream));
        load(&mut core, &track("a", Some(stream), frames as i64, 0));
        core.apply(Command::Play { seq: 2 });
        left(&mut core, hole.start + 64, 64);
        core.apply(Command::Seek {
            seq: 3,
            position: 1_500,
        });
        assert!(left(&mut core, 256, 64).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn music_fades_out_into_a_block_late_from_disk() {
        let (frames, hole) = (4_096, 1_024..2_048);
        let level = 0.5;
        let media = Media {
            sample_rate: SR,
            left: vec![level; frames].into_boxed_slice(),
            right: vec![level; frames].into_boxed_slice(),
        };
        let source = Arc::new(Holed {
            media,
            hole: hole.start as u64..hole.end as u64,
        });
        let stream = BlockStream::start(source, whole(frames), Arc::default()).unwrap();
        let read = |at: i64| stream.read(at, &mut [0.0], &mut [0.0]);
        wait("the blocks around the hole", || {
            [0, 1_023, 2_048, 4_095].into_iter().all(read)
        });
        let stream = Music::Stream(Arc::new(stream));
        let mut core = core();
        load(&mut core, &track("a", Some(stream), frames as i64, 0));
        core.apply(Command::Play { seq: 2 });
        let heard = left(&mut core, 2_048, 256);
        let ramp = core.ramp;
        assert!(heard[ramp..hole.start].iter().all(|&v| v == level));
        let fading: Vec<f32> = (1..=ramp)
            .map(|done| level * ((ramp - done) as f32 / ramp as f32))
            .collect();
        assert_eq!(heard[hole.start..hole.start + ramp], fading[..]);
        assert!(heard[hole.start + ramp..].iter().all(|&v| v == 0.0));
    }

    fn constant(value: f32, len: usize) -> Media {
        Media {
            sample_rate: SR,
            left: vec![value; len].into_boxed_slice(),
            right: vec![value; len].into_boxed_slice(),
        }
    }

    fn slot(offset_samples: i64, gain_db: f64, muted: bool) -> SlotMix {
        SlotMix {
            offset_samples,
            gain_db,
            muted,
        }
    }

    /// Main music in memory with music in slot 2.
    fn with_aux(
        main: Media,
        aux: Option<Music>,
        main_gain_db: f64,
        mix: SlotMix,
    ) -> Arc<LoadedTrack> {
        let frames = main.left.len() as i64;
        Arc::new(LoadedTrack {
            id: "a".into(),
            media: Some(main.into()),
            frames,
            pre_roll: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            aux: [aux, None],
            mix: [slot(0, main_gain_db, false), mix, SlotMix::default()],
        })
    }

    fn playing(track: &Arc<LoadedTrack>) -> Core {
        let mut core = core();
        load(&mut core, track);
        core.apply(Command::Play { seq: 2 });
        core
    }

    #[test]
    fn aux_plays_at_position_minus_offset() {
        for kind in KINDS {
            for (offset, at, want) in [
                (1_000, 999, 0.0),
                (1_000, 1_000, 1.0),
                (1_000, 1_500, 501.0),
                (-1_000, 300, 1_301.0),
            ] {
                let aux = source(kind, counting(1.0, 3_000));
                let track = with_aux(
                    constant(0.0, 4_000),
                    Some(aux),
                    0.0,
                    slot(offset, 0.0, false),
                );
                let heard = left(&mut playing(&track), 2_000, 256);
                assert_eq!(heard[at], want, "{kind:?}, offset {offset}, at {at}");
            }
        }
    }

    #[test]
    fn aux_outside_its_range_is_silent() {
        for kind in KINDS {
            let aux = source(kind, counting(10_000.0, 1_000));
            let track = with_aux(counting(1.0, 4_000), Some(aux), 0.0, SlotMix::default());
            let heard = left(&mut playing(&track), 2_000, 256);
            assert_eq!(heard[500], 501.0 + 10_500.0, "{kind:?}");
            assert_eq!(heard[999], 1_000.0 + 10_999.0, "{kind:?}");
            assert_eq!(heard[1_000], 1_001.0, "{kind:?}");
            assert_eq!(heard[1_500], 1_501.0, "{kind:?}");
        }
    }

    #[test]
    fn slot_gain_and_mute() {
        let half = 10f32.powf(-6.0 / 20.0);
        for (mix, want) in [
            (slot(0, -6.0, false), half),
            (slot(0, -60.0, false), 0.0),
            (slot(0, -70.0, false), 0.0),
            (slot(0, 0.0, true), 0.0),
        ] {
            let aux = Some(constant(1.0, 4_000).into());
            let track = with_aux(constant(0.0, 4_000), aux, 0.0, mix);
            let heard = left(&mut playing(&track), 2_000, 256);
            assert!(
                (heard[1_000] - want).abs() < 1e-5,
                "{mix:?}: {}",
                heard[1_000]
            );
        }
        let track = with_aux(constant(1.0, 4_000), None, -6.0, SlotMix::default());
        let heard = left(&mut playing(&track), 2_000, 256);
        assert!((heard[1_000] - half).abs() < 1e-5, "main: {}", heard[1_000]);
    }

    #[test]
    fn gain_change_ramps() {
        let aux = Some(constant(1.0, 48_000).into());
        let track = with_aux(constant(0.0, 48_000), aux, 0.0, SlotMix::default());
        let mut core = playing(&track);
        left(&mut core, 1_024, 256);
        core.apply(Command::SlotMix {
            loads: 1,
            mix: [
                SlotMix::default(),
                slot(0, -60.0, false),
                SlotMix::default(),
            ],
        });
        let heard = left(&mut core, 1_024, 256);
        // 10 ms at 48 kHz.
        let ramp = 480;
        assert!(heard[0] > 0.99, "{}", heard[0]);
        assert!(
            heard[ramp / 2] > 0.4 && heard[ramp / 2] < 0.6,
            "{}",
            heard[ramp / 2]
        );
        assert!(heard[ramp..].iter().all(|&v| v == 0.0));
        for pair in heard[..=ramp].windows(2) {
            assert!(
                pair[1] <= pair[0] && pair[0] - pair[1] <= 1.0 / ramp as f32 + 1e-6,
                "{pair:?}"
            );
        }
    }

    #[test]
    fn loop_wraps_aux() {
        for kind in KINDS {
            let aux = source(kind, counting(1.0, 4_000));
            let track = with_aux(
                constant(0.0, 8_000),
                Some(aux),
                0.0,
                slot(2_000, 0.0, false),
            );
            let mut core = playing(&track);
            core.apply(Command::Loop {
                loads: 0,
                span: Some((1_000, 5_000)),
            });
            let heard = left(&mut core, 13_000, 256);
            let positions = (0..5_000).chain(1_000..5_000).chain(1_000..5_000);
            let expected: Vec<f32> = positions
                .map(|p| {
                    if (2_000..6_000).contains(&p) {
                        (p - 2_000 + 1) as f32
                    } else {
                        0.0
                    }
                })
                .collect();
            assert_eq!(heard, expected, "{kind:?}");
        }
    }

    #[test]
    fn play_next_carries_aux() {
        for kind in KINDS {
            // The first track's slot 2 is muted; the next one's is not.
            let a = with_aux(constant(0.0, 2_000), None, 0.0, slot(0, 0.0, true));
            let aux = source(kind, counting(1.0, 1_000));
            let b = with_aux(constant(0.0, 4_000), Some(aux), 0.0, slot(500, 0.0, false));
            let mut core = core();
            load(&mut core, &a);
            next(&mut core, &b, EndAction::PlayNext);
            core.apply(Command::Play { seq: 2 });
            let heard = left(&mut core, 4_000, 256);
            assert_eq!(heard[2_499], 0.0, "{kind:?}");
            assert_eq!(heard[2_500], 1.0, "{kind:?}");
            assert_eq!(heard[2_600], 101.0, "{kind:?}");
        }
    }

    #[test]
    fn one_source_underrun() {
        let frames = 4_096;
        let main = || counting(1.0, frames);
        let alone = with_aux(main(), None, 0.0, SlotMix::default());
        let (music_alone, ltc_alone) = music_and_ltc(&mut with_ltc(&alone), 2_048);
        let late = Arc::new(Late {
            media: constant(1.0, frames),
            open: AtomicBool::new(false),
        });
        let streams = Arc::new(Streams::default());
        let stream = BlockStream::start(late, whole(frames), streams.clone()).unwrap();
        let track = with_aux(
            main(),
            Some(Music::Stream(Arc::new(stream))),
            0.0,
            SlotMix::default(),
        );
        let mut core = with_ltc(&track);
        let (music, ltc) = music_and_ltc(&mut core, 2_048);
        assert_eq!(music, music_alone);
        assert_eq!(ltc, ltc_alone);
        assert_eq!(core.snapshot().position, 2_048);
        assert_eq!(streams.underruns(), 2_048 / 256);
    }

    fn holed(value: f32, frames: usize, hole: std::ops::Range<usize>) -> Music {
        let source = Arc::new(Holed {
            media: constant(value, frames),
            hole: hole.start as u64..hole.end as u64,
        });
        let stream = BlockStream::start(source, whole(frames), Arc::default()).unwrap();
        let read = |at: usize| stream.read(at as i64, &mut [0.0], &mut [0.0]);
        wait("the blocks around the hole", || {
            [0, hole.start - 1, hole.end, frames - 1]
                .into_iter()
                .all(read)
        });
        Music::Stream(Arc::new(stream))
    }

    #[test]
    fn aux_fades_into_a_block_late_from_disk_and_out_of_it() {
        let aux = holed(0.5, 4_096, 1_024..2_048);
        let track = with_aux(constant(0.0, 4_096), Some(aux), 0.0, SlotMix::default());
        let heard = left(&mut playing(&track), 3_072, 256);
        let step = 0.5 / 240.0 + 1e-6;
        for (at, pair) in heard.windows(2).enumerate() {
            assert!((pair[1] - pair[0]).abs() <= step, "at {at}: {pair:?}");
        }
        assert_eq!(heard[1_500], 0.0);
        assert_eq!(heard[3_000], 0.5);
    }

    #[test]
    fn a_gap_in_the_main_music_leaves_the_aux_as_it_was() {
        let main = holed(0.25, 4_096, 1_024..2_048);
        let track = Arc::new(LoadedTrack {
            id: "a".into(),
            media: Some(main),
            frames: 4_096,
            pre_roll: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            aux: [Some(constant(0.5, 4_096).into()), None],
            mix: [SlotMix::default(); 3],
        });
        let heard = left(&mut playing(&track), 2_048, 256);
        let ramp = 240;
        assert!(
            heard[1_024 + ramp..2_048].iter().all(|&v| v == 0.5),
            "{:?}",
            &heard[1_024 + ramp..1_024 + ramp + 300]
        );
    }

    #[test]
    fn a_slot_attached_while_playing_waits_for_its_block_untold_and_fades_in() {
        let streams = Arc::new(Streams::default());
        let source = Arc::new(Holed {
            media: constant(0.5, 4_096),
            hole: 0..1_024,
        });
        let stream = BlockStream::start(source, whole(4_096), streams.clone()).unwrap();
        wait("the blocks after the hole", || {
            stream.read(1_024, &mut [0.0], &mut [0.0])
        });
        let track = with_aux(constant(0.0, 4_096), None, 0.0, SlotMix::default());
        let mut core = playing(&track);
        left(&mut core, 512, 256);
        let attached = with_aux(
            constant(0.0, 4_096),
            Some(Music::Stream(Arc::new(stream))),
            0.0,
            SlotMix::default(),
        );
        core.apply(Command::Attach {
            loads: 1,
            track: attached,
        });
        let heard = left(&mut core, 1_024, 256);
        assert_eq!(streams.underruns(), 0);
        assert!(heard[..512].iter().all(|&v| v == 0.0));
        let ramp = 240;
        let rising: Vec<f32> = (0..ramp)
            .map(|done| 0.5 * done as f32 / ramp as f32)
            .collect();
        assert_eq!(heard[512..512 + ramp], rising[..]);
        assert!(heard[512 + ramp..].iter().all(|&v| v == 0.5));
    }

    #[test]
    fn a_run_on_at_the_end_does_not_start_the_track_again() {
        let mut core = core();
        load(
            &mut core,
            &with_aux(constant(0.5, 48_000), None, 0.0, SlotMix::default()),
        );
        core.apply(Command::Seek {
            seq: 2,
            position: 48_000,
        });
        let before = core.snapshot().generation;
        core.apply(Command::RunOn { seq: 3 });
        left(&mut core, 1_024, 256);
        let snapshot = core.snapshot();
        assert_eq!(snapshot.position, 48_000, "started again");
        assert_ne!(snapshot.status, Status::Playing);
        assert!(snapshot.generation > before, "never ran on");
    }

    #[test]
    fn a_run_on_at_the_end_returns_to_the_start_of_the_track() {
        let mut core = core();
        load(
            &mut core,
            &with_aux(constant(0.5, 48_000), None, 0.0, SlotMix::default()),
        );
        core.apply(Command::ReturnToStart {
            seq: 2,
            enabled: true,
        });
        core.apply(Command::Seek {
            seq: 3,
            position: 48_000,
        });
        core.apply(Command::RunOn { seq: 4 });
        left(&mut core, 1_024, 256);
        assert_eq!(core.snapshot().position, 0, "parked short of the end");
    }

    #[test]
    fn attached_music_comes_in_with_the_ramp() {
        let with_music = with_aux(constant(0.5, 48_000), None, 0.0, SlotMix::default());
        let muted = Arc::new(LoadedTrack {
            id: "a".into(),
            media: None,
            frames: 48_000,
            pre_roll: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        });
        let mut core = core();
        load(&mut core, &muted);
        core.apply(Command::Play { seq: 2 });
        assert_eq!(
            core.snapshot().status,
            Status::Stopped,
            "a Play needs music"
        );
        core.apply(Command::RunOn { seq: 3 });
        assert_eq!(core.snapshot().status, Status::Playing);
        assert!(left(&mut core, 1_024, 256).iter().all(|&v| v == 0.0));
        core.apply(Command::Attach {
            loads: 1,
            track: with_music.clone(),
        });
        let heard = left(&mut core, 512, 256);
        let ramp = 240;
        let rising: Vec<f32> = (0..ramp)
            .map(|done| 0.5 * done as f32 / ramp as f32)
            .collect();
        assert_eq!(heard[..ramp], rising[..]);
        assert!(heard[ramp..].iter().all(|&v| v == 0.5));
        core.apply(Command::Attach {
            loads: 1,
            track: with_music,
        });
        assert!(left(&mut core, 256, 256).iter().all(|&v| v == 0.5));
    }

    #[test]
    fn music_attached_with_a_pause_after_a_silent_run_stays_silent() {
        let with_music = with_aux(constant(0.5, 48_000), None, 0.0, SlotMix::default());
        let muted = Arc::new(LoadedTrack {
            id: "a".into(),
            media: None,
            frames: 48_000,
            pre_roll: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            aux: [None, None],
            mix: [SlotMix::default(); 3],
        });
        let mut core = core();
        load(&mut core, &muted);
        core.apply(Command::RunOn { seq: 2 });
        left(&mut core, 1_024, 256);
        core.apply(Command::Pause { seq: 3 });
        core.apply(Command::Attach {
            loads: 1,
            track: with_music,
        });
        let heard = left(&mut core, 512, 256);
        assert!(heard.iter().all(|&v| v == 0.0), "{:?}", &heard[..16]);
    }

    #[test]
    fn a_slot_attached_while_playing_that_never_reads_is_told_after_a_second() {
        let streams = Arc::new(Streams::default());
        let never = Arc::new(Late {
            media: constant(0.5, 96_000),
            open: AtomicBool::new(false),
        });
        let stream = BlockStream::start(never, whole(96_000), streams.clone()).unwrap();
        let track = with_aux(constant(0.0, 96_000), None, 0.0, SlotMix::default());
        let mut core = playing(&track);
        left(&mut core, 512, 256);
        let attached = with_aux(
            constant(0.0, 96_000),
            Some(Music::Stream(Arc::new(stream))),
            0.0,
            SlotMix::default(),
        );
        core.apply(Command::Attach {
            loads: 1,
            track: attached,
        });
        left(&mut core, 47_872, 256);
        assert_eq!(streams.underruns(), 0);
        left(&mut core, 512, 256);
        assert!(streams.underruns() > 0);
    }

    #[test]
    fn an_offset_moved_while_playing_fades_through_silence() {
        let aux = Some(constant(1.0, 48_000).into());
        let track = with_aux(constant(0.0, 48_000), aux, 0.0, SlotMix::default());
        let mut core = playing(&track);
        left(&mut core, 1_024, 256);
        core.apply(Command::SlotMix {
            loads: 1,
            mix: [
                SlotMix::default(),
                slot(-2_000, 0.0, false),
                SlotMix::default(),
            ],
        });
        let heard = left(&mut core, 1_024, 256);
        let ramp = 480;
        for pair in heard.windows(2) {
            assert!(
                (pair[1] - pair[0]).abs() <= 1.0 / ramp as f32 + 1e-6,
                "{pair:?}"
            );
        }
        assert_eq!(heard[ramp - 1], 0.0);
        assert_eq!(heard[ramp], 1.0 / ramp as f32);
        assert_eq!(heard[2 * ramp - 1], 1.0);
        assert_eq!(core.slots[1].offset, -2_000);
    }

    #[test]
    fn the_first_sample_after_an_offset_move_reads_at_the_new_offset() {
        let aux = Some(counting(0.0, 48_000).into());
        let track = with_aux(constant(0.0, 48_000), aux, 0.0, SlotMix::default());
        let mut core = playing(&track);
        left(&mut core, 1_024, 256);
        core.apply(Command::SlotMix {
            loads: 1,
            mix: [
                SlotMix::default(),
                slot(-2_000, 0.0, false),
                SlotMix::default(),
            ],
        });
        let heard = left(&mut core, 1_024, 256);
        let ramp = 480;
        let at = |i: usize| (1_024 + i + 2_000) as f32;
        assert_eq!(heard[ramp], at(ramp) / ramp as f32);
        assert_eq!(heard[2 * ramp - 1], at(2 * ramp - 1));
    }

    /// A line running on, landed at A + 100 and heard 200 samples (4 ms) earlier than meant,
    /// as the silent clock's tick may make it: from `came`.
    fn landed_just_past_a(came: i64) -> i64 {
        let track = played(Kind::Memory, "t", 1.0, 30_000, 0);
        let mut core = core();
        load(&mut core, &track);
        core.apply(Command::Loop {
            loads: 1,
            span: Some((10_000, 20_000)),
        });
        core.apply(Command::Play { seq: 2 });
        let meant = 1_000_000_000;
        core.apply(Command::SeekHeard {
            seq: 3,
            position: 10_100,
            heard_at: meant,
            came: Some(came),
            stood: false,
        });
        core.land_seek(meant - 200 * 1_000_000_000 / u64::from(SR));
        core.snapshot().position
    }

    #[test]
    fn a_line_that_came_into_the_loop_from_before_a_lands_back_short_of_a() {
        assert_eq!(landed_just_past_a(9_000), 9_900);
    }

    #[test]
    fn a_line_that_came_round_the_loop_lands_back_near_b() {
        assert_eq!(landed_just_past_a(12_000), 19_900);
    }

    /// A Play landed on a line with no past at 10 000, heard `by` samples off when meant.
    fn landed_off_a_line(stood: bool, by: i64) -> i64 {
        let track = played(Kind::Memory, "t", 1.0, 30_000, 0);
        let mut core = core();
        load(&mut core, &track);
        core.apply(Command::Play { seq: 2 });
        let meant: u64 = 1_000_000_000;
        core.apply(Command::SeekHeard {
            seq: 3,
            position: 10_000,
            heard_at: meant,
            came: None,
            stood,
        });
        let off = by.unsigned_abs() * 1_000_000_000 / u64::from(SR);
        core.land_seek(if by < 0 { meant - off } else { meant + off });
        core.snapshot().position
    }

    #[test]
    fn a_play_off_a_line_that_stood_heard_early_starts_where_it_stood() {
        assert_eq!(landed_off_a_line(true, -200), 10_000);
    }

    #[test]
    fn a_play_off_a_line_that_stood_heard_late_lands_on_by_as_much() {
        assert_eq!(landed_off_a_line(true, 300), 10_300);
    }

    #[test]
    fn a_line_with_no_past_heard_early_lands_back_by_as_much() {
        assert_eq!(landed_off_a_line(false, -200), 9_800);
    }

    /// Track "a" of 1000 samples landed 300 on from 900, 100 short of its end, as the device
    /// it ran on is heard later than meant; `then` comes after it.
    fn landed_past_the_end(core: Core, then: Option<Arc<LoadedTrack>>, end: EndAction) -> Core {
        landed_past_the_end_with(core, then, end, false)
    }

    fn landed_past_the_end_with(
        mut core: Core,
        then: Option<Arc<LoadedTrack>>,
        end: EndAction,
        coming: bool,
    ) -> Core {
        load(&mut core, &played(Kind::Memory, "a", 1.0, 1000, 0));
        core.apply(Command::Next {
            track: then,
            end,
            coming,
        });
        core.apply(Command::Play { seq: 2 });
        let meant = 1_000_000_000;
        core.apply(Command::SeekHeard {
            seq: 3,
            position: 900,
            heard_at: meant,
            came: Some(900),
            stood: false,
        });
        core.land_seek(meant + 300 * 1_000_000_000 / u64::from(SR));
        core
    }

    fn stands(core: &Core) -> (u64, i64) {
        let snapshot = core.snapshot();
        (snapshot.advances, snapshot.position)
    }

    /// The next track goes on 200 samples in, where playing through would be.
    #[test]
    fn a_landing_past_the_end_goes_on_into_the_next_track_by_as_much() {
        let b = played(Kind::Memory, "b", 2001.0, 1000, 0);
        let mut core = landed_past_the_end(core(), Some(b), EndAction::PlayNext);
        assert_eq!(stands(&core), (1, 200));
        let heard = left(&mut core, 400, 100);
        // The first sound of the line on the new device fades in, as any landing does.
        let ramp = core.ramp;
        assert_eq!(heard[0], 0.0);
        assert_eq!(heard[ramp..], counted(2201..=2600)[ramp..]);
        assert_eq!(stands(&core), (1, 600));
    }

    #[test]
    fn a_landing_past_the_end_goes_on_into_a_next_whose_music_comes() {
        let b = track("b", None, 1000, 0);
        let core = landed_past_the_end_with(core(), Some(b), EndAction::PlayNext, true);
        assert_eq!(stands(&core), (1, 200));
        assert_eq!(core.snapshot().status, Status::Playing);
    }

    #[test]
    fn a_landing_past_the_end_goes_on_into_the_next_pre_roll() {
        let b = played(Kind::Memory, "b", 2001.0, 500, 480);
        let core = landed_past_the_end(core(), Some(b), EndAction::PlayNext);
        assert_eq!(stands(&core), (1, -280));
    }

    #[test]
    fn a_landing_past_the_next_track_too_stands_at_its_end() {
        let b = played(Kind::Memory, "b", 2001.0, 100, 0);
        let core = landed_past_the_end(core(), Some(b), EndAction::PlayNext);
        assert_eq!(stands(&core), (1, 100));
    }

    #[test]
    fn a_landing_past_the_end_with_no_play_next_stands_at_the_end() {
        let b = played(Kind::Memory, "b", 2001.0, 500, 0);
        let stopped = landed_past_the_end(core(), Some(b.clone()), EndAction::Stop);
        assert_eq!(stands(&stopped), (0, 1000));
        let advanced = landed_past_the_end(core(), Some(b.clone()), EndAction::Advance);
        assert_eq!(stands(&advanced), (0, 1000));
        let last = landed_past_the_end(core(), None, EndAction::PlayNext);
        assert_eq!(stands(&last), (0, 1000));
        let mut held = core();
        held.apply(Command::HoldAtEnd(true));
        assert_eq!(
            stands(&landed_past_the_end(held, Some(b), EndAction::PlayNext)),
            (0, 1000)
        );
    }

    #[test]
    fn a_landing_past_the_end_into_a_track_with_no_music_waits_at_its_start() {
        let b = track("b", None, 500, 0);
        let mut core = landed_past_the_end(core(), Some(b), EndAction::PlayNext);
        left(&mut core, 100, 100);
        assert_eq!(stands(&core), (1, 0));
        assert_eq!(core.snapshot().status, Status::Stopped);
    }
}
