//! The thread that sends a timecode output on time, following the audio side's time map.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use thread_priority::{set_current_thread_priority, ThreadPriority};
use timecode::FrameRate;

use crate::timemap::{Anchor, Smoother, TimeMap};

/// Which packet goes out at which engine sample, for one track.
pub(crate) trait Schedule: Send + 'static {
    type Packet: Send + 'static;

    fn for_track(rate: FrameRate, engine_rate: u32, origin_frame: u64, offset_frames: i32) -> Self;
    /// The packet sent at a break, which also restarts the schedule there.
    fn locate_packet(&mut self, position: i64) -> Self::Packet;
    fn next_packet(&mut self) -> (i64, Self::Packet);
}

/// What the sender follows: the time map of the audio side, and the track it plays.
pub(crate) struct Feed {
    pub map: Arc<TimeMap>,
    pub engine_rate: u32,
    /// Frame rate and the timecode frame of the music's first sample.
    pub track: Option<(FrameRate, u64)>,
    pub offset_frames: i32,
    /// The number of the track's load: until the audio side has applied it, its time map
    /// still shows the old track.
    pub loads: u64,
    /// The track set to follow at the end: frame rate, timecode frame of its first sample, the
    /// number from which the audio side plays it, and its first engine sample.
    pub next: Option<(FrameRate, u64, u64, i64)>,
}

const IDLE: Duration = Duration::from_millis(2);
/// The longest sleep while a packet waits, so that a break is seen soon.
const LOOK: Duration = Duration::from_millis(4);
const FAILURES: u32 = 3;
/// Four 1024-sample blocks at 48 kHz, about what a late silent clock renders at once; a seek
/// made that close to the start of the next track is not one a person makes.
const SWITCH_WINDOW_NANOS: u64 = 100_000_000;

type SendPacket<P> = Box<dyn FnMut(&P) -> Result<(), String> + Send>;

pub(crate) struct TimecodeSender {
    feeds: Sender<Feed>,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl TimecodeSender {
    pub(crate) fn start<S: Schedule>(
        name: &str,
        send: SendPacket<S::Packet>,
        epoch: Instant,
    ) -> std::io::Result<TimecodeSender> {
        let (feeds, inbox) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(Mutex::new(None));
        let mut run = Run::<S> {
            send,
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

    pub(crate) fn feed(&self, feed: Feed) {
        let _ = self.feeds.send(feed);
    }

    /// Why the sender gave up, once it has.
    pub(crate) fn failed(&self) -> Option<String> {
        self.failed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for TimecodeSender {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Where and when a schedule starts again at a new generation of the time map. `switched`: the
/// first sample of the next track the audio side just moved to, and when the last anchor of the
/// track before was heard.
fn restart(anchor: &Anchor, smoother: &Smoother, switched: Option<(i64, u64)>) -> (i64, u64) {
    // The first anchor seen of the next track may be well into it; its start is on the same line.
    // Not when this break is a pause or a seek made just after the switch.
    if let Some((first, since)) = switched {
        let at = smoother.nanos_at(first);
        if anchor.playing
            && at >= since
            && anchor.at_nanos.saturating_sub(at) <= SWITCH_WINDOW_NANOS
        {
            return (first, at);
        }
    }
    (anchor.position, anchor.at_nanos)
}

/// Spots the moment the audio side moves on to the next track.
#[derive(Default)]
struct SwitchWatch {
    last: Option<Anchor>,
    /// The switch the feed before promised, when the feed for the track after it came before
    /// this thread saw the switch: from which load, and the track's first sample.
    carried: Option<(u64, i64)>,
}

impl SwitchWatch {
    /// A new feed on the same clock replaces `old`.
    fn feed_changed(&mut self, old: &Feed, new: &Feed) {
        let Some((rate, origin, from, first)) = old.next else {
            return;
        };
        let unseen = self.last.is_none_or(|last| last.loads < from);
        if unseen && new.loads >= from && new.track == Some((rate, origin)) {
            self.carried = Some((from, first));
        }
    }

    /// The first sample of the next track and when the last anchor before it was heard, once
    /// `anchor` is the first one seen of that track.
    fn see(&mut self, feed: &Feed, anchor: Anchor) -> Option<(i64, u64)> {
        let promised = feed.next.map(|(_, _, from, first)| (from, first));
        let mut switched = None;
        if let Some(before) = self.last {
            for (from, first) in [self.carried, promised].into_iter().flatten() {
                if before.loads < from && anchor.loads >= from {
                    switched = Some((first, before.at_nanos));
                }
            }
        }
        if self.carried.is_some_and(|(from, _)| anchor.loads >= from) {
            self.carried = None;
        }
        self.last = Some(anchor);
        switched
    }
}

struct Run<S: Schedule> {
    send: SendPacket<S::Packet>,
    inbox: Receiver<Feed>,
    epoch: Instant,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
}

impl<S: Schedule> Run<S> {
    fn run(&mut self) {
        let mut feed: Option<Feed> = None;
        let mut schedule: Option<S> = None;
        // The track the schedule is for; `None` until there is one to build.
        let mut following: Option<Option<(FrameRate, u64)>> = None;
        let mut smoother = Smoother::new(48_000);
        let mut generation = None;
        let mut playing = false;
        let mut pending: Option<(u64, S::Packet)> = None;
        let mut watch = SwitchWatch::default();
        let mut switched: Option<(i64, u64)> = None;
        let mut failures = 0;
        while !self.stop.load(Ordering::Acquire) {
            while let Ok(next) = self.inbox.try_recv() {
                // Only a new next track: what is being sent goes on undisturbed.
                let same_clock = feed.as_ref().is_some_and(|old| {
                    Arc::ptr_eq(&old.map, &next.map)
                        && old.engine_rate == next.engine_rate
                        && old.offset_frames == next.offset_frames
                });
                if !same_clock {
                    smoother = Smoother::new(next.engine_rate);
                    following = None;
                    generation = None;
                    pending = None;
                    watch = SwitchWatch::default();
                    switched = None;
                } else if let Some(old) = &feed {
                    watch.feed_changed(old, &next);
                }
                feed = Some(next);
            }
            let Some(feed) = &feed else {
                thread::sleep(IDLE);
                continue;
            };
            let anchor = feed.map.read();
            // Nothing rendered yet, or still the track before this feed's.
            if anchor.at_nanos == 0 || anchor.loads < feed.loads {
                thread::sleep(IDLE);
                continue;
            }
            if let Some(seen) = watch.see(feed, anchor) {
                switched = Some(seen);
            }
            let wanted = match feed.next {
                Some((rate, origin, from, _)) if anchor.loads >= from => Some((rate, origin)),
                _ => feed.track,
            };
            if following != Some(wanted) {
                following = Some(wanted);
                schedule = wanted.map(|(rate, origin)| {
                    S::for_track(rate, feed.engine_rate, origin, feed.offset_frames)
                });
                generation = None;
                pending = None;
            }
            let Some(schedule) = schedule.as_mut() else {
                thread::sleep(IDLE);
                continue;
            };
            smoother.update(anchor);
            if generation != Some(anchor.generation) {
                generation = Some(anchor.generation);
                playing = anchor.playing;
                let (position, at) = restart(&anchor, &smoother, switched.take());
                pending = Some((at, schedule.locate_packet(position)));
            }
            if pending.is_none() && playing && smoother.generation() == generation {
                let (position, packet) = schedule.next_packet();
                pending = Some((smoother.nanos_at(position), packet));
            }
            let Some((at, packet)) = &pending else {
                thread::sleep(IDLE);
                continue;
            };
            let now = self.epoch.elapsed().as_nanos() as u64;
            if *at > now {
                let wait = Duration::from_nanos(*at - now).min(LOOK);
                spin_sleep::sleep(wait);
                continue;
            }
            let sent = (self.send)(packet);
            pending = None;
            match sent {
                Ok(()) => failures = 0,
                Err(why) => {
                    failures += 1;
                    if failures >= FAILURES {
                        *self.failed.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
                        return;
                    }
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

    fn feed(map: &Arc<TimeMap>, loads: u64, next: Option<(u64, i64)>) -> Feed {
        Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some((FrameRate::F30, 0)),
            offset_frames: 0,
            loads,
            next: next.map(|(from, first)| (FrameRate::F30, 0, from, first)),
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
            (0, 950_000_000)
        );
        assert_eq!(
            restart(&anchor, &smoother, Some((-1_200, 800_000_000))),
            (-1_200, 925_000_000)
        );
    }

    #[test]
    fn a_break_just_after_the_switch_locates_where_the_track_is() {
        // Started before the last anchor of the old track: a seek moved it since the switch.
        let (anchor, smoother) = playing(96_000, 1_000_000_000);
        assert_eq!(
            restart(&anchor, &smoother, Some((0, 990_000_000))),
            (96_000, 1_000_000_000)
        );
        assert_eq!(restart(&anchor, &smoother, None), (96_000, 1_000_000_000));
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
            (4_800, 1_000_000_000)
        );
    }

    #[test]
    fn a_seek_at_the_switch_locates_at_the_seek() {
        // Seeked ten seconds in, but its start would still be after the old track's last anchor.
        let (anchor, smoother) = playing(480_000, 20_000_000_000);
        assert_eq!(
            restart(&anchor, &smoother, Some((0, 9_950_000_000))),
            (480_000, 20_000_000_000)
        );
    }
}
