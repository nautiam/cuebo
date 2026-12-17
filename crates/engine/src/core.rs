//! The transport and what it sounds like: music and LTC, rendered from the sample counter.
//! Runs on the audio thread, so nothing in `apply` or `render` allocates, locks or frees.

use std::sync::Arc;

use timecode::ltc::{dbfs_to_amplitude, render_ltc, DEFAULT_LTC_LEVEL_DBFS};
use timecode::{frame_at_sample, sample_at_frame, FrameRate};

use crate::block_stream::BlockStream;
use crate::media::Media;
use crate::meter::Meter;
use crate::route::{default_routing, mix, ChannelSource, MAX_CHANNELS};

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
    /// The main slot first; its offset and mute are not used.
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
    Pause {
        seq: u64,
    },
    Seek {
        seq: u64,
        position: i64,
    },
    ReturnToStart {
        seq: u64,
        enabled: bool,
    },
    /// The track to go on to at the end; a `Load` clears it. Its media may still be decoding.
    Next {
        track: Option<Arc<LoadedTrack>>,
        end: EndAction,
    },
    /// New timing for the current track, same music: LTC follows from the next frame edge and
    /// the music goes on. Handed back unused when another track is current.
    Retime {
        track: Arc<LoadedTrack>,
    },
    Routing([ChannelSource; MAX_CHANNELS]),
    Gains {
        music: f32,
        ltc: f32,
    },
    /// A pause the engine decides on itself (the device went away); `seq` stays.
    Halt,
    /// New volumes and offsets for the current track's slots, ramped in.
    SlotMix {
        mix: [SlotMix; 3],
    },
    /// Engine samples A and B of the current track; at B it goes back to A. A load or the
    /// switch to the next track ends it. `loads`: the number of the track it is for, as the
    /// `Renderer` counts them; it drops a loop sent for another. A `Core` does not look at it.
    Loop {
        loads: u64,
        span: Option<(i64, i64)>,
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
}

/// The jumps one `render` remembers; the time map keeps one more anchor, the callback's own.
pub const MAX_WRAPS: usize = 15;

/// A jump from B to A: how many frames into the out of `render`, and the transport after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wrap {
    pub frames: usize,
    pub position: i64,
    pub generation: u64,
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
    /// The track a switch left, until the audio side hands it back.
    released: Option<Arc<LoadedTrack>>,
    advances: u64,
    status: Status,
    position: i64,
    seq: u64,
    generation: u64,
    return_to_start: bool,
    started_from: i64,
    routes: [ChannelSource; MAX_CHANNELS],
    music_target: f32,
    music_gain: f32,
    ltc_gain: f32,
    ramp: usize,
    faded_in: usize,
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
            advances: 0,
            status: Status::Stopped,
            position: 0,
            seq: 0,
            generation: 0,
            return_to_start: false,
            started_from: 0,
            routes,
            music_target: 1.0,
            music_gain: 1.0,
            ltc_gain: dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS),
            ramp,
            faded_in: ramp,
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
        }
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
        }
    }

    pub fn engine_rate(&self) -> u32 {
        self.rate
    }

    /// The jumps from B to A in the last `render`, in order; with a loop so short that there
    /// were more than `MAX_WRAPS`, the last ones.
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
        match command {
            Command::Load { seq, track } => {
                self.seq = seq;
                let old = std::mem::replace(&mut self.track, track);
                self.tail = None;
                self.status = Status::Stopped;
                self.position = self.first();
                self.started_from = self.position;
                self.generation += 1;
                self.loop_span = None;
                return [old, self.next.take()];
            }
            Command::Next { track, end } => {
                self.end = end;
                return [std::mem::replace(&mut self.next, track), None];
            }
            Command::Play { seq } => {
                self.seq = seq;
                self.play();
            }
            Command::Pause { seq } => {
                self.seq = seq;
                self.pause();
            }
            Command::Halt => self.pause(),
            Command::Seek { seq, position } => {
                self.seq = seq;
                self.position = position.clamp(self.first(), self.last());
                self.started_from = self.position;
                self.generation += 1;
                if self.status == Status::Playing {
                    self.restart_sound();
                }
            }
            Command::ReturnToStart { seq, enabled } => {
                self.seq = seq;
                self.return_to_start = enabled;
            }
            Command::Retime { track } => {
                if !self
                    .track
                    .as_ref()
                    .is_some_and(|current| current.id == track.id)
                {
                    return [Some(track), None];
                }
                let old = self.track.replace(track);
                if self.status == Status::Playing {
                    self.ltc_from = self.next_frame_edge();
                }
                self.loop_span = self.loop_span.and_then(|(a, b)| self.fit_loop(a, b));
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
            Command::SlotMix { .. } => {}
        }
        [None, None]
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
        if !plays || self.status == Status::Playing {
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

    // At the end of the track, with a next one set: carry on into it, or wait at its start.
    fn switch(&mut self) -> bool {
        if self.end == EndAction::Stop || self.next.is_none() {
            return false;
        }
        let next = self.next.take();
        // Freed here, a track left in the slot would be dropped on the audio thread.
        debug_assert!(self.released.is_none());
        self.released = std::mem::replace(&mut self.track, next);
        self.loop_span = None;
        self.advances += 1;
        self.generation += 1;
        self.position = self.first();
        self.started_from = self.position;
        let plays = self.track.as_ref().is_some_and(|track| track.plays());
        if self.end == EndAction::PlayNext && plays {
            // No fade-in: the next track starts as written, right after the last one.
            self.faded_in = self.ramp;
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

    /// `out` is interleaved, its length a multiple of the device's channel count.
    pub fn render(&mut self, out: &mut [f32]) {
        let channels = self.channels;
        // A partial frame at the end has no channel to belong to: silence.
        let whole = out.len() / channels * channels;
        let (out, partial) = out.split_at_mut(whole);
        partial.fill(0.0);
        self.wrap_count = 0;
        self.missed = false;
        if let Some(Music::Stream(stream)) = self.track.as_ref().and_then(|t| t.media.as_ref()) {
            stream.set_playhead(
                self.tail
                    .as_ref()
                    .map_or(self.position, |tail| tail.position),
            );
        }
        let mut base = 0;
        for chunk in out.chunks_mut(BLOCK_FRAMES * channels) {
            let n = chunk.len() / channels;
            self.left[..n].fill(0.0);
            self.right[..n].fill(0.0);
            self.ltc[..n].fill(0.0);
            if self.status == Status::Playing {
                let mut done = 0;
                while done < n && self.status == Status::Playing {
                    done += self.render_playing(done, n - done);
                    if std::mem::take(&mut self.wrapped) {
                        self.wraps[self.wrap_count % MAX_WRAPS] = Wrap {
                            frames: base + done,
                            position: self.position,
                            generation: self.generation,
                        };
                        self.wrap_count += 1;
                    }
                }
            } else {
                self.render_tail(n);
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
                    if !fresh && self.faded_in > 0 {
                        self.fading_out = self.ramp;
                    }
                    for i in from..to {
                        let level = self.next_gain() * self.fade_in_level(self.faded_in);
                        self.faded_in = (self.faded_in + 1).min(self.ramp);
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
                        // What comes after the gap fades in, as after a seek.
                        self.faded_in = 0;
                        self.note_miss(music);
                    }
                    done += run;
                }
            }
            None => self.faded_in = (self.faded_in + active).min(self.ramp),
        }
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
        if ended && !self.switch() {
            let frames = self.last();
            self.stop(Status::Stopped, frames);
        }
        active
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
            let (l, r) = (l[0], r[0]);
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
}
