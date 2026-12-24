//! The thread that sends a timecode output on time, following the audio side's time map.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use thread_priority::{set_current_thread_priority, ThreadPriority};
use timecode::FrameRate;

use crate::timemap::{Anchor, Ended, InEffect, Smoother, TimeMap};

/// Which packet goes out at which engine sample, for one track.
pub(crate) trait Schedule: Send + 'static {
    type Packet: Send + 'static;
    /// What a feed names a track by: frame rate and the timecode frame of its first sample.
    type Track: Clone + PartialEq + Send + 'static;
    /// What was heard before a break still goes out once the break is heard. A timecode does not:
    /// it would read as a jump back.
    const PAST_BREAKS: bool = false;

    fn for_track(track: &Self::Track, engine_rate: u32, offset_frames: i32) -> Self;
    /// A new feed with an equal track; true when what is waiting to be sent changed. `heard`: where
    /// the transport is heard now.
    fn refresh(&mut self, _track: &Self::Track, _heard: i64) -> bool {
        false
    }
    /// The packet sent at a break, which also restarts the schedule there. `began`: where the
    /// break put the transport, or what was already heard when the sender saw it; `position`
    /// may be on either side of it. `from`: where the transport was heard just before; `None` when
    /// it was not, or when a loop jumped back since: each round sends its cues.
    fn locate_packet(
        &mut self,
        position: i64,
        began: i64,
        from: Option<i64>,
    ) -> Option<Self::Packet>;
    /// The next packet of what is heard before `end`, and the sample it goes out at, which may be
    /// past `end`. The same one again until it is `sent`.
    fn next_packet(&mut self, end: Option<i64>) -> Option<(i64, Self::Packet)>;
    /// The packet `next_packet` gave last went out, failed to, or is kept to go out in time.
    fn sent(&mut self);
}

/// The track of a timecode output: frame rate and the timecode frame of its first sample.
pub(crate) type Timecoded = (FrameRate, u64);

/// What the sender follows: the time map of the audio side, and the track it plays.
pub(crate) struct Feed<T = Timecoded> {
    pub map: Arc<TimeMap>,
    pub engine_rate: u32,
    pub track: Option<T>,
    pub offset_frames: i32,
    /// The number of the track's load: until the audio side has applied it, its time map
    /// still shows the old track.
    pub loads: u64,
    /// The number of the last load asked for. A Next sent again numbers its track past the
    /// switch's too: only this tells a new load from it.
    pub loaded: u64,
    /// The track set to follow at the end, the number from which the audio side plays it, and
    /// its first engine sample.
    pub next: Option<(T, u64, i64)>,
    /// A clock that runs on where the one before is: until it is heard, the line before is
    /// sent on, rather than nothing for the output delay and more; then what waits goes out by it.
    pub runs_on: bool,
}

fn one_clock<T>(old: &Feed<T>, new: &Feed<T>) -> bool {
    Arc::ptr_eq(&old.map, &new.map)
        && old.engine_rate == new.engine_rate
        && old.offset_frames == new.offset_frames
}

/// The clock a sender runs on into has an anchor heard by `soon`.
fn heard_by<T>(feed: &Feed<T>, soon: Duration) -> bool {
    let anchor = feed.map.in_effect(soon.as_nanos() as u64).anchor;
    anchor.at_nanos != 0 && anchor.at_nanos <= soon.as_nanos() as u64 && anchor.loads >= feed.loads
}

/// Not while it stands with its run on rendered but unheard: that run on may land past where the
/// line before is, and the line before still sends what is due until then.
fn runs_on_heard<T>(feed: &Feed<T>, soon: Duration, playing: bool) -> bool {
    let stands = || !feed.map.read_at(soon.as_nanos() as u64).playing && feed.map.read().playing;
    heard_by(feed, soon) && !(playing && stands())
}

const IDLE: Duration = Duration::from_millis(2);
/// How far ahead the map is read, so that a break is seen before it is heard.
const LOOK: Duration = Duration::from_millis(4);
/// The longest sleep while a packet waits: a break is seen with `SPARE_NANOS` left.
const STEP: Duration = Duration::from_millis(3);
/// Renders a device's lead is learned from: their median, which one stall does not move.
const LEADS: usize = 8;
const FAILURES: u32 = 3;
/// Four 1024-sample blocks at 48 kHz, about what a late silent clock renders at once; a seek
/// made that close to the start of the next track is not one a person makes.
const SWITCH_WINDOW_NANOS: u64 = 100_000_000;
/// How far behind a break a sender that ran late still sends what it missed.
const LATE_MAX_MS: i64 = 150;
/// What is before the end of a track or a loop goes out this long before its break at the latest,
/// wherever the smoothed line puts it: room for a sleep to wake in.
const SPARE_NANOS: u64 = 1_000_000;
/// Past what is rendered by this, the device stalled: a render only a little late is not one.
const STALL_NANOS: u64 = 20_000_000;
/// How far a clock run on into may be from the line before and still be on it.
const RUN_ON_SLACK_MS: i64 = 15;

type SendPacket<P> = Box<dyn FnMut(&P) -> Result<(), String> + Send>;
type Wait = Box<dyn FnMut(Duration) + Send>;

pub(crate) struct TimecodeSender<T = Timecoded> {
    feeds: Sender<Feed<T>>,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl<T: Send + 'static> TimecodeSender<T> {
    pub(crate) fn start<S: Schedule<Track = T>>(
        name: &str,
        send: SendPacket<S::Packet>,
        epoch: Instant,
    ) -> std::io::Result<TimecodeSender<T>> {
        Self::start_waiting::<S>(name, send, epoch, Box::new(spin_sleep::sleep))
    }

    /// `wait`: how a packet sleeps until its time, which a test makes wake late.
    pub(crate) fn start_waiting<S: Schedule<Track = T>>(
        name: &str,
        send: SendPacket<S::Packet>,
        epoch: Instant,
        wait: Wait,
    ) -> std::io::Result<TimecodeSender<T>> {
        let (feeds, inbox) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(Mutex::new(None));
        let mut run = Run::<S> {
            send,
            wait,
            inbox,
            epoch,
            stop: stop.clone(),
            failed: failed.clone(),
        };
        let thread = thread::Builder::new().name(name.into()).spawn(move || {
            // Refused: it still runs, at normal priority.
            let _ = set_current_thread_priority(ThreadPriority::Max);
            run.run();
        })?;
        Ok(TimecodeSender {
            feeds,
            stop,
            failed,
            thread: Some(thread),
        })
    }

    pub(crate) fn feed(&self, feed: Feed<T>) {
        let _ = self.feeds.send(feed);
    }

    /// Why sending fails, while it does.
    pub(crate) fn failed(&self) -> Option<String> {
        self.failed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl<T> Drop for TimecodeSender<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Where and when a schedule starts again at a new generation of the time map, and whether that
/// is the start of the next track. `switched`: the first sample of the next track the audio side
/// just moved to, and when the last anchor of the track before was heard.
fn restart(anchor: &Anchor, smoother: &Smoother, switched: Option<(i64, u64)>) -> (i64, u64, bool) {
    // The first anchor seen of the next track may be well into it; its start is on the same line.
    // Not when this break is a pause or a seek made just after the switch.
    if let Some((first, since)) = switched {
        let at = smoother.nanos_at(first);
        if anchor.playing
            && at >= since
            && anchor.at_nanos.saturating_sub(at) <= SWITCH_WINDOW_NANOS
        {
            return (first, at, true);
        }
    }
    (anchor.position, anchor.at_nanos, false)
}

/// Where the line of `last` ended at a break heard at `then`: each break is told with the last
/// anchor before it, while the smoothed line may put a packet at that very position a little
/// before it.
fn position_at_break(last: Anchor, then: u64, engine_rate: u32) -> i64 {
    let since = then.saturating_sub(last.at_nanos) as f64;
    last.position + (since * f64::from(engine_rate) / 1e9).round() as i64
}

/// Where a line whose break is rendered ends: nothing from there on is heard on it.
fn line_end(ended: Ended, engine_rate: u32) -> Option<i64> {
    let told = position_at_break(ended.last, ended.then?.at_nanos, engine_rate);
    // Of more jumps in a buffer than the map keeps, the first kept is rounds after B.
    Some(ended.loop_end.map_or(told, |b| told.min(b)))
}

/// The first sample of generation `seen` not rendered, as long as nothing follows it: a device
/// that stalled plays on from there, so what is there or past it was not heard.
/// `until`: read from the map before this, so that the anchor is never the older of the two.
fn rendered_end(map: &TimeMap, until: u64, seen: u64, engine_rate: u32) -> i64 {
    match map.latest_of(seen) {
        Some(last) if until != u64::MAX => position_at_break(last, until, engine_rate),
        _ => i64::MAX,
    }
}

/// Spots the moment the audio side moves on to the next track.
#[derive(Default)]
struct SwitchWatch {
    last: Option<Anchor>,
    /// The switches the feeds before promised, in order, when the feed for the track after each
    /// came before this thread saw it: from which load, and the track's first sample.
    carried: Vec<(u64, i64)>,
}

impl SwitchWatch {
    /// A new feed on the same clock replaces `old`: when it is the switch `old` promised, the
    /// loads that switch starts from.
    fn feed_changed<T: PartialEq>(&mut self, old: &Feed<T>, new: &Feed<T>) -> Option<u64> {
        // A load asked for after a switch was promised replaces the track it switched to.
        self.carried.retain(|(from, _)| new.loaded < *from);
        let (track, from, first) = old.next.as_ref()?;
        let unseen = self.last.is_none_or(|last| last.loads < *from);
        let carried = unseen
            && new.loads >= *from
            && new.loaded == old.loaded
            && new.track.as_ref() == Some(track);
        if carried {
            self.carried.push((*from, *first));
        }
        carried.then_some(*from)
    }

    /// The new core numbers its loads from 0 again: a switch promised on the old one would match
    /// a load of its own.
    fn new_clock(&mut self) {
        self.carried.clear();
    }

    /// The first sample of the next track and when the last anchor before it was heard, once
    /// `anchor` is the first one seen of that track.
    fn see<T>(&mut self, feed: &Feed<T>, anchor: Anchor) -> Option<(i64, u64)> {
        let promised = feed.next.as_ref().map(|(_, from, first)| (*from, *first));
        let mut switched = None;
        if let Some(before) = self.last {
            for (from, first) in self.carried.iter().copied().chain(promised) {
                if before.loads < from && anchor.loads >= from {
                    switched = Some((first, before.at_nanos));
                }
            }
        }
        self.carried.retain(|(from, _)| anchor.loads < *from);
        self.last = Some(anchor);
        switched
    }
}

struct Run<S: Schedule> {
    send: SendPacket<S::Packet>,
    wait: Wait,
    inbox: Receiver<Feed<S::Track>>,
    epoch: Instant,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
}

/// What was heard before a break and goes out by the line before it: when, and until when.
struct Owed<P>(Vec<(u64, u64, P)>);

impl<P> Owed<P> {
    fn push(&mut self, at: u64, until: u64, packet: P) {
        let after = self.0.partition_point(|(other, ..)| *other <= at);
        self.0.insert(after, (at, until, packet));
    }

    /// What was heard before `end`, timed by the line it was heard on.
    fn heard<S: Schedule<Packet = P>>(&mut self, schedule: &mut S, line: &Smoother, end: i64) {
        while let Some((position, packet)) = schedule.next_packet(Some(end)) {
            self.push(line.nanos_at(position), u64::MAX, packet);
            schedule.sent();
        }
    }

    fn next(&self) -> Option<u64> {
        self.0.first().map(|(at, ..)| *at)
    }

    fn due(&mut self, now: u64) -> Option<P> {
        self.0.retain(|(_, until, _)| now < *until);
        (self.next()? <= now).then(|| self.0.remove(0).2)
    }
}

#[derive(Default)]
struct Leads {
    lows: [i64; LEADS],
    len: usize,
    next: usize,
    /// How late the first buffer seen was told, until enough are.
    first_late: u64,
}

impl Leads {
    fn push(&mut self, low: i64) {
        self.lows[self.next] = low;
        self.next = (self.next + 1) % LEADS;
        self.len = (self.len + 1).min(LEADS);
    }

    /// How far past what is rendered a frame may go.
    fn slack(&self) -> u64 {
        // A stall this soon is held back too, but not a device that tells its buffers late.
        if self.len < 3 {
            return self.first_late + STALL_NANOS;
        }
        let mut lows = self.lows;
        lows[..self.len].sort_unstable();
        lows[self.len / 2].min(0).unsigned_abs()
    }
}

impl<S: Schedule> Run<S> {
    fn run(&mut self) {
        let mut feed: Option<Feed<S::Track>> = None;
        let mut schedule: Option<S> = None;
        // The track the schedule is for; `None` until there is one to build.
        let mut following: Option<Option<S::Track>> = None;
        let mut fresh = false;
        let mut smoother = Smoother::new(48_000);
        let mut generation = None;
        let mut playing = false;
        // The packet of a break, and when.
        let mut pending: Option<(u64, S::Packet)> = None;
        let mut owed = Owed(Vec::new());
        // B of the loop the anchors last read played, or where a stall cut them off: the line read
        // never went past it.
        let mut stopped_at: Option<i64> = None;
        let mut watch = SwitchWatch::default();
        let mut switched: Option<(i64, u64)> = None;
        let mut failures = 0;
        let mut rendered = u64::MAX;
        let mut leads = Leads::default();
        // A load is on its way: what the track before still had due stays unsent.
        let mut loading = false;
        // The clock run on into, while the line before is still sent.
        let mut incoming: Option<Feed<S::Track>> = None;
        // The line before a clock run on into, until that clock's first anchor shows it goes on.
        let mut line_before: Option<Smoother> = None;
        // Each switch fed before it is heard, in order: a next track shorter than what is rendered
        // ahead is fed with the one after it before the track before it is heard out.
        let mut before_switch: Vec<(Option<S::Track>, u64, u64)> = Vec::new();
        let mut after_track = false;
        // Fed when all that is rendered was heard: when, until when that was, and its anchor.
        let mut joined: Option<(u64, u64, Anchor)> = None;
        // Fed before its clock first rendered.
        let mut from_start = false;
        while !self.stop.load(Ordering::Acquire) {
            while let Some(packet) = owed.due(self.epoch.elapsed().as_nanos() as u64) {
                self.deliver(&packet, &mut failures);
            }
            let soon = self.epoch.elapsed() + LOOK;
            let heard = incoming.take_if(|waiting| runs_on_heard(waiting, soon, playing));
            let inbox = std::iter::from_fn(|| self.inbox.try_recv().ok());
            for next in heard.into_iter().chain(inbox) {
                if let Some(waiting) = &incoming {
                    if one_clock(waiting, &next) {
                        // A later feed of the same clock: it still runs on.
                        incoming = Some(Feed {
                            runs_on: true,
                            ..next
                        });
                        continue;
                    }
                    incoming = None;
                }
                // Only a new next track: what is being sent goes on undisturbed.
                let same_clock = feed.as_ref().is_some_and(|old| one_clock(old, &next));
                if !same_clock && next.runs_on && playing && !runs_on_heard(&next, soon, playing) {
                    incoming = Some(next);
                    continue;
                }
                let goes_on = !same_clock
                    && next.runs_on
                    && feed.as_ref().is_some_and(|old| {
                        old.track == next.track
                            && old.engine_rate == next.engine_rate
                            && old.offset_frames == next.offset_frames
                    });
                if goes_on {
                    line_before = Some(smoother);
                    smoother = Smoother::new(next.engine_rate);
                    generation = None;
                    rendered = u64::MAX;
                    leads = Leads::default();
                    watch.new_clock();
                    before_switch.clear();
                } else if !same_clock {
                    // Run on into, the new clock may be a little behind and send them itself.
                    let line = S::PAST_BREAKS && playing && !next.runs_on;
                    if let (Some(schedule), Some(old), Some(seen)) =
                        (schedule.as_mut().filter(|_| line), &feed, generation)
                    {
                        let now = self.epoch.elapsed().as_nanos() as u64;
                        let until = old.map.heard_rendered_until();
                        let rendered = rendered_end(&old.map, until, seen, old.engine_rate);
                        let mut end = smoother.position_at(now).min(rendered);
                        end = stopped_at.map_or(end, |b| end.min(b));
                        // Changed as it paused, before the pause was seen here.
                        let ended = old.map.end_of(seen);
                        if let Some(at) = ended.and_then(|ended| line_end(ended, old.engine_rate)) {
                            end = end.min(at);
                        }
                        owed.heard(schedule, &smoother, end);
                    }
                    line_before = None;
                    smoother = Smoother::new(next.engine_rate);
                    following = None;
                    generation = None;
                    pending = None;
                    watch = SwitchWatch::default();
                    switched = None;
                    rendered = u64::MAX;
                    leads = Leads::default();
                    before_switch.clear();
                    joined = None;
                    from_start = false;
                } else if let Some(old) = &feed {
                    before_switch.retain(|(_, loads, _)| next.loaded <= *loads);
                    if let Some(from) = watch.feed_changed(old, &next) {
                        before_switch.push((old.track.clone(), old.loads, from));
                    }
                }
                feed = Some(next);
                fresh = true;
            }
            let Some(feed) = &feed else {
                thread::sleep(IDLE);
                continue;
            };
            // The clock before renders no more: what it would hold back is sent on time.
            let until = match incoming {
                Some(_) => u64::MAX,
                None => feed.map.heard_rendered_until(),
            };
            from_start |= until == u64::MAX;
            if until != rendered {
                let now = self.epoch.elapsed().as_nanos() as u64;
                if rendered == u64::MAX {
                    leads.first_late = now.saturating_sub(feed.map.read().at_nanos);
                } else if until != u64::MAX {
                    // How far ahead of now the device had rendered, just before it rendered again.
                    leads.push(rendered as i64 - now as i64);
                }
                rendered = until;
            }
            // Past it nothing is rendered yet, by more than this device's buffers are heard before
            // they render: a pause would land behind it.
            let sure = until.saturating_add(leads.slack());
            // No further ahead than this, so the jumps of a loop come one by one.
            let ahead = self.epoch.elapsed() + LOOK;
            let InEffect {
                anchor, loop_end, ..
            } = feed.map.in_effect(ahead.as_nanos() as u64);
            before_switch.retain(|(_, _, from)| anchor.loads < *from);
            // Rendered ahead, the switch is fed before it is heard: until then the track before
            // goes on, or what it still had due is lost.
            let going_on = before_switch
                .iter()
                .find(|(_, loads, _)| anchor.loads >= *loads)
                .map(|(track, _, _)| track.as_ref());
            // Nothing rendered yet, or still the track before this feed's.
            if anchor.at_nanos == 0 || (anchor.loads < feed.loads && going_on.is_none()) {
                let line = S::PAST_BREAKS && playing && !loading;
                if let (Some(schedule), Some(seen)) =
                    (schedule.as_mut().filter(|_| line), generation)
                {
                    let now = self.epoch.elapsed().as_nanos() as u64;
                    let rendered = rendered_end(&feed.map, until, seen, feed.engine_rate);
                    let heard = smoother.position_at(now).min(rendered);
                    let end = stopped_at.map_or(heard, |b| heard.min(b));
                    owed.heard(schedule, &smoother, end);
                }
                loading = true;
                self.rest(IDLE, owed.next());
                continue;
            }
            // The device stalled, or tells its buffers late: the next render shows which.
            if S::PAST_BREAKS && !from_start && following.is_none() && anchor.playing {
                let now = self.epoch.elapsed().as_nanos() as u64;
                if now > until && joined.get_or_insert((now, until, anchor)).1 == until {
                    rendered = u64::MAX;
                    self.rest(IDLE, owed.next());
                    continue;
                }
            }
            // What was waiting goes out by the new line: nothing sent twice or jumped over. Off it,
            // the break below locates anew.
            let went_on = line_before.take().filter(|line| {
                let off = line.position_at(anchor.at_nanos) - anchor.position;
                let slack = i64::from(feed.engine_rate) * RUN_ON_SLACK_MS / 1000;
                anchor.playing && playing && off.abs() <= slack
            });
            if went_on.is_some() {
                generation = Some(anchor.generation);
            }
            if let Some(seen) = watch.see(feed, anchor) {
                switched = Some(seen);
            }
            let wanted = match (&feed.next, going_on) {
                (_, Some(track)) => track,
                (Some((track, from, _)), None) if anchor.loads >= *from => Some(track),
                _ => feed.track.as_ref(),
            };
            let same_track = following.as_ref().map(Option::as_ref) == Some(wanted);
            if same_track && fresh {
                let heard = generation.map_or(i64::MIN, |_| {
                    let line = went_on.as_ref().unwrap_or(&smoother);
                    line.position_at(self.epoch.elapsed().as_nanos() as u64)
                });
                let refreshed = schedule
                    .as_mut()
                    .zip(wanted)
                    .is_some_and(|(schedule, track)| schedule.refresh(track, heard));
                if refreshed {
                    pending = None;
                }
            }
            fresh = false;
            // Read ahead, a break can be seen while what is before it is still heard: all of that
            // is owed, timed by the line before.
            let broken = generation
                .filter(|seen| *seen != anchor.generation && !loading)
                .and_then(|seen| feed.map.end_of(seen))
                .and_then(|ended| Some((ended.then?.at_nanos, line_end(ended, feed.engine_rate)?)));
            loading = false;
            if let (Some((break_at, told)), Some(schedule)) = (
                broken,
                schedule.as_mut().filter(|_| playing && pending.is_none()),
            ) {
                let end = if sure < break_at.saturating_sub(SPARE_NANOS) {
                    told.min(smoother.position_at(sure) + 1)
                } else {
                    told
                };
                while let Some((position, packet)) = schedule.next_packet(Some(end)) {
                    // Before what the break begins with, wherever the smoothed line puts it.
                    let latest = if position < told {
                        break_at.saturating_sub(SPARE_NANOS)
                    } else {
                        let past = (position - told) as f64 * 1e9 / f64::from(feed.engine_rate);
                        break_at + past as u64
                    };
                    let at = smoother.nanos_at(position).min(latest);
                    let until = if S::PAST_BREAKS { u64::MAX } else { break_at };
                    owed.push(at, until, packet);
                    schedule.sent();
                }
            }
            if !same_track {
                // Seen late, a track after another or after none on this clock is late, not begun
                // before: only the first track a new clock is followed for may have begun before.
                after_track = following.is_some();
                following = Some(wanted.cloned());
                schedule =
                    wanted.map(|track| S::for_track(track, feed.engine_rate, feed.offset_frames));
                generation = None;
                pending = None;
            }
            let Some(schedule) = schedule.as_mut() else {
                self.rest(IDLE, owed.next());
                continue;
            };
            // Where the transport was heard until this anchor, if it is a break of the same track:
            // after a stall, not as far as the line would be by now.
            let before = generation.map(|_| {
                let heard = smoother.position_at(anchor.at_nanos);
                let ends = [stopped_at, broken.map(|(_, told)| told)];
                ends.into_iter().flatten().fold(heard, i64::min)
            });
            // Rendered ahead again, the line before a stall would run on over what was not heard.
            let nanos_per_sample = 1e9 / f64::from(feed.engine_rate);
            let stall = feed.map.stall_after(&anchor, nanos_per_sample);
            stopped_at = loop_end.into_iter().chain(stall).min();
            smoother.update(anchor);
            if generation != Some(anchor.generation) {
                let looped =
                    generation.is_some_and(|seen| feed.map.looped(seen, anchor.generation));
                generation = Some(anchor.generation);
                playing = anchor.playing;
                let (position, at, at_switch) = restart(&anchor, &smoother, switched.take());
                let late_track = std::mem::take(&mut after_track);
                let joined = joined.take().filter(|_| !late_track);
                let broke = joined.is_some_and(|(.., last)| last.generation != anchor.generation);
                let began = match feed.map.began(anchor.generation) {
                    Some(began) if !at_switch => {
                        // A sender that saw no break before this one started in the middle of
                        // it: what was heard before it started is not late, it is gone. The
                        // anchor in effect is often already heard, so `heard` may be past it.
                        let late = if before.is_some() || late_track || broke {
                            LATE_MAX_MS
                        } else {
                            0
                        };
                        let late = late * i64::from(feed.engine_rate) / 1000;
                        let now = self.epoch.elapsed().as_nanos() as u64;
                        // What a stall cuts off is still to be heard, by a later line.
                        let heard_at = |nanos| {
                            let heard = smoother.position_at(nanos);
                            stall.map_or(heard, |stall| heard.min(stall))
                        };
                        let heard = match joined {
                            Some((at, until, last)) if !broke => {
                                let end = position_at_break(last, until, feed.engine_rate);
                                heard_at(at).max(end)
                            }
                            _ => heard_at(now).saturating_sub(late),
                        };
                        began.max(heard)
                    }
                    _ => position,
                };
                pending = schedule
                    .locate_packet(position, began, before.filter(|_| !looped))
                    .map(|packet| (at, packet));
            }
            let on_line = playing && smoother.generation() == generation;
            let now = self.epoch.elapsed().as_nanos() as u64;
            // A callback late by more than `LOOK` would put what is at the break before it.
            let ended = generation.and_then(|seen| feed.map.end_of(seen));
            let end = ended.and_then(|ended| line_end(ended, feed.engine_rate));
            let end = end.into_iter().chain(loop_end).min();
            let heard_to = generation.map_or(i64::MIN, |seen| {
                rendered_end(&feed.map, until, seen, feed.engine_rate)
            });
            let heard_to = end.into_iter().chain(stall).fold(heard_to, i64::min);
            // The line jumps once the device renders again: what was heard keeps its time.
            if S::PAST_BREAKS && on_line && now > sure.saturating_add(STALL_NANOS) {
                owed.heard(schedule, &smoother, heard_to);
            }
            // Timed by the line as it is now: after a jump, by where the sound is heard.
            let mut heard = false;
            // One not sure yet, of another destination, while a heard one waits.
            let mut held_at = None;
            let next = match pending.take() {
                Some((at, packet)) => Some((at, packet, false)),
                None if on_line => {
                    let timed = |(position, packet)| (smoother.nanos_at(position), packet, true);
                    // One sent ahead of its sound is not kept by a stall before it: that sound
                    // is still to come.
                    let next = (schedule.next_packet(end))
                        .filter(|(position, _)| stall.is_none_or(|stall| *position < stall))
                        .or_else(|| schedule.next_packet(end.into_iter().chain(stall).min()))
                        .map(timed);
                    // Heard already, one waits for its own time only, never for a render.
                    held_at = (next.as_ref().map(|(at, ..)| *at))
                        .filter(|at| S::PAST_BREAKS && *at > sure);
                    let waiting =
                        held_at.and_then(|_| schedule.next_packet(Some(heard_to)).map(timed));
                    heard = waiting.is_some();
                    waiting.or(next)
                }
                None => None,
            };
            let Some((at, packet, scheduled)) = next else {
                self.rest(IDLE, owed.next());
                continue;
            };
            let now = self.epoch.elapsed().as_nanos() as u64;
            let unsure = at > sure && !heard;
            let after_owed = owed.next().is_some_and(|owed| owed <= at);
            if at > now || unsure || after_owed {
                if at > now || after_owed {
                    let first = owed.next().map_or(at, |owed| owed.min(at));
                    // Past its time, the held one waits for a render, looked for every `IDLE`.
                    let (first, most) = match held_at {
                        Some(held) if held > now => (first.min(held), STEP),
                        Some(_) => (first, IDLE),
                        None => (first, STEP),
                    };
                    (self.wait)(Duration::from_nanos(first.saturating_sub(now)).min(most));
                } else {
                    self.rest(IDLE, owed.next());
                }
                if !scheduled {
                    pending = Some((at, packet));
                }
                continue;
            }
            self.deliver(&packet, &mut failures);
            if scheduled {
                schedule.sent();
            }
        }
    }

    /// No longer than until what is owed next.
    fn rest(&mut self, most: Duration, owed: Option<u64>) {
        match owed {
            Some(at) => {
                let now = self.epoch.elapsed().as_nanos() as u64;
                (self.wait)(Duration::from_nanos(at.saturating_sub(now)).min(most));
            }
            None => thread::sleep(most),
        }
    }

    /// Never gives up: a network back after a blip gets its timecode again.
    fn deliver(&mut self, packet: &S::Packet, failures: &mut u32) {
        match (self.send)(packet) {
            Ok(()) => {
                if *failures >= FAILURES {
                    *self.failed.lock().unwrap_or_else(PoisonError::into_inner) = None;
                }
                *failures = 0;
            }
            Err(why) => {
                *failures += 1;
                if *failures >= FAILURES {
                    *self.failed.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn playing(position: i64, at_nanos: u64) -> (Anchor, Smoother) {
        let anchor = Anchor {
            position,
            at_nanos,
            playing: true,
            generation: 5,
            loads: 2,
        };
        let mut smoother = Smoother::new(SR);
        smoother.update(anchor);
        (anchor, smoother)
    }

    #[test]
    fn a_clock_standing_before_its_run_on_waits_only_while_the_line_before_plays() {
        let map = Arc::new(TimeMap::default());
        let stands = Anchor {
            position: 0,
            at_nanos: 10_000_000,
            playing: false,
            generation: 2,
            loads: 1,
        };
        map.publish(stands);
        map.publish(Anchor {
            at_nanos: 50_000_000,
            playing: true,
            generation: 3,
            ..stands
        });
        let running_into = feed(&map, 1, None);
        let soon = Duration::from_millis(20);
        assert!(!runs_on_heard(&running_into, soon, true));
        assert!(runs_on_heard(&running_into, soon, false));
    }

    #[test]
    fn a_clock_standing_on_or_heard_playing_lets_the_line_before_go() {
        let map = Arc::new(TimeMap::default());
        let stands = Anchor {
            position: 0,
            at_nanos: 10_000_000,
            playing: false,
            generation: 2,
            loads: 1,
        };
        map.publish(stands);
        map.publish(Anchor {
            at_nanos: 50_000_000,
            playing: true,
            generation: 3,
            ..stands
        });
        let running_into = feed(&map, 1, None);
        assert!(runs_on_heard(
            &running_into,
            Duration::from_millis(60),
            true
        ));
        // Paused before its run on was heard: the line before, gone, must not run on meanwhile.
        map.publish(Anchor {
            at_nanos: 70_000_000,
            playing: false,
            generation: 4,
            ..stands
        });
        assert!(runs_on_heard(
            &running_into,
            Duration::from_millis(20),
            true
        ));
    }

    fn feed(map: &Arc<TimeMap>, loads: u64, next: Option<(u64, i64)>) -> Feed {
        Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some((FrameRate::F30, 0)),
            offset_frames: 0,
            loads,
            loaded: 0,
            next: next.map(|(from, first)| ((FrameRate::F30, 0), from, first)),
            runs_on: false,
        }
    }

    fn heard(loads: u64, position: i64, at_nanos: u64) -> Anchor {
        Anchor {
            position,
            at_nanos,
            playing: true,
            generation: loads,
            loads,
        }
    }

    #[test]
    fn a_switch_is_spotted_at_the_first_anchor_of_the_next_track() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        assert_eq!(
            watch.see(&a, heard(2, 1_200, 1_030_000_000)),
            Some((-1_200, 1_000_000_000))
        );
    }

    #[test]
    fn a_switch_is_spotted_when_the_feed_for_it_comes_first() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        // The control thread has seen the switch and set C to follow B before this thread
        // reads B's first anchor.
        let b = feed(&map, 2, Some((3, -2_400)));
        watch.feed_changed(&a, &b);
        assert_eq!(
            watch.see(&b, heard(2, 1_200, 1_030_000_000)),
            Some((-1_200, 1_000_000_000))
        );
        assert_eq!(watch.see(&b, heard(2, 2_400, 1_055_000_000)), None);
    }

    #[test]
    fn two_switches_fed_before_the_first_is_heard_are_both_spotted() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        // B is shorter than what is rendered ahead: C follows it before B's first anchor is read.
        let b = feed(&map, 2, Some((3, -2_400)));
        assert_eq!(watch.feed_changed(&a, &b), Some(2));
        let c = feed(&map, 3, None);
        assert_eq!(watch.feed_changed(&b, &c), Some(3));
        assert_eq!(
            watch.see(&c, heard(2, 1_200, 1_030_000_000)),
            Some((-1_200, 1_000_000_000))
        );
        assert_eq!(watch.see(&c, heard(2, 2_400, 1_055_000_000)), None);
        assert_eq!(
            watch.see(&c, heard(3, 3_600, 1_130_000_000)),
            Some((-2_400, 1_055_000_000))
        );
        assert_eq!(watch.see(&c, heard(3, 4_800, 1_155_000_000)), None);
    }

    #[test]
    fn loading_another_track_after_the_switch_was_fed_is_not_that_switch() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        let b = feed(&map, 2, None);
        assert_eq!(watch.feed_changed(&a, &b), Some(2));
        let other = Feed {
            track: Some((FrameRate::F25, 90_000)),
            loaded: 3,
            ..feed(&map, 3, None)
        };
        assert_eq!(watch.feed_changed(&b, &other), None);
        assert_eq!(watch.see(&other, heard(3, 0, 1_030_000_000)), None);
    }

    #[test]
    fn a_switch_carried_on_the_clock_before_is_not_spotted_on_the_new_one() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        let b = feed(&map, 2, None);
        assert_eq!(watch.feed_changed(&a, &b), Some(2));
        // Lost before B is heard: the silent clock numbers its loads from 0 again.
        watch.new_clock();
        let silent = Arc::new(TimeMap::default());
        let on = feed(&silent, 1, None);
        assert_eq!(watch.see(&on, heard(1, 2_400, 1_100_000_000)), None);
        let loaded = feed(&silent, 2, None);
        assert_eq!(watch.see(&loaded, heard(2, 0, 1_150_000_000)), None);
    }

    #[test]
    fn a_switch_promised_again_by_the_feed_wins_over_the_one_carried() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        let b = feed(&map, 2, Some((2, -2_400)));
        assert_eq!(watch.feed_changed(&a, &b), Some(2));
        assert_eq!(
            watch.see(&b, heard(2, 1_200, 1_030_000_000)),
            Some((-2_400, 1_000_000_000))
        );
    }

    #[test]
    fn loading_another_track_while_one_is_promised_is_not_a_switch() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, Some((2, -1_200)));
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        let other = Feed {
            track: Some((FrameRate::F25, 90_000)),
            ..feed(&map, 3, None)
        };
        watch.feed_changed(&a, &other);
        assert_eq!(watch.see(&other, heard(3, 0, 1_030_000_000)), None);
    }

    #[test]
    fn a_load_of_the_next_track_is_not_its_switch() {
        let map = Arc::new(TimeMap::default());
        let a = Feed {
            loaded: 1,
            ..feed(&map, 1, Some((2, -1_200)))
        };
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        let loaded = Feed {
            loaded: 3,
            ..feed(&map, 3, None)
        };
        assert_eq!(watch.feed_changed(&a, &loaded), None);
        assert_eq!(watch.see(&loaded, heard(3, -1_200, 1_030_000_000)), None);
    }

    #[test]
    fn a_new_load_is_not_a_switch() {
        let map = Arc::new(TimeMap::default());
        let a = feed(&map, 1, None);
        let mut watch = SwitchWatch::default();
        assert_eq!(watch.see(&a, heard(1, 96_000, 1_000_000_000)), None);
        let b = feed(&map, 2, Some((3, -2_400)));
        watch.feed_changed(&a, &b);
        assert_eq!(watch.see(&b, heard(2, 0, 1_030_000_000)), None);
    }

    #[test]
    fn a_switch_locates_at_the_start_of_the_next_track() {
        let (anchor, smoother) = playing(2_400, 1_000_000_000);
        // 2 400 samples at 48 kHz are 50 ms.
        assert_eq!(
            restart(&anchor, &smoother, Some((0, 900_000_000))),
            (0, 950_000_000, true)
        );
        assert_eq!(
            restart(&anchor, &smoother, Some((-1_200, 800_000_000))),
            (-1_200, 925_000_000, true)
        );
    }

    #[test]
    fn a_break_just_after_the_switch_locates_where_the_track_is() {
        // Started before the last anchor of the old track: a seek moved it since the switch.
        let (anchor, smoother) = playing(96_000, 1_000_000_000);
        assert_eq!(
            restart(&anchor, &smoother, Some((0, 990_000_000))),
            (96_000, 1_000_000_000, false)
        );
        assert_eq!(
            restart(&anchor, &smoother, None),
            (96_000, 1_000_000_000, false)
        );
    }

    #[test]
    fn a_pause_at_the_switch_locates_where_it_stopped() {
        // Three frames of 30 fps into the next track.
        let (mut anchor, _) = playing(4_800, 1_000_000_000);
        anchor.playing = false;
        anchor.generation = 6;
        let mut smoother = Smoother::new(SR);
        smoother.update(anchor);
        assert_eq!(
            restart(&anchor, &smoother, Some((0, 900_000_000))),
            (4_800, 1_000_000_000, false)
        );
    }

    #[test]
    fn a_seek_at_the_switch_locates_at_the_seek() {
        // Seeked ten seconds in, but its start would still be after the old track's last anchor.
        let (anchor, smoother) = playing(480_000, 20_000_000_000);
        assert_eq!(
            restart(&anchor, &smoother, Some((0, 9_950_000_000))),
            (480_000, 20_000_000_000, false)
        );
    }

    #[test]
    fn a_next_track_starting_on_the_anchor_is_still_a_switch() {
        // Its first sample is the anchor's own: the start of the track, not where it is heard.
        let (anchor, smoother) = playing(2_400, 1_000_000_000);
        assert_eq!(
            restart(&anchor, &smoother, Some((2_400, 900_000_000))),
            (2_400, 1_000_000_000, true)
        );
    }

    /// When each of the sender's sleeps woke, and how late.
    type Wakes = Arc<Mutex<Vec<(Instant, Duration)>>>;

    fn timed_wait() -> (Box<dyn FnMut(Duration) + Send>, Wakes) {
        let wakes: Wakes = Arc::default();
        let woke = wakes.clone();
        let wait = Box::new(move |wait: Duration| {
            let asleep = Instant::now();
            spin_sleep::sleep(wait);
            let late = asleep.elapsed().saturating_sub(wait);
            woke.lock().unwrap().push((Instant::now(), late));
        });
        (wait, wakes)
    }

    fn latest_wake_after(wakes: &Mutex<Vec<(Instant, Duration)>>, after: Instant) -> Duration {
        (wakes.lock().unwrap().iter())
            .filter(|(woke, _)| *woke > after)
            .map(|(_, late)| *late)
            .max()
            .unwrap_or_default()
    }

    /// The longest gap between Art-Net packets across a loss: the old clock renders no more and
    /// the one run on into, at `rate`, is first heard 155 ms on, as the silent clock with 100 ms
    /// of delay. With it, how late the sender's sleeps woke at worst from the last packet before
    /// the loss.
    fn longest_gap_across_a_loss(runs_on: bool, rate: u32) -> (Duration, Duration) {
        use crate::outputs::artnet::ArtnetSchedule;
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let sent: Arc<Mutex<Vec<Instant>>> = Arc::default();
        let record = sent.clone();
        let send = Box::new(move |_: &[u8; 19]| {
            record.lock().unwrap().push(Instant::now());
            Ok(())
        });
        let (wait, wakes) = timed_wait();
        let sender =
            TimecodeSender::start_waiting::<ArtnetSchedule>("test", send, epoch, wait).unwrap();
        let began = nanos();
        let on_line_at = |rate: u32, at_nanos: u64| Anchor {
            position: ((at_nanos - began) * u64::from(rate) / 1_000_000_000) as i64,
            at_nanos,
            playing: true,
            generation: 1,
            loads: 0,
        };
        let old = Arc::new(TimeMap::default());
        sender.feed(feed(&old, 0, None));
        for _ in 0..30 {
            old.publish(on_line_at(SR, nanos()));
            old.rendered_until(nanos() + 20_000_000);
            thread::sleep(Duration::from_millis(10));
        }
        let lost = Instant::now();
        let new = Arc::new(TimeMap::default());
        let heard = nanos() + 155_000_000;
        new.publish(on_line_at(rate, heard));
        sender.feed(Feed {
            runs_on,
            engine_rate: rate,
            ..feed(&new, 0, None)
        });
        while lost.elapsed() < Duration::from_millis(400) {
            new.publish(on_line_at(rate, nanos().max(heard)));
            thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let sent = sent.lock().unwrap();
        let from = sent.iter().rposition(|at| *at < lost).unwrap();
        let gap = (sent[from..].windows(2))
            .map(|two| two[1] - two[0])
            .max()
            .unwrap();
        (gap, latest_wake_after(&wakes, sent[from]))
    }

    #[test]
    fn a_clock_run_on_into_is_sent_on_while_it_is_not_heard() {
        // A frame is 33 ms at 30 fps: a sleep 67 ms late makes a gap past 100 ms.
        sent_on_unless_late(
            || longest_gap_across_a_loss(true, SR),
            Duration::from_millis(100),
            Duration::from_millis(67),
        );
    }

    /// The device lost played at another rate than the silent clock run on into: the line
    /// before cannot go on as the new one, and is sent on only while the new clock waits.
    #[test]
    fn a_clock_at_another_rate_run_on_into_is_sent_on_while_it_is_not_heard() {
        sent_on_unless_late(
            || longest_gap_across_a_loss(true, 44_100),
            Duration::from_millis(100),
            Duration::from_millis(67),
        );
    }

    #[test]
    fn another_clock_is_still_waited_for() {
        // A late sleep only makes the gap longer.
        let (gap, _) = longest_gap_across_a_loss(false, SR);
        assert!(gap > Duration::from_millis(120), "{gap:?}");
    }

    /// The longest gap between Art-Net packets once the clock renders no more, its last anchor
    /// still playing; `told`: its map says it renders no more. With it, how late the sender's
    /// sleeps woke at worst from the last packet before that on.
    fn longest_gap_once_rendering_stops(told: bool) -> (Duration, Duration) {
        use crate::outputs::artnet::ArtnetSchedule;
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let sent: Arc<Mutex<Vec<Instant>>> = Arc::default();
        let record = sent.clone();
        let send = Box::new(move |_: &[u8; 19]| {
            record.lock().unwrap().push(Instant::now());
            Ok(())
        });
        let (wait, wakes) = timed_wait();
        let sender =
            TimecodeSender::start_waiting::<ArtnetSchedule>("test", send, epoch, wait).unwrap();
        let began = nanos();
        let map = Arc::new(TimeMap::default());
        sender.feed(feed(&map, 0, None));
        for _ in 0..30 {
            let at_nanos = nanos();
            map.publish(Anchor {
                position: ((at_nanos - began) * 48 / 1_000_000) as i64,
                at_nanos,
                playing: true,
                generation: 1,
                loads: 0,
            });
            // Ahead by more than a late sleep: the told case must not stand on its own.
            map.rendered_until(at_nanos + 50_000_000);
            thread::sleep(Duration::from_millis(10));
        }
        let stopped = Instant::now();
        if told {
            map.renders_no_more();
        }
        thread::sleep(Duration::from_millis(300));
        drop(sender);
        let mut sent = sent.lock().unwrap().clone();
        // A stand to the end counts too.
        sent.push(Instant::now());
        let from = sent.iter().rposition(|at| *at < stopped).unwrap();
        let gap = (sent[from..].windows(2))
            .map(|two| two[1] - two[0])
            .max()
            .unwrap();
        (gap, latest_wake_after(&wakes, sent[from]))
    }

    /// Up to three runs of `run`, (gap, latest wake): a gap under `within` passes, a longer one
    /// only with a sleep woken `late` or later.
    fn sent_on_unless_late(
        run: impl Fn() -> (Duration, Duration),
        within: Duration,
        late: Duration,
    ) {
        for k in 1..=3 {
            let (gap, woke) = run();
            if gap < within {
                return;
            }
            assert!(woke >= late, "{gap:?}, slept {woke:?} late at worst");
            eprintln!("run {k}: a gap of {gap:?}, a sleep {woke:?} late");
        }
        // Linux sleeps as asked: there, three late runs are a fault.
        if cfg!(target_os = "linux") {
            panic!("the sleeps woke late in every run");
        }
        // Past libtest's capture, which shows only what failing tests print.
        use std::io::Write;
        let test = std::thread::current().name().unwrap_or("?").to_string();
        let _ = writeln!(
            std::io::stderr(),
            "{test} not checked: the sleeps woke late in every run"
        );
    }

    #[test]
    fn a_clock_that_renders_no_more_is_sent_on() {
        // A frame is 33 ms at 30 fps: a sleep 27 ms late makes a gap past 60 ms.
        sent_on_unless_late(
            || longest_gap_once_rendering_stops(true),
            Duration::from_millis(60),
            Duration::from_millis(27),
        );
    }

    #[test]
    fn a_clock_that_stops_rendering_unsaid_is_held() {
        // A late sleep only makes the gap longer.
        let (gap, _) = longest_gap_once_rendering_stops(false);
        assert!(gap > Duration::from_millis(200), "{gap:?}");
    }
}
