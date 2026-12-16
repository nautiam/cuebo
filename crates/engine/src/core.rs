//! The transport and what it sounds like: music and LTC, rendered from the sample counter.
//! Runs on the audio thread, so nothing in `apply` or `render` allocates, locks or frees.

use std::sync::Arc;

use timecode::ltc::{dbfs_to_amplitude, render_ltc, DEFAULT_LTC_LEVEL_DBFS};
use timecode::{frame_at_sample, sample_at_frame, FrameRate};

use crate::media::Media;
use crate::route::{default_routing, mix, ChannelSource, MAX_CHANNELS};

/// A device buffer is rendered in blocks of at most this many frames.
const BLOCK_FRAMES: usize = 8192;

/// A track ready to play; every position is in engine samples, 0 being the first of the music.
pub struct LoadedTrack {
    pub id: String,
    pub media: Option<Arc<Media>>,
    pub frames: i64,
    pub pre_roll: i64,
    pub rate: FrameRate,
    pub offset_frames: u64,
}

impl LoadedTrack {
    fn plays(&self) -> bool {
        self.media.is_some() && self.frames > 0
    }
}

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
    Routing([ChannelSource; MAX_CHANNELS]),
    Gains {
        music: f32,
        ltc: f32,
    },
    /// A pause the engine decides on itself (the device went away); `seq` stays.
    Halt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub seq: u64,
    pub status: Status,
    pub position: i64,
    /// Goes up at every break in the sound: load, play, seek, pause, the end.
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
    left: Vec<f32>,
    right: Vec<f32>,
    ltc: Vec<f32>,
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
            left: vec![0.0; BLOCK_FRAMES],
            right: vec![0.0; BLOCK_FRAMES],
            ltc: vec![0.0; BLOCK_FRAMES],
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            seq: self.seq,
            status: self.status,
            position: self.position,
            generation: self.generation,
        }
    }

    /// Hands back the track a `Load` replaced, to be dropped away from the audio thread.
    pub fn apply(&mut self, command: Command) -> Option<Arc<LoadedTrack>> {
        match command {
            Command::Load { seq, track } => {
                self.seq = seq;
                let old = std::mem::replace(&mut self.track, track);
                self.tail = None;
                self.status = Status::Stopped;
                self.position = self.first();
                self.started_from = self.position;
                self.generation += 1;
                return old;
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
            Command::Routing(routes) => self.routes = routes,
            Command::Gains { music, ltc } => {
                self.music_target = music;
                self.ltc_gain = ltc;
            }
        }
        None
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
        self.ltc_from = match &self.track {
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
        };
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
        for chunk in out.chunks_mut(BLOCK_FRAMES * channels) {
            let n = chunk.len() / channels;
            self.left[..n].fill(0.0);
            self.right[..n].fill(0.0);
            self.ltc[..n].fill(0.0);
            if self.status == Status::Playing {
                self.render_playing(n);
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
        }
    }

    // The track is taken out and put back so that it can be read while `self` changes,
    // with no reference count touched on the audio thread.
    fn render_playing(&mut self, n: usize) {
        let Some(track) = self.track.take() else {
            return;
        };
        let active = (track.frames - self.position).clamp(0, n as i64) as usize;
        if let Some(media) = &track.media {
            for i in 0..active {
                let (l, r) = sample(media, self.position + i as i64);
                let level = self.next_gain() * self.fade_in_level(self.faded_in + i);
                self.left[i] = l * level;
                self.right[i] = r * level;
            }
        }
        self.faded_in = (self.faded_in + active).min(self.ramp);
        let skip = (self.ltc_from - self.position).clamp(0, active as i64) as usize;
        if skip < active && self.ltc_gain != 0.0 {
            render_ltc(
                &mut self.ltc[skip..active],
                self.position + skip as i64,
                track.offset_frames,
                self.rate,
                track.rate,
                self.ltc_gain,
            );
        }
        self.position += active as i64;
        if self.position >= track.frames {
            self.stop(Status::Stopped, track.frames);
        }
        self.track = Some(track);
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
        for i in 0..n {
            let Some(tail) = self.tail.as_mut() else {
                break;
            };
            let level = tail.level * (ramp - tail.done) as f32 / ramp as f32;
            let (l, r) = sample(media, tail.position);
            tail.position += 1;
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

fn sample(media: &Media, position: i64) -> (f32, f32) {
    match usize::try_from(position) {
        Ok(at) if at < media.left.len() => (media.left[at], media.right[at]),
        _ => (0.0, 0.0),
    }
}
