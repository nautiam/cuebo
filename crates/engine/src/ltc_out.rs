//! LTC on a device other than the music's, timed by the music device's clock. Each callback
//! asks when its samples are heard, finds the music position heard then, and plays the LTC
//! of that position; drift between the two clocks is taken up by slipping one whole sample.

use std::sync::Arc;

use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use timecode::ltc::{dbfs_to_amplitude, render_ltc, DEFAULT_LTC_LEVEL_DBFS};
use timecode::{frame_at_sample, sample_at_frame, FrameRate};

use crate::meter::Meter;
use crate::route::{ChannelSource, MAX_CHANNELS};
use crate::slot_follow::{FollowStats, Follower};
use crate::timemap::{Anchor, Smoother, TimeMap};

const COMMANDS: usize = 64;
const SCRATCH: usize = 1024;
/// Followers sent and not yet handed back may not pass this: none is freed on the audio thread.
pub const FOLLOWER_RETURNS: usize = 4;
/// The follower renders in parts of this many frames, its `max_block`.
pub const MUSIC_PART: usize = 512;
/// Past this, in samples of this device, the LTC jumps instead of slipping.
const JUMP_SAMPLES: f64 = 2_000.0;
/// A device timestamp this far off its line is a jump (an xrun), not jitter.
const CLOCK_JUMP_NANOS: f64 = 20e6;

// Positions are in engine samples of the music device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LtcTrack {
    pub rate: FrameRate,
    /// The timecode frame at the track's sample 0.
    pub origin: u64,
    pub end: i64,
}

/// The track set to follow, from the load number the music device plays it at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LtcNext {
    pub track: LtcTrack,
    pub from: u64,
    /// Sent more than once, the music device may play it at any number from `from` to this.
    pub last: u64,
    pub first: i64,
    /// The music carries on into it; otherwise it stops at the end.
    pub plays: bool,
}

impl LtcNext {
    fn is_at(&self, loads: u64) -> bool {
        (self.from..=self.last).contains(&loads)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LtcFeed {
    pub engine_rate: u32,
    pub track: Option<LtcTrack>,
    pub loads: u64,
    pub next: Option<LtcNext>,
}

impl LtcFeed {
    fn track_of(&self, loads: u64) -> Option<(LtcTrack, Option<Option<LtcNext>>)> {
        if loads == self.loads {
            let next = self.next.filter(|next| next.from > loads);
            return self.track.map(|track| (track, Some(next)));
        }
        let next = self.next.filter(|next| next.is_at(loads))?;
        Some((next.track, None))
    }
}

pub enum LtcCommand {
    Feed(LtcFeed),
    Gain(f32),
    Routing([ChannelSource; MAX_CHANNELS]),
    /// Positive: the LTC and the music are heard later than slot 1.
    DelayMs(i32),
    /// Slot 1's music, followed; the one it had goes back.
    Follower(Option<Box<Follower>>),
    /// Fades the follower's music in or out; it keeps tracking either way.
    Music(bool),
    /// Slot 1 on a new clock: its map, with a `Feed` for it right after.
    Clock(Arc<TimeMap>),
}

pub struct LtcControl {
    commands: HeapProd<LtcCommand>,
    returns: HeapCons<Box<Follower>>,
    stats: Arc<FollowStats>,
    /// Sent and not handed back yet: never more than the return queue holds.
    followers_out: usize,
}

impl LtcControl {
    /// False when the queue is full, or a follower would have no room to come back.
    pub fn send(&mut self, command: LtcCommand) -> bool {
        let carries = matches!(command, LtcCommand::Follower(Some(_)));
        if carries && self.followers_out >= FOLLOWER_RETURNS {
            return false;
        }
        let sent = self.commands.try_push(command).is_ok();
        self.followers_out += usize::from(sent && carries);
        sent
    }

    pub fn take_returned(&mut self) -> Option<Box<Follower>> {
        let follower = self.returns.try_pop()?;
        self.followers_out = self.followers_out.saturating_sub(1);
        Some(follower)
    }

    pub fn stats(&self) -> Arc<FollowStats> {
        self.stats.clone()
    }
}

#[derive(Clone, Copy)]
struct Segment {
    music: Smoother,
    generation: u64,
    loads: u64,
    playing: bool,
    from_nanos: f64,
    /// The LTC sounds from this music sample on: a frame edge, as on the music device.
    ltc_from: i64,
    /// Unbroken LTC: moving on to the next track keeps it.
    line: u64,
    /// B of the loop the music plays: it goes no further until it jumps back.
    loop_end: Option<i64>,
    track: Option<LtcTrack>,
    next: Option<LtcNext>,
    /// Of the core it follows: the one before a new clock may run at another rate.
    engine_rate: u32,
}

impl Segment {
    fn refresh(&mut self, feed: &LtcFeed) {
        if let Some((track, next)) = feed.track_of(self.loads) {
            self.track = Some(track);
            if let Some(next) = next {
                self.next = next;
            }
        }
    }

    fn locate(&self, nanos: f64) -> Option<(u64, f64, LtcTrack)> {
        let engine_rate = self.engine_rate;
        if !self.playing || nanos < self.from_nanos {
            return None;
        }
        let track = self.track?;
        let position = self.music.exact_position_at(nanos.max(0.0) as u64);
        if position < self.ltc_from as f64 {
            return None;
        }
        if position < track.end as f64 {
            return Some((self.loads, position, track));
        }
        let next = self.next.filter(|next| next.plays)?;
        let into = next.first as f64 + (position - track.end as f64);
        if into < frame_edge(next.first, next.track.rate, engine_rate) as f64 {
            return None;
        }
        Some((next.from, into, next.track))
    }
}

#[derive(Clone, Copy)]
struct Counter {
    line: u64,
    loads: u64,
    next: i64,
    /// Silent before this sample, so a start mid-frame waits for the frame's edge.
    sound_from: i64,
}

/// Runs in the callback of the LTC device: no allocation, no lock.
pub struct LtcRenderer {
    commands: HeapCons<LtcCommand>,
    map: Arc<TimeMap>,
    sample_rate: u32,
    channels: usize,
    feed: Option<LtcFeed>,
    gain: f32,
    routes: [ChannelSource; MAX_CHANNELS],
    delay_nanos: f64,
    own: Smoother,
    own_breaks: u64,
    written: i64,
    current: Option<Segment>,
    /// Still heard up to the given time, when the current segment began on a break.
    previous: Option<(Segment, f64)>,
    /// `previous` is a line of another core's clock, numbered as that core's feed was.
    previous_elsewhere: bool,
    /// A new clock: Some(false) until its feed comes, Some(true) till its line begins.
    new_clock: Option<bool>,
    lines: u64,
    counter: Option<Counter>,
    scratch: Box<[f32]>,
    meter: Option<Arc<Meter>>,
    follower: Option<Box<Follower>>,
    returns: HeapProd<Box<Follower>>,
    /// Waits here for room to go back, rather than be freed on the audio thread.
    stranded: Option<Box<Follower>>,
    stats: Arc<FollowStats>,
    lanes: [Box<[f32]>; 2],
}

pub fn ltc_out(map: Arc<TimeMap>, sample_rate: u32, channels: usize) -> (LtcControl, LtcRenderer) {
    let (commands, inbox) = HeapRb::new(COMMANDS).split();
    let (returns, returned) = HeapRb::new(FOLLOWER_RETURNS).split();
    let stats = Arc::new(FollowStats::default());
    let renderer = LtcRenderer {
        commands: inbox,
        map,
        sample_rate,
        channels: channels.max(1),
        feed: None,
        gain: dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS),
        routes: [ChannelSource::Mute; MAX_CHANNELS],
        delay_nanos: 0.0,
        own: Smoother::new(sample_rate),
        own_breaks: 0,
        written: 0,
        current: None,
        previous: None,
        previous_elsewhere: false,
        new_clock: None,
        lines: 0,
        counter: None,
        scratch: vec![0.0; SCRATCH].into_boxed_slice(),
        meter: None,
        follower: None,
        returns,
        stranded: None,
        stats: stats.clone(),
        lanes: [(); 2].map(|_| vec![0.0; MUSIC_PART].into_boxed_slice()),
    };
    let control = LtcControl {
        commands,
        returns: returned,
        stats,
        followers_out: 0,
    };
    (control, renderer)
}

/// The first sample of a frame at or after `position`, as the music device's LTC starts.
fn frame_edge(position: i64, rate: FrameRate, sample_rate: u32) -> i64 {
    let frame = frame_at_sample(position, sample_rate, rate);
    let edge = sample_at_frame(frame, sample_rate, rate);
    if edge == position {
        edge
    } else {
        sample_at_frame(frame + 1, sample_rate, rate)
    }
}

impl LtcRenderer {
    #[cfg(test)]
    pub(crate) fn fed_rate(&self) -> Option<u32> {
        self.feed.map(|feed| feed.engine_rate)
    }

    /// What reaches each output channel is noted here, after the LTC is written.
    pub fn set_meter(&mut self, meter: Arc<Meter>) {
        self.meter = Some(meter);
    }

    /// `out` is interleaved; `heard_at` is when its first frame reaches the listener, in
    /// nanoseconds from the engine's epoch.
    pub fn render(&mut self, out: &mut [f32], heard_at: u64) {
        self.write_ltc(out, heard_at);
        if let Some(meter) = &self.meter {
            meter.note_block(out, self.channels);
        }
    }

    fn give_back(&mut self, follower: Box<Follower>) {
        if let Err(follower) = self.returns.try_push(follower) {
            debug_assert!(
                self.stranded.is_none(),
                "more followers out than room for them"
            );
            self.stranded = Some(follower);
        }
    }

    fn write_ltc(&mut self, out: &mut [f32], heard_at: u64) {
        if let Some(follower) = self.stranded.take() {
            self.give_back(follower);
        }
        while let Some(command) = self.commands.try_pop() {
            match command {
                LtcCommand::Feed(feed) => {
                    self.feed = Some(feed);
                    if self.new_clock == Some(false) {
                        self.new_clock = Some(true);
                    }
                }
                LtcCommand::Gain(gain) => self.gain = gain,
                LtcCommand::Routing(routes) => self.routes = routes,
                LtcCommand::DelayMs(ms) => {
                    let nanos = f64::from(ms) * 1e6;
                    // Slipping there one sample at a time would take seconds.
                    if nanos != self.delay_nanos {
                        self.delay_nanos = nanos;
                        self.counter = None;
                        if let Some(follower) = &mut self.follower {
                            follower.set_delay(i64::from(ms) * 1_000_000);
                        }
                    }
                }
                LtcCommand::Follower(follower) => {
                    let mut follower = follower;
                    if let Some(new) = &mut follower {
                        new.set_delay(self.delay_nanos as i64);
                    }
                    if let Some(old) = std::mem::replace(&mut self.follower, follower) {
                        self.give_back(old);
                    }
                }
                LtcCommand::Music(on) => {
                    if let Some(follower) = &mut self.follower {
                        follower.set_gain(on);
                    }
                }
                LtcCommand::Clock(map) => {
                    // The control thread keeps the old map, so it is not freed here.
                    self.map = map;
                    // The old line goes on until the new core's own feed and first anchor:
                    // its generations count again, maybe at another rate.
                    self.new_clock = Some(false);
                }
            }
        }
        out.fill(0.0);
        let frames = out.len() / self.channels;
        // Before any way out below: the follower keeps slot 1's clock even when nothing plays.
        self.play_music(out, frames, heard_at);
        let predicted = self.own.nanos_at(self.written) as f64;
        if self.own.generation().is_some() && (heard_at as f64 - predicted).abs() > CLOCK_JUMP_NANOS
        {
            self.own_breaks += 1;
        }
        self.own.update(Anchor {
            position: self.written,
            at_nanos: heard_at,
            playing: true,
            generation: self.own_breaks,
            loads: 0,
        });
        let start = self.own.nanos_at(self.written) as f64 - self.delay_nanos;
        let step = self.own.nanos_per_sample();
        self.written += frames as i64;
        let Some(feed) = self.feed else {
            return;
        };
        // A loop may jump more than once in a buffer: each jump is followed when it is heard.
        let mut next_break = self.follow(&feed, start);
        if self.previous.is_some_and(|(_, until)| start >= until) {
            self.previous = None;
        }
        if self.gain == 0.0
            || !self.routes[..self.channels.min(MAX_CHANNELS)].contains(&ChannelSource::Ltc)
        {
            self.counter = None;
            return;
        }
        let mut slip = true;
        let mut i = 0;
        while i < frames {
            let at = |i: usize| start + i as f64 * step;
            if next_break.is_some_and(|nanos| at(i) >= nanos as f64) {
                next_break = self.follow(&feed, at(i));
            }
            let Some((line, engine_rate, (loads, position, track))) = self.locate(at(i)) else {
                self.counter = None;
                i += 1;
                continue;
            };
            let target = position * f64::from(self.sample_rate) / f64::from(engine_rate);
            let counter = match self.counter {
                Some(counter) if counter.line == line && counter.loads == loads => {
                    let mut counter = counter;
                    let off = target - counter.next as f64;
                    if slip && off.abs() > JUMP_SAMPLES {
                        self.start_line(line, loads, target, track.rate)
                    } else {
                        if slip && off.abs() >= 1.0 {
                            counter.next += off.signum() as i64;
                        }
                        counter
                    }
                }
                _ => self.start_line(line, loads, target, track.rate),
            };
            slip = false;
            let mut n = 1;
            while i + n < frames
                && n < SCRATCH
                && next_break.is_none_or(|nanos| at(i + n) < nanos as f64)
                && self
                    .locate(at(i + n))
                    .is_some_and(|(l, _, (t, _, _))| l == line && t == loads)
            {
                n += 1;
            }
            let wave = &mut self.scratch[..n];
            render_ltc(
                wave,
                counter.next,
                track.origin,
                self.sample_rate,
                track.rate,
                self.gain,
            );
            let quiet = (counter.sound_from - counter.next).clamp(0, n as i64) as usize;
            wave[..quiet].fill(0.0);
            for (k, &value) in wave.iter().enumerate() {
                let frame = &mut out[(i + k) * self.channels..(i + k + 1) * self.channels];
                for (sample, route) in frame.iter_mut().zip(&self.routes) {
                    if *route == ChannelSource::Ltc {
                        *sample = value;
                    }
                }
            }
            self.counter = Some(Counter {
                next: counter.next + n as i64,
                ..counter
            });
            i += n;
        }
    }

    fn play_music(&mut self, out: &mut [f32], frames: usize, heard_at: u64) {
        let Some(follower) = &mut self.follower else {
            return;
        };
        let routes = &self.routes[..self.channels.min(MAX_CHANNELS)];
        let [left, right] = &mut self.lanes;
        let mut done = 0;
        while done < frames {
            let part = (frames - done).min(MUSIC_PART);
            let at = heard_at + (done as u64 * 1_000_000_000 / u64::from(self.sample_rate));
            let (left, right) = (&mut left[..part], &mut right[..part]);
            follower.render(left, right, self.written + done as i64, at);
            for (k, (&l, &r)) in left.iter().zip(right.iter()).enumerate() {
                let frame = &mut out[(done + k) * self.channels..(done + k + 1) * self.channels];
                for (sample, route) in frame.iter_mut().zip(routes) {
                    match route {
                        ChannelSource::Left => *sample = l,
                        ChannelSource::Right => *sample = r,
                        ChannelSource::Mono => *sample = (l + r) / 2.0,
                        ChannelSource::Mute | ChannelSource::Ltc => {}
                    }
                }
            }
            done += part;
        }
        self.stats.note(follower);
    }

    /// A new line starts at a frame edge, as the music device's LTC does after a break.
    fn start_line(&self, line: u64, loads: u64, target: f64, rate: FrameRate) -> Counter {
        let next = target.ceil() as i64;
        let frame = frame_at_sample(next, self.sample_rate, rate);
        let edge = sample_at_frame(frame, self.sample_rate, rate);
        // Rounding puts the music's edge up to a sample either side.
        let sound_from = if next - edge <= 1 {
            next
        } else {
            sample_at_frame(frame + 1, self.sample_rate, rate)
        };
        Counter {
            line,
            loads,
            next,
            sound_from,
        }
    }

    fn locate(&self, nanos: f64) -> Option<(u64, u32, (u64, f64, LtcTrack))> {
        let segment = match &self.previous {
            Some((previous, until)) if nanos < *until => previous,
            _ => self.current.as_ref()?,
        };
        let located = segment.locate(nanos)?;
        // Ahead of the music, the jump back from B may not be published yet: silence till then.
        let past_b = segment.loop_end.is_some_and(|b| located.1 >= b as f64);
        (!past_b).then_some((segment.line, segment.engine_rate, located))
    }

    /// Gives when the next break is heard.
    fn follow(&mut self, feed: &LtcFeed, nanos: f64) -> Option<u64> {
        if self.new_clock == Some(false) {
            return None;
        }
        let effect = self.map.in_effect(nanos.max(0.0) as u64);
        let anchor = effect.anchor;
        if anchor.at_nanos == 0 {
            return None;
        }
        // Looked up just before the new core's first playing block, the old line still plays.
        let playing = self.current.is_some_and(|current| current.playing);
        if self.new_clock == Some(true) && playing && !anchor.playing && self.map.read().playing {
            return None;
        }
        match &mut self.current {
            Some(current)
                if self.new_clock.is_none() && current.generation == anchor.generation =>
            {
                current.music.update(anchor);
                current.loop_end = effect.loop_end;
            }
            _ => self.begin(anchor, effect.loop_end, feed, nanos),
        }
        if let Some(current) = &mut self.current {
            let timecode = |track: LtcTrack| (track.rate, track.origin);
            let before = current.track.map(timecode);
            current.refresh(feed);
            // A new offset or rate: as on the music device, the LTC goes on from a frame edge.
            if before.is_some() && current.track.map(timecode) != before {
                self.counter = None;
            }
        }
        if let Some((previous, _)) = self.previous.as_mut().filter(|_| !self.previous_elsewhere) {
            previous.refresh(feed);
        }
        effect.next_break
    }

    /// `nanos`: when the first sample it can still render is heard.
    fn begin(&mut self, anchor: Anchor, loop_end: Option<i64>, feed: &LtcFeed, nanos: f64) {
        let old = self.current;
        let elsewhere = self.new_clock.take().is_some();
        let mut music = match old.filter(|_| !elsewhere) {
            Some(old) => old.music,
            None => Smoother::new(feed.engine_rate),
        };
        // The music went on into the next track: that is where its line goes on.
        let switch = old.filter(|_| !elsewhere).and_then(|old| {
            let track = old.track?;
            let next = old
                .next
                .filter(|next| next.plays && next.is_at(anchor.loads))?;
            (old.playing && anchor.playing).then_some((old, track, next))
        });
        let (from_nanos, line, ltc_from) = match switch {
            Some((old, track, next)) => {
                let at = old.music.nanos_at(track.end);
                music.update(Anchor {
                    position: next.first,
                    at_nanos: at,
                    playing: true,
                    ..anchor
                });
                music.update(anchor);
                // Ahead of the switch, the line went on into it by the first of its numbers.
                if let Some(counter) = self.counter.as_mut().filter(|c| next.is_at(c.loads)) {
                    counter.loads = anchor.loads;
                }
                let edge = frame_edge(next.first, next.track.rate, feed.engine_rate);
                (at as f64, old.line, edge)
            }
            None => {
                music.update(anchor);
                self.lines += 1;
                // Seen late, the latest anchor is past where the music's LTC started.
                let began = self
                    .map
                    .began(anchor.generation)
                    .map_or(anchor.position, |began| began.min(anchor.position));
                let edge_from = |position: i64| {
                    feed.track_of(anchor.loads).map_or(position, |(track, _)| {
                        frame_edge(position, track.rate, feed.engine_rate)
                    })
                };
                let mut edge = edge_from(began);
                // Told of a new clock past its first edge: the old line goes on to the next one,
                // rather than a frame of silence.
                if elsewhere && (music.nanos_at(edge) as f64) < nanos {
                    let heard = music.exact_position_at(nanos.max(0.0) as u64).ceil() as i64;
                    edge = edge_from(heard);
                }
                (music.nanos_at(began) as f64, self.lines, edge)
            }
        };
        // On another clock the old line is heard up to the new one's first frame, which goes on
        // from it.
        let until = match elsewhere {
            true => music.nanos_at(ltc_from) as f64,
            false => from_nanos,
        };
        // Clocks told one after another before the first is heard: the line still heard goes on.
        let previous = match self.previous {
            Some((heard, heard_until))
                if elsewhere && self.previous_elsewhere && nanos < heard_until =>
            {
                Some(heard)
            }
            _ => old.filter(|old| old.playing),
        };
        self.previous = previous.map(|segment| (segment, until));
        self.previous_elsewhere = elsewhere;
        let mut current = Segment {
            music,
            generation: anchor.generation,
            loads: anchor.loads,
            playing: anchor.playing,
            from_nanos,
            ltc_from,
            line,
            loop_end,
            track: None,
            next: None,
            engine_rate: feed.engine_rate,
        };
        current.refresh(feed);
        if let Some((_, _, next)) = switch {
            current.track = current.track.or(Some(next.track));
        }
        self.current = Some(current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slot_follow::{follow, FollowConfig, FollowTap, Follower};

    fn pair() -> (FollowTap, Box<Follower>) {
        let (tap, follower) = follow(FollowConfig {
            source_rate: 48_000,
            own_rate: 48_000,
            max_block: 512,
            ring_frames: 1 << 16,
            delay_nanos: 0,
        });
        (tap, Box::new(follower))
    }

    /// Slot 1 heard 30 ms after it renders a steady 0.25, this device 12 ms; 10 ms callbacks.
    fn run(
        tap: &mut FollowTap,
        renderer: &mut LtcRenderer,
        channels: usize,
        seconds: u64,
    ) -> Vec<f32> {
        let block = vec![0.25f32; 480];
        let mut out = vec![0.0; 480 * channels];
        let mut last = Vec::new();
        for n in 0..seconds * 100 {
            let at = n * 10_000_000;
            tap.write(&block, &block, n as i64 * 480, at + 30_000_000, 0);
            renderer.render(&mut out, at + 12_000_000);
            last.clone_from(&out);
        }
        last
    }

    /// Frames heard on a 44.1 kHz LTC device that follows a 48 kHz core, then from 0.5 s a new
    /// one at 44.1 kHz on the same line, whose generations count again. `first`: the block its
    /// first anchor is heard in; `told`: the block the LTC device is told of it in.
    fn across_a_new_clock(first: u64, told: u64) -> Vec<i64> {
        let old = Arc::new(TimeMap::default());
        let new = Arc::new(TimeMap::default());
        let (mut control, mut renderer) = ltc_out(old.clone(), 44_100, 1);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        routes[0] = ChannelSource::Ltc;
        assert!(control.send(LtcCommand::Routing(routes)));
        let feed = |engine_rate: u32| LtcFeed {
            engine_rate,
            track: Some(LtcTrack {
                rate: FrameRate::F25,
                origin: 0,
                end: i64::MAX,
            }),
            loads: 1,
            next: None,
        };
        assert!(control.send(LtcCommand::Feed(feed(48_000))));
        let mut decoder = timecode::ltc::LtcDecoder::new(44_100);
        let mut out = vec![0.0; 441];
        let mut frames = Vec::new();
        for n in 0..150u64 {
            let at = n * 10_000_000;
            let (map, rate) = match n {
                ..50 => (&old, 48_000u32),
                _ => (&new, 44_100),
            };
            if n == told {
                assert!(control.send(LtcCommand::Clock(new.clone())));
                assert!(control.send(LtcCommand::Feed(feed(44_100))));
            }
            if n < 50 || n >= first {
                map.publish(Anchor {
                    position: (at as u128 * u128::from(rate) / 1_000_000_000) as i64,
                    at_nanos: at,
                    playing: true,
                    generation: 4,
                    loads: 1,
                });
            }
            renderer.render(&mut out, at);
            frames.extend(decoder.push(&out).iter().map(|frame| {
                let tc = frame.timecode;
                i64::from(tc.seconds) * 25 + i64::from(tc.frames)
            }));
        }
        frames
    }

    fn goes_on_unbroken(frames: &[i64]) {
        assert!(frames.len() > 30, "{frames:?}");
        let lost: i64 = frames.windows(2).map(|pair| pair[1] - pair[0] - 1).sum();
        assert!(
            frames.windows(2).all(|pair| pair[1] > pair[0]),
            "{frames:?}"
        );
        assert_eq!(lost, 0, "{frames:?}");
    }

    #[test]
    fn a_new_clock_goes_on_from_the_old_line_at_a_frame_edge() {
        goes_on_unbroken(&across_a_new_clock(53, 50));
    }

    #[test]
    fn a_new_clock_told_after_its_first_frame_edge_goes_on_at_the_next_one() {
        // Heard from 500 ms, its first edge at 520 ms, told of at 530 ms.
        goes_on_unbroken(&across_a_new_clock(50, 53));
    }

    /// Frames heard on a 44.1 kHz LTC device across "a" into "b", which goes on from its timecode at
    /// 1 s. "b" was sent under 2, then 3: the core moves on by `number`, told `late` blocks after.
    fn into_a_track_sent_twice(number: u64, late: u64) -> Vec<i64> {
        let map = Arc::new(TimeMap::default());
        let (mut control, mut renderer) = ltc_out(map.clone(), 44_100, 1);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        routes[0] = ChannelSource::Ltc;
        assert!(control.send(LtcCommand::Routing(routes)));
        let track = |origin: u64| LtcTrack {
            rate: FrameRate::F25,
            origin,
            end: if origin == 0 { 48_000 } else { i64::MAX },
        };
        assert!(control.send(LtcCommand::Feed(LtcFeed {
            engine_rate: 48_000,
            track: Some(track(0)),
            loads: 1,
            next: Some(LtcNext {
                track: track(25),
                from: 2,
                last: 3,
                first: 0,
                plays: true,
            }),
        })));
        let mut decoder = timecode::ltc::LtcDecoder::new(44_100);
        let mut out = vec![0.0; 441];
        let mut frames = Vec::new();
        for n in 0..200u64 {
            let on_b = n >= 100 + late;
            if on_b || n < 100 {
                map.publish(Anchor {
                    position: n as i64 * 480 - if on_b { 48_000 } else { 0 },
                    at_nanos: n * 10_000_000,
                    playing: true,
                    generation: 4 + u64::from(on_b),
                    loads: if on_b { number } else { 1 },
                });
            }
            // The control thread follows the switch.
            if n == 105 {
                assert!(control.send(LtcCommand::Feed(LtcFeed {
                    engine_rate: 48_000,
                    track: Some(track(25)),
                    loads: number,
                    next: None,
                })));
            }
            renderer.render(&mut out, n * 10_000_000);
            frames.extend(decoder.push(&out).iter().map(|frame| {
                let tc = frame.timecode;
                i64::from(tc.seconds) * 25 + i64::from(tc.frames)
            }));
        }
        frames
    }

    #[test]
    fn a_next_track_sent_twice_goes_on_unbroken_by_either_number() {
        for (number, late) in [(2, 0), (3, 0), (2, 2), (3, 2)] {
            println!("moved on by {number}, told {late} blocks late");
            goes_on_unbroken(&into_a_track_sent_twice(number, late));
        }
    }

    /// Told of in block `told`, heard from `lead` ns after that block.
    #[derive(Clone, Copy)]
    struct NewClock {
        told: u64,
        lead: u64,
        rate: u32,
        ltc: bool,
    }

    /// Frames heard on a 44.1 kHz LTC device that follows a 48 kHz core until the first new clock,
    /// then each of `clocks` in turn on the same line; and the blocks written.
    fn across_new_clocks(clocks: &[NewClock]) -> (Vec<i64>, Vec<Vec<f32>>) {
        let old = Arc::new(TimeMap::default());
        let maps: Vec<_> = clocks
            .iter()
            .map(|_| Arc::new(TimeMap::default()))
            .collect();
        let (mut control, mut renderer) = ltc_out(old.clone(), 44_100, 1);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        routes[0] = ChannelSource::Ltc;
        assert!(control.send(LtcCommand::Routing(routes)));
        let feed = |engine_rate: u32, ltc: bool| LtcFeed {
            engine_rate,
            track: ltc.then_some(LtcTrack {
                rate: FrameRate::F25,
                origin: 0,
                end: i64::MAX,
            }),
            loads: 1,
            next: None,
        };
        assert!(control.send(LtcCommand::Feed(feed(48_000, true))));
        let mut decoder = timecode::ltc::LtcDecoder::new(44_100);
        let mut out = vec![0.0; 441];
        let (mut frames, mut blocks) = (Vec::new(), Vec::new());
        for n in 0..150u64 {
            let at = n * 10_000_000;
            let mut playing = (&old, 48_000u32, 0);
            for (clock, map) in clocks.iter().zip(&maps) {
                if n == clock.told {
                    assert!(control.send(LtcCommand::Clock(map.clone())));
                    assert!(control.send(LtcCommand::Feed(feed(clock.rate, clock.ltc))));
                }
                if n >= clock.told {
                    playing = (map, clock.rate, clock.lead);
                }
            }
            let (map, rate, lead) = playing;
            let heard = at + lead;
            map.publish(Anchor {
                position: (heard as u128 * u128::from(rate) / 1_000_000_000) as i64,
                at_nanos: heard,
                playing: true,
                generation: 4,
                loads: 1,
            });
            renderer.render(&mut out, at);
            frames.extend(decoder.push(&out).iter().map(|frame| {
                let tc = frame.timecode;
                i64::from(tc.seconds) * 25 + i64::from(tc.frames)
            }));
            blocks.push(out.clone());
        }
        (frames, blocks)
    }

    #[test]
    fn new_clocks_told_before_the_first_is_heard_go_on_from_the_line_still_heard() {
        // Lost, found again and lost again, each clock heard 50 ms after it is told.
        let clock = |told: u64, rate: u32| NewClock {
            told,
            lead: 50_000_000,
            rate,
            ltc: true,
        };
        let two = [clock(50, 48_000), clock(52, 44_100)];
        goes_on_unbroken(&across_new_clocks(&two).0);
        let three = [clock(50, 48_000), clock(52, 44_100), clock(54, 48_000)];
        goes_on_unbroken(&across_new_clocks(&three).0);
    }

    #[test]
    fn a_line_no_longer_heard_is_not_heard_again_on_a_new_clock() {
        // The old line is heard up to 535 ms, where the first new clock has no LTC.
        let clocks = [
            NewClock {
                told: 50,
                lead: 35_000_000,
                rate: 48_000,
                ltc: false,
            },
            NewClock {
                told: 54,
                lead: 50_000_000,
                rate: 44_100,
                ltc: true,
            },
        ];
        let (frames, blocks) = across_new_clocks(&clocks);
        // The second is heard from 590 ms, its first frame at 600 ms.
        for (n, block) in blocks.iter().enumerate().take(60).skip(54) {
            assert!(block.iter().all(|&sample| sample == 0.0), "block {n}");
        }
        assert!(frames.len() > 30, "{frames:?}");
    }

    #[test]
    fn the_music_plays_with_no_feed_no_ltc_gain_and_no_ltc_route() {
        let map = Arc::new(TimeMap::default());
        let (mut control, mut renderer) = ltc_out(map, 48_000, 3);
        let (mut tap, follower) = pair();
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        routes[..3].copy_from_slice(&[
            ChannelSource::Left,
            ChannelSource::Mono,
            ChannelSource::Mute,
        ]);
        assert!(control.send(LtcCommand::Routing(routes)));
        assert!(control.send(LtcCommand::Gain(0.0)));
        assert!(control.send(LtcCommand::Follower(Some(follower))));
        assert!(control.send(LtcCommand::Music(true)));
        let out = run(&mut tap, &mut renderer, 3, 3);
        for frame in out.chunks(3) {
            assert!((frame[0] - 0.25).abs() < 1e-3, "{frame:?}");
            assert!((frame[1] - 0.25).abs() < 1e-3, "{frame:?}");
            assert_eq!(frame[2], 0.0);
        }
        let reading = control.stats().take();
        assert!(reading.sounding);
        assert!(reading.least_lead.is_some_and(|lead| lead > 0.0));
    }

    #[test]
    fn music_off_fades_out_and_the_follower_keeps_tracking() {
        let map = Arc::new(TimeMap::default());
        let (mut control, mut renderer) = ltc_out(map, 48_000, 2);
        let (mut tap, follower) = pair();
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        (routes[0], routes[1]) = (ChannelSource::Left, ChannelSource::Right);
        assert!(control.send(LtcCommand::Routing(routes)));
        assert!(control.send(LtcCommand::Follower(Some(follower))));
        assert!(control.send(LtcCommand::Music(true)));
        run(&mut tap, &mut renderer, 2, 2);
        assert!(control.send(LtcCommand::Music(false)));
        let out = run(&mut tap, &mut renderer, 2, 1);
        assert!(out.iter().all(|&v| v == 0.0));
        let reading = control.stats().take();
        assert!(!reading.sounding);
        assert!(reading.least_lead.is_some());
    }

    #[test]
    fn a_replaced_follower_goes_back() {
        let map = Arc::new(TimeMap::default());
        let (mut control, mut renderer) = ltc_out(map, 48_000, 2);
        let (_, a) = pair();
        let (_, b) = pair();
        assert!(control.send(LtcCommand::Follower(Some(a))));
        assert!(control.send(LtcCommand::Follower(Some(b))));
        assert!(control.send(LtcCommand::Follower(None)));
        renderer.render(&mut [0.0; 960], 0);
        assert_eq!(std::iter::from_fn(|| control.take_returned()).count(), 2);
    }

    #[test]
    fn no_more_followers_go_out_than_can_come_back() {
        let map = Arc::new(TimeMap::default());
        let (mut control, mut renderer) = ltc_out(map, 48_000, 2);
        for _ in 0..FOLLOWER_RETURNS {
            assert!(control.send(LtcCommand::Follower(Some(pair().1))));
        }
        assert!(!control.send(LtcCommand::Follower(Some(pair().1))));
        assert!(control.send(LtcCommand::Follower(None)));
        renderer.render(&mut [0.0; 960], 0);
        assert_eq!(
            std::iter::from_fn(|| control.take_returned()).count(),
            FOLLOWER_RETURNS
        );
        assert!(control.send(LtcCommand::Follower(Some(pair().1))));
    }

    #[test]
    fn a_device_with_more_channels_than_routes_keeps_its_layout() {
        let map = Arc::new(TimeMap::default());
        let channels = MAX_CHANNELS + 6;
        let (mut control, mut renderer) = ltc_out(map.clone(), 48_000, channels);
        let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
        routes[0] = ChannelSource::Ltc;
        assert!(control.send(LtcCommand::Routing(routes)));
        let track = LtcTrack {
            rate: FrameRate::F25,
            origin: 0,
            end: 48_000 * 3600,
        };
        assert!(control.send(LtcCommand::Feed(LtcFeed {
            engine_rate: 48_000,
            track: Some(track),
            loads: 1,
            next: None,
        })));
        let mut out = vec![0.0; 480 * channels];
        let mut sounded = false;
        for n in 0..100u64 {
            let at = n * 10_000_000;
            map.publish(Anchor {
                position: n as i64 * 480,
                at_nanos: at,
                playing: true,
                generation: 1,
                loads: 1,
            });
            renderer.render(&mut out, at);
            for frame in out.chunks(channels) {
                assert!(frame[1..].iter().all(|&v| v == 0.0), "callback {n}");
                sounded |= frame[0] != 0.0;
            }
        }
        assert!(sounded);
    }
}
