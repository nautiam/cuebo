//! The OSC of the cues: each message goes out as its own datagram when its cue is heard.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use super::own::{self, OwnSocket};
use super::sender::{Schedule, TimecodeSender};
use crate::units::to_engine;

pub const MAX_OSC_DESTINATIONS: usize = 5;
pub const MAX_OSC_PACKET: usize = 1024;
pub const MAX_OSC_OFFSET_MS: i32 = 250;
/// A seek back shorter than this is Chase finding its place again: what was sent stays sent.
const RESEND_AFTER_MS: i64 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OscEvent {
    /// In the track's own samples.
    pub sample: i64,
    pub dest: u8,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OscDestination {
    pub target: SocketAddrV4,
    /// The address to send from; `None` lets the system choose.
    pub interface: Option<Ipv4Addr>,
    pub offset_ms: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscOutState {
    Off,
    Sending,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OscOutStatus {
    pub state: OscOutState,
    pub sent: u64,
    pub missed: u64,
}

pub trait OscSink: Send {
    fn send(&mut self, dest: u8, packet: &[u8]) -> Result<(), String>;
}

/// A track as the OSC sender sees it. Equal when it is the same track: new events or offsets
/// for it change the schedule in place.
#[derive(Clone, Debug)]
pub(crate) struct OscTrack {
    pub id: String,
    pub sample_rate: u32,
    /// Its length, in its own samples: a cue there or past it is never heard.
    pub end: i64,
    pub events: Arc<[OscEvent]>,
    pub offsets_ms: Arc<[i32]>,
}

impl PartialEq for OscTrack {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.sample_rate == other.sample_rate
    }
}

pub(crate) struct OscPacket {
    pub dest: u8,
    pub bytes: Vec<u8>,
}

/// The cues of one destination, which go out in the order they are heard.
#[derive(Default)]
struct Lane {
    /// How long after its cue a message goes out.
    offset: i64,
    /// Sample and event, by sample.
    cues: Vec<(i64, usize)>,
    cursor: usize,
    /// `cues[..=handled]` are sent or behind the playhead.
    handled: Option<usize>,
}

impl Lane {
    /// To the first cue at `position` or after it, past what was handled.
    fn seek(&mut self, position: i64) {
        let first = self.cues.partition_point(|(sample, _)| *sample < position);
        self.cursor = self.handled.map_or(first, |handled| first.max(handled + 1));
    }

    /// What was handled, matched by its place in the music.
    fn carry(&mut self, old: &Lane) {
        self.handled = old.handled.and_then(|handled| {
            let at = old.cues[handled].0;
            let before = |lane: &Lane| lane.cues.partition_point(|(sample, _)| *sample < at);
            let same = self.cues.partition_point(|(sample, _)| *sample <= at) - before(self);
            (before(self) + same.min(handled + 1 - before(old))).checked_sub(1)
        });
    }
}

pub(crate) struct OscSchedule {
    engine_rate: u32,
    track: OscTrack,
    lanes: Vec<Lane>,
    /// Cues before it were jumped over.
    floor: i64,
    /// The lane `next_packet` gave from last.
    taken: Option<usize>,
}

fn ms_to_samples(ms: i64, engine_rate: u32) -> i64 {
    ms * i64::from(engine_rate) / 1000
}

impl OscSchedule {
    fn new(track: &OscTrack, engine_rate: u32) -> Self {
        let mut schedule = OscSchedule {
            engine_rate,
            track: track.clone(),
            lanes: Vec::new(),
            floor: i64::MIN,
            taken: None,
        };
        schedule.build();
        schedule
    }

    fn build(&mut self) {
        let rate = self.engine_rate;
        let lane = |(dest, &offset): (usize, &i32)| {
            let mut cues: Vec<_> = (self.track.events.iter().enumerate())
                .filter(|(_, event)| usize::from(event.dest) == dest)
                .filter(|(_, event)| event.sample < self.track.end)
                .map(|(index, event)| {
                    let sample = to_engine(event.sample, self.track.sample_rate, rate);
                    (sample, index)
                })
                .collect();
            // Stable: cues at the same moment go out in the order they were given.
            cues.sort_by_key(|(sample, _)| *sample);
            Lane {
                offset: ms_to_samples(i64::from(offset), rate),
                cues,
                ..Lane::default()
            }
        };
        self.lanes = self.track.offsets_ms.iter().enumerate().map(lane).collect();
    }
}

impl Schedule for OscSchedule {
    type Packet = OscPacket;
    type Track = OscTrack;
    const PAST_BREAKS: bool = true;

    fn for_track(track: &OscTrack, engine_rate: u32, _offset_frames: i32) -> Self {
        OscSchedule::new(track, engine_rate)
    }

    fn refresh(&mut self, track: &OscTrack, heard: i64) -> bool {
        let same = Arc::ptr_eq(&self.track.events, &track.events)
            && Arc::ptr_eq(&self.track.offsets_ms, &track.offsets_ms)
            && self.track.end == track.end;
        if same {
            return false;
        }
        self.track = track.clone();
        let old = std::mem::take(&mut self.lanes);
        self.build();
        self.taken = None;
        for (index, lane) in self.lanes.iter_mut().enumerate() {
            let mut late = lane.offset.max(0);
            let mut unsent = None;
            if let Some(old) = old.get(index) {
                lane.carry(old);
                late = late.max(old.offset);
                unsent = old.cues.get(old.cursor).map(|(sample, _)| *sample);
            }
            // A cue added behind the playhead is behind it, not due now, whether or not one went
            // out; one that goes out late, by the old offset or the new, may still be due.
            let behind = self.floor.max(heard.saturating_sub(late));
            // Nor is the next one to send, though heard: its time may have come just now.
            lane.seek(unsent.map_or(behind, |unsent| behind.min(unsent)));
        }
        true
    }

    fn locate_packet(
        &mut self,
        _position: i64,
        began: i64,
        from: Option<i64>,
    ) -> Option<OscPacket> {
        let resend = ms_to_samples(RESEND_AFTER_MS, self.engine_rate);
        let again = from.is_none_or(|from| from.saturating_sub(began) >= resend);
        // Cues between `began` and what the sender saw first are late, not jumped over.
        self.floor = began;
        self.taken = None;
        for lane in &mut self.lanes {
            if again {
                lane.handled = None;
            }
            lane.seek(began);
        }
        None
    }

    fn next_packet(&mut self, end: Option<i64>) -> Option<(i64, OscPacket)> {
        let next = |(index, lane): (usize, &Lane)| {
            let &(sample, event) = lane.cues.get(lane.cursor)?;
            let before = end.is_none_or(|end| sample < end);
            before.then_some((sample + lane.offset, event, index))
        };
        let (at, event, lane) = self.lanes.iter().enumerate().filter_map(next).min()?;
        self.taken = Some(lane);
        let event = &self.track.events[event];
        let packet = OscPacket {
            dest: event.dest,
            bytes: event.bytes.clone(),
        };
        Some((at, packet))
    }

    fn sent(&mut self) {
        if let Some(lane) = self.taken.take() {
            let lane = &mut self.lanes[lane];
            lane.handled = Some(lane.cursor);
            lane.cursor += 1;
        }
    }
}

/// Counts for one destination, shared by the sender and the engine.
#[derive(Default)]
pub(crate) struct Counts {
    pub sent: AtomicU64,
    pub missed: AtomicU64,
}

/// The state messages go out at once from the engine's thread, beside the cue sender.
pub(crate) type SharedSink = Arc<Mutex<Box<dyn OscSink>>>;

pub(crate) fn send_counted(sink: &SharedSink, counts: &[Counts], dest: u8, packet: &[u8]) {
    let Some(count) = counts.get(usize::from(dest)) else {
        return;
    };
    // Counted before the lock is let go: once the sink is replaced, the counts are the new one's.
    let mut sink = sink.lock().unwrap_or_else(PoisonError::into_inner);
    match sink.send(dest, packet) {
        Ok(()) => count.sent.fetch_add(1, Ordering::Relaxed),
        Err(_) => count.missed.fetch_add(1, Ordering::Relaxed),
    };
}

pub(crate) fn start_sender(
    sink: SharedSink,
    muted: Arc<AtomicBool>,
    counts: Arc<[Counts]>,
    epoch: Instant,
) -> std::io::Result<TimecodeSender<OscTrack>> {
    let send = Box::new(move |packet: &OscPacket| {
        // Muted still walks the schedule, so unmuting sends nothing that was due before.
        if !muted.load(Ordering::Relaxed) {
            send_counted(&sink, &counts, packet.dest, &packet.bytes);
        }
        // A failed send never stops the others.
        Ok(())
    });
    TimecodeSender::start::<OscSchedule>("cuebo-osc", send, epoch)
}

/// The local addresses Cuebo sends OSC from, so that OSC in can drop what it sent itself.
pub fn osc_send_addresses() -> Vec<SocketAddr> {
    own::OSC.addresses()
}

struct Socket {
    socket: UdpSocket,
    to: SocketAddrV4,
    _own: OwnSocket,
}

pub(crate) struct Udp {
    sockets: Vec<Option<Socket>>,
}

impl Udp {
    pub(crate) fn opened(&self) -> Vec<bool> {
        self.sockets.iter().map(Option::is_some).collect()
    }
}

impl OscSink for Udp {
    fn send(&mut self, dest: u8, packet: &[u8]) -> Result<(), String> {
        let socket = self
            .sockets
            .get(usize::from(dest))
            .and_then(Option::as_ref)
            .ok_or("this destination could not be opened")?;
        socket
            .socket
            .send_to(packet, socket.to)
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

fn open(destination: &OscDestination) -> std::io::Result<Socket> {
    let bind = destination.interface.unwrap_or(Ipv4Addr::UNSPECIFIED);
    let socket = UdpSocket::bind((bind, 0))?;
    // Lets a broadcast address be a destination; it changes nothing for any other.
    socket.set_broadcast(true)?;
    let own = own::OSC.register(&socket);
    Ok(Socket {
        socket,
        to: destination.target,
        _own: own,
    })
}

/// One socket for each destination; one that cannot be opened misses what is sent to it.
pub(crate) fn connect(destinations: &[OscDestination]) -> Udp {
    Udp {
        sockets: destinations.iter().map(|to| open(to).ok()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::sender::Feed;
    use crate::outputs::stalls::{
        not_checked, not_held_back, overslept_1_ms, sleep_watched, waited_to_run, Stalls, HELD,
    };
    use crate::timemap::{Anchor, TimeMap};
    use std::io::Write;
    use std::sync::{OnceLock, Weak};
    use std::time::Duration;

    const SR: u32 = 48_000;

    fn event(sample: i64, dest: u8, mark: u8) -> OscEvent {
        OscEvent {
            sample,
            dest,
            bytes: vec![mark],
        }
    }

    fn track(events: Vec<OscEvent>, offsets_ms: &[i32]) -> OscTrack {
        OscTrack {
            id: "a".into(),
            sample_rate: SR,
            end: i64::MAX,
            events: events.into(),
            offsets_ms: offsets_ms.into(),
        }
    }

    /// Marks in the order they would go out, each counted as sent.
    fn drain(schedule: &mut OscSchedule) -> Vec<(i64, u8)> {
        let mut out = Vec::new();
        while let Some((at, packet)) = schedule.next_packet(None) {
            schedule.sent();
            out.push((at, packet.bytes[0]));
        }
        out
    }

    fn marks(sent: &[(i64, u8)]) -> Vec<u8> {
        sent.iter().map(|(_, mark)| *mark).collect()
    }

    #[test]
    fn offsets_order_the_sends_and_ties_keep_their_order() {
        let events = vec![event(4_800, 0, 1), event(4_800, 1, 2), event(4_800, 2, 3)];
        let mut schedule = OscSchedule::new(&track(events, &[0, -50, 0]), SR);
        schedule.locate_packet(0, 0, None);
        assert_eq!(drain(&mut schedule), [(2_400, 2), (4_800, 1), (4_800, 3)]);
    }

    #[test]
    fn a_track_at_another_rate_is_timed_in_engine_samples() {
        let mut schedule = OscSchedule::new(
            &OscTrack {
                sample_rate: 44_100,
                ..track(vec![event(44_100, 0, 1)], &[0])
            },
            SR,
        );
        schedule.locate_packet(0, 0, None);
        assert_eq!(drain(&mut schedule), [(48_000, 1)]);
    }

    #[test]
    fn an_event_for_no_destination_is_left_out() {
        let mut schedule = OscSchedule::new(&track(vec![event(10, 3, 1)], &[0]), SR);
        schedule.locate_packet(0, 0, None);
        assert!(drain(&mut schedule).is_empty());
    }

    #[test]
    fn a_cue_before_the_break_is_jumped_over_even_when_its_send_is_later() {
        // Its destination waits 100 ms, so it would go out after 24 000.
        let mut schedule = OscSchedule::new(
            &track(vec![event(23_000, 0, 1), event(25_000, 0, 2)], &[100]),
            SR,
        );
        schedule.locate_packet(24_000, 24_000, None);
        assert_eq!(marks(&drain(&mut schedule)), [2]);
    }

    #[test]
    fn an_early_destination_still_sends_a_cue_just_after_the_break() {
        let mut schedule = OscSchedule::new(&track(vec![event(24_480, 0, 1)], &[-100]), SR);
        schedule.locate_packet(24_000, 24_000, None);
        // Due before the break: it goes out at once, still ahead of its cue.
        assert_eq!(drain(&mut schedule), [(19_680, 1)]);
    }

    #[test]
    fn only_a_long_seek_back_sends_again() {
        let events = vec![event(4_800, 0, 1), event(9_600, 0, 2)];
        let mut schedule = OscSchedule::new(&track(events, &[0]), SR);
        schedule.locate_packet(0, 0, None);
        assert_eq!(schedule.next_packet(None).map(|(at, _)| at), Some(4_800));
        schedule.sent();
        // 0.2 s back from 0.3 s: Chase finding its place.
        schedule.locate_packet(4_800, 4_800, Some(14_400));
        assert_eq!(marks(&drain(&mut schedule)), [2]);
        // 0.5 s back.
        schedule.locate_packet(0, 0, Some(24_000));
        assert_eq!(marks(&drain(&mut schedule)), [1, 2]);
    }

    #[test]
    fn what_was_taken_but_not_sent_goes_out_after_a_break() {
        let mut schedule = OscSchedule::new(&track(vec![event(4_800, 0, 1)], &[0]), SR);
        schedule.locate_packet(0, 0, None);
        assert!(schedule.next_packet(None).is_some());
        // Paused just before it went out, then played on from there.
        schedule.locate_packet(4_700, 4_700, Some(4_700));
        assert_eq!(marks(&drain(&mut schedule)), [1]);
    }

    #[test]
    fn new_events_keep_what_was_sent_sent() {
        let first = vec![event(4_800, 0, 1), event(4_800, 0, 2), event(9_600, 0, 3)];
        let mut schedule = OscSchedule::new(&track(first, &[0]), SR);
        schedule.locate_packet(0, 0, None);
        assert!(schedule.next_packet(None).is_some());
        schedule.sent();
        let edited = vec![
            event(2_400, 0, 4),
            event(4_800, 0, 1),
            event(4_800, 0, 2),
            event(7_200, 0, 5),
            event(9_600, 0, 3),
        ];
        assert!(schedule.refresh(&track(edited, &[0]), 0));
        // The new cue before the one sent is behind the playhead; the second at 4 800 still goes.
        assert_eq!(marks(&drain(&mut schedule)), [2, 5, 3]);
    }

    #[test]
    fn a_cue_added_behind_the_playhead_is_not_sent_when_nothing_was_sent_since_the_play() {
        // Played from 0:00 with the first cue at 2:00; at 1:00 a cue is added at 0:30.
        let first = vec![event(5_760_000, 0, 1)];
        let mut schedule = OscSchedule::new(&track(first, &[0]), SR);
        schedule.locate_packet(0, 0, None);
        let edited = vec![event(1_440_000, 0, 2), event(5_760_000, 0, 1)];
        assert!(schedule.refresh(&track(edited, &[0]), 2_880_000));
        assert_eq!(marks(&drain(&mut schedule)), [1]);
    }

    #[test]
    fn a_cue_added_ahead_of_the_playhead_is_sent_in_its_turn() {
        let first = vec![event(5_760_000, 0, 1)];
        let mut schedule = OscSchedule::new(&track(first, &[0]), SR);
        schedule.locate_packet(0, 0, None);
        let edited = vec![event(4_320_000, 0, 2), event(5_760_000, 0, 1)];
        assert!(schedule.refresh(&track(edited, &[0]), 2_880_000));
        assert_eq!(marks(&drain(&mut schedule)), [2, 1]);
    }

    #[test]
    fn a_new_offset_sends_nothing_again() {
        let events = vec![event(4_800, 0, 1), event(9_600, 0, 2)];
        let mut schedule = OscSchedule::new(&track(events.clone(), &[0]), SR);
        schedule.locate_packet(0, 0, None);
        assert!(schedule.next_packet(None).is_some());
        schedule.sent();
        assert!(schedule.refresh(&track(events, &[100]), 5_000));
        assert_eq!(marks(&drain(&mut schedule)), [2]);
    }

    #[test]
    fn a_lowered_offset_still_sends_what_waited_for_the_old_one() {
        // 1 went out; 2 is heard 100 ms ago and waits for its 200 ms.
        let events = vec![event(0, 0, 1), event(9_600, 0, 2), event(96_000, 0, 3)];
        for (offset_ms, at) in [(150, 16_800), (0, 9_600), (-100, 4_800)] {
            let mut schedule = OscSchedule::new(&track(events.clone(), &[200]), SR);
            schedule.locate_packet(0, 0, None);
            assert_eq!(schedule.next_packet(None).map(|(at, _)| at), Some(9_600));
            schedule.sent();
            assert!(schedule.refresh(&track(events.clone(), &[offset_ms]), 14_400));
            let sent = drain(&mut schedule);
            assert_eq!(marks(&sent), [2, 3], "{offset_ms}");
            assert_eq!(sent[0].0, at, "{offset_ms}");
        }
    }

    /// 1 goes out late, after the pause; 2, on time, is where it paused.
    #[test]
    fn a_late_send_does_not_hide_a_cue_of_another_destination() {
        let events = vec![event(4_700, 1, 1), event(4_800, 0, 2)];
        let mut schedule = OscSchedule::new(&track(events, &[0, 50]), SR);
        schedule.locate_packet(0, 0, None);
        let (at, packet) = schedule.next_packet(Some(4_800)).unwrap();
        assert_eq!((at, packet.bytes[0]), (7_100, 1));
        schedule.sent();
        schedule.locate_packet(4_800, 4_800, Some(4_800));
        assert_eq!(marks(&drain(&mut schedule)), [2]);
    }

    #[test]
    fn the_same_events_change_nothing() {
        let same = track(vec![event(4_800, 0, 1)], &[0]);
        let mut schedule = OscSchedule::new(&same, SR);
        assert!(!schedule.refresh(&same.clone(), 0));
    }

    #[derive(Clone, Copy)]
    enum FedAs {
        /// It wakes 1 ms late for what is due this many ms in.
        WakesLateFor(u64),
        /// It has just sent this mark, 1 ms late.
        Sent(u8),
    }

    /// What was sent once there are `count`: a machine that holds the sender only delays them.
    fn once_sent(sent: &Mutex<Vec<u8>>, count: usize) -> Vec<u8> {
        let asked = Instant::now();
        while sent.lock().unwrap().len() < count && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let sent = sent.lock().unwrap().clone();
        sent
    }

    /// The marks sent of `before`, fed as `after` while a cue of it is due but not sent yet, once
    /// there are `count`; and the most the machine held the sender back by then.
    fn marks_fed_while_due(
        before: OscTrack,
        after: OscTrack,
        fed_as: FedAs,
        count: usize,
    ) -> (Vec<u8>, Duration) {
        let epoch = Instant::now();
        let ms = Duration::from_millis;
        // Well ahead: a sender that starts late still sees all of it.
        let began = ms(300);
        let map = Arc::new(TimeMap::default());
        map.publish(on_line(0, began.as_nanos() as u64, 1));
        let feed = |track| Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        };
        let edited = Arc::new(Mutex::new(Some(feed(after))));
        // Weak: the last one dropped waits for the sender's thread.
        let this: Arc<OnceLock<Weak<TimecodeSender<OscTrack>>>> = Arc::default();
        let feed_edited = {
            let (this, edited) = (this.clone(), edited.clone());
            move || {
                if let Some(feed) = edited.lock().unwrap().take() {
                    this.get().unwrap().upgrade().unwrap().feed(feed);
                }
            }
        };
        let sent: Arc<Mutex<Vec<u8>>> = Arc::default();
        let (record, feed_as_sent) = (sent.clone(), feed_edited.clone());
        let send = Box::new(move |packet: &OscPacket| {
            record.lock().unwrap().push(packet.bytes[0]);
            if matches!(fed_as, FedAs::Sent(mark) if mark == packet.bytes[0]) {
                spin_sleep::sleep(ms(1));
                feed_as_sent();
            }
            Ok(())
        });
        let stalls = Arc::new(Mutex::new(Stalls::new(began..began + ms(400))));
        let sleeping = stalls.clone();
        let wait = Box::new(move |wait: Duration| match fed_as {
            FedAs::WakesLateFor(due) if epoch.elapsed() + wait >= began + ms(due) => {
                let late = (began + ms(due + 1)).saturating_sub(epoch.elapsed());
                sleep_watched(&sleeping, epoch, late);
                feed_edited();
            }
            _ => sleep_watched(&sleeping, epoch, wait),
        });
        let sender =
            TimecodeSender::start_waiting::<OscSchedule>("test-osc", send, epoch, wait).unwrap();
        let sender = Arc::new(sender);
        this.set(Arc::downgrade(&sender)).unwrap();
        sender.feed(feed(before));
        std::thread::sleep((began + ms(400)).saturating_sub(epoch.elapsed()));
        let sent = once_sent(&sent, count);
        // Not fed from now on: the sender's own thread may not be the one to drop it.
        edited.lock().unwrap().take();
        drop(sender);
        let held = stalls.lock().unwrap().worst();
        (sent, held)
    }

    /// Held for long, the cue before is still to send as well when the cues change.
    fn sends_three_fed_while_due(before: &OscTrack, after: &OscTrack, due_ms: u64) {
        not_held_back(Duration::from_millis(20), || {
            let late = FedAs::WakesLateFor(due_ms);
            let (sent, held) = marks_fed_while_due(before.clone(), after.clone(), late, 3);
            let seen = format!("fed {due_ms} ms in: {sent:?}");
            (sent == [1, 2, 3], seen, held)
        });
    }

    /// Marks 1 to 3 at 50, 100 and 150 ms.
    fn three_cues() -> Vec<OscEvent> {
        (1..=3).map(|k| event(2_400 * k, 0, k as u8)).collect()
    }

    #[test]
    fn a_cue_due_as_the_cues_change_is_still_sent() {
        for offset_ms in [0, 100] {
            // One added behind the playhead stays unsent.
            let edited = [three_cues(), vec![event(4_560, 0, 9)]].concat();
            let (before, after) = (
                track(three_cues(), &[offset_ms]),
                track(edited, &[offset_ms]),
            );
            sends_three_fed_while_due(&before, &after, 100 + offset_ms as u64);
        }
    }

    #[test]
    fn a_cue_due_as_its_offset_changes_is_still_sent() {
        for (from, to) in [(100, 0), (0, 100), (0, -20)] {
            let (before, after) = (track(three_cues(), &[from]), track(three_cues(), &[to]));
            sends_three_fed_while_due(&before, &after, 100 + from as u64);
        }
    }

    #[test]
    fn cues_at_one_sample_are_all_sent_when_the_cues_change_between_them() {
        let events = || (1..=4).map(|k| event(4_800, u8::from(k > 2), k)).collect();
        let offsets = [0, 0];
        let (before, after) = (track(events(), &offsets), track(events(), &offsets));
        let (sent, _) = marks_fed_while_due(before, after, FedAs::Sent(1), 4);
        assert_eq!(sent, [1, 2, 3, 4]);
    }

    /// Its device late, the cue at 100 ms is not rendered when it is due.
    #[test]
    fn a_cue_waiting_for_a_render_as_the_cues_change_is_still_sent() {
        let epoch = Instant::now();
        let sleep_until = |ms: u64| {
            let at = Duration::from_millis(ms);
            std::thread::sleep(at.saturating_sub(epoch.elapsed()));
        };
        let sent: Arc<Mutex<Vec<u8>>> = Arc::default();
        let record = sent.clone();
        let send = Box::new(move |packet: &OscPacket| {
            record.lock().unwrap().push(packet.bytes[0]);
            Ok(())
        });
        let wait = Box::new(spin_sleep::sleep);
        let sender =
            TimecodeSender::start_waiting::<OscSchedule>("test-osc", send, epoch, wait).unwrap();
        let map = Arc::new(TimeMap::default());
        map.publish(on_line(0, 300_000_000, 1));
        let feed = || Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(three_cues(), &[0])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        };
        sender.feed(feed());
        // Seen one by one, they tell the sender how far ahead the device renders.
        for ms in (0..8).rev() {
            map.rendered_until((399 - ms) * 1_000_000);
            std::thread::sleep(Duration::from_millis(10));
        }
        sleep_until(405);
        sender.feed(feed());
        sleep_until(410);
        map.rendered_until(600_000_000);
        sleep_until(500);
        let sent = once_sent(&sent, 3);
        drop(sender);
        assert_eq!(sent, [1, 2, 3]);
    }

    /// When, which mark, and how long the sending thread had waited to run since it started.
    type Times = Arc<Mutex<Vec<(u64, u8, Option<Duration>)>>>;

    struct Clocked(Instant, Times);

    impl OscSink for Clocked {
        fn send(&mut self, _: u8, packet: &[u8]) -> Result<(), String> {
            let now = self.0.elapsed().as_nanos() as u64;
            let waited = waited_to_run();
            self.1.lock().unwrap().push((now, packet[0], waited));
            Ok(())
        }
    }

    /// Mark k is the cue at k * 2 ms. Off Linux, `None` when no run in three switched in time.
    fn marks_across_a_run_on(off_ms: i64, heard_in_ms: u64, fed_again: bool) -> Option<Marks> {
        for run in 1..=3 {
            let (sent, switched) = one_run_on(off_ms, heard_in_ms, fed_again);
            if switched <= 250_000_000 {
                let at_switch = (switched / 2_000_000) as u8;
                return Some(Marks { sent, at_switch });
            }
            eprintln!(
                "run {run}: switched at {:?}",
                Duration::from_nanos(switched)
            );
        }
        // Linux sleeps as asked: there, no run in three is a fault.
        if cfg!(target_os = "linux") {
            panic!("no run switched in time");
        }
        let test = std::thread::current().name().unwrap_or("?").to_string();
        let _ = writeln!(
            std::io::stderr(),
            "{test} not checked: the sleeps woke late in every run"
        );
        None
    }

    struct Marks {
        sent: Vec<u8>,
        at_switch: u8,
    }

    impl Marks {
        /// Each mark once, and sending went on past 50 ms after the switch.
        fn go_on(&self) -> bool {
            let last = self.sent.last().copied().unwrap_or(0);
            each_once(&self.sent) && last > self.at_switch.saturating_add(25)
        }
    }

    fn one_run_on(off_ms: i64, heard_in_ms: u64, fed_again: bool) -> (Vec<u8>, u64) {
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let times: Times = Arc::default();
        let counts: Arc<[Counts]> = vec![Counts::default()].into();
        let sink: SharedSink = Arc::new(Mutex::new(Box::new(Clocked(epoch, times.clone()))));
        let sender = start_sender(sink, Arc::default(), counts, epoch).unwrap();
        let events = (1..=200).map(|k| event(96 * k, 0, k as u8)).collect();
        let track = track(events, &[0]);
        let feed = |map: &Arc<TimeMap>, runs_on| Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track.clone()),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on,
        };
        let began = nanos();
        let on_line = |at_nanos: u64, off_ms: i64| Anchor {
            position: ((at_nanos - began) * 48 / 1_000_000) as i64 + off_ms * 48,
            at_nanos,
            playing: true,
            generation: 1,
            loads: 0,
        };
        let old = Arc::new(TimeMap::default());
        sender.feed(feed(&old, false));
        // By the clock, not by sleeps counted: on a slow machine they wake late.
        while nanos() - began < 150_000_000 {
            old.publish(on_line(nanos(), 0));
            std::thread::sleep(Duration::from_millis(10));
        }
        let switched = nanos() - began;
        let new = Arc::new(TimeMap::default());
        let heard = nanos() + heard_in_ms * 1_000_000;
        new.publish(on_line(heard, off_ms));
        sender.feed(feed(&new, true));
        if fed_again {
            sender.feed(feed(&new, false));
        }
        while nanos() - began < 350_000_000 {
            new.publish(on_line(nanos().max(heard), off_ms));
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let times = times.lock().unwrap();
        (times.iter().map(|(_, mark, _)| *mark).collect(), switched)
    }

    type Watched = (
        TimecodeSender<OscTrack>,
        Arc<Mutex<Vec<u8>>>,
        Arc<Mutex<Stalls>>,
    );

    /// A sender with the marks it sends, and what holds it back.
    fn watched_sender(epoch: Instant) -> Watched {
        let sent: Arc<Mutex<Vec<u8>>> = Arc::default();
        let stalls = Arc::new(Mutex::new(Stalls::new(Duration::ZERO..Duration::MAX)));
        let (record, sending, sleeping) = (sent.clone(), stalls.clone(), stalls.clone());
        let send = Box::new(move |packet: &OscPacket| {
            sending.lock().unwrap().awake(epoch.elapsed());
            record.lock().unwrap().push(packet.bytes[0]);
            Ok(())
        });
        let wait = Box::new(move |wait| sleep_watched(&sleeping, epoch, wait));
        let sender =
            TimecodeSender::start_waiting::<OscSchedule>("test-osc", send, epoch, wait).unwrap();
        (sender, sent, stalls)
    }

    /// `render`ed every 10 ms for 150 ms. Both return until when what is rendered is heard.
    fn renders_150_ms(epoch: Instant, stalls: &Mutex<Stalls>, render: impl Fn() -> u64) -> u64 {
        let began = epoch.elapsed();
        stalls.lock().unwrap().starts(began);
        let step = Duration::from_millis(10);
        let mut until = 0;
        let mut told = began;
        while epoch.elapsed() - began < Duration::from_millis(150) {
            until = render();
            stalls
                .lock()
                .unwrap()
                .most((epoch.elapsed() - told).saturating_sub(step));
            told = epoch.elapsed();
            std::thread::sleep(step);
        }
        let last = (epoch.elapsed() - told).saturating_sub(step);
        stalls.lock().unwrap().most(last);
        until
    }

    struct AcrossAStall {
        sent: Vec<u8>,
        /// The last mark rendered.
        last: u8,
        /// The last that may have gone out by the time the device was known to stall.
        rendered: u8,
        held: Duration,
    }

    impl AcrossAStall {
        /// `good`, and nothing sent that was not rendered.
        fn checked(&self, good: bool) -> (bool, String, Duration) {
            let only_rendered = each_once(&self.sent) && self.sent.last() <= Some(&self.rendered);
            (good && only_rendered, format!("{:?}", self.sent), self.held)
        }
    }

    /// The marks sent of a line from `from` on, with mark k at k * 10 ms, on a device that stops
    /// calling back 150 ms in, until 100 ms after `then` came 200 ms later.
    fn marks_across_a_stall(
        from: i64,
        offset_ms: i32,
        then: impl Fn(&TimecodeSender<OscTrack>, Feed<OscTrack>, i64, u64),
    ) -> AcrossAStall {
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let (sender, sent, stalls) = watched_sender(epoch);
        let events = (1..=60)
            .map(|k| event(from + 480 * k, 0, k as u8))
            .collect();
        let map = Arc::new(TimeMap::default());
        let feed = || Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(Vec::clone(&events), &[offset_ms])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        };
        let began = nanos();
        sender.feed(feed());
        let position_at = |at_nanos: u64| from + ((at_nanos - began) * 48 / 1_000_000) as i64;
        let until = renders_150_ms(epoch, &stalls, || {
            let at_nanos = nanos();
            map.publish(on_line(position_at(at_nanos), at_nanos, 1));
            let until = at_nanos + 5_000_000;
            map.rendered_until(until);
            until
        });
        stalls.lock().unwrap().idles_from(until);
        let played_to = position_at(until);
        // With room for the callbacks above that came late.
        let rendered = (nanos() - began) / 10_000_000 + 5;
        std::thread::sleep(Duration::from_millis(200));
        then(&sender, feed(), played_to, nanos());
        std::thread::sleep(Duration::from_millis(100));
        drop(sender);
        let sent = sent.lock().unwrap().clone();
        let held = stalls.lock().unwrap().worst();
        AcrossAStall {
            sent,
            last: ((played_to - from - 1) / 480) as u8,
            rendered: rendered as u8,
            held,
        }
    }

    #[test]
    fn a_load_while_the_device_stalls_sends_nothing_it_did_not_render() {
        not_held_back(HELD, || {
            let run = marks_across_a_stall(0, 0, |sender, feed, _, _| {
                sender.feed(Feed {
                    track: Some(OscTrack {
                        id: "b".into(),
                        ..track(vec![], &[0])
                    }),
                    loads: 1,
                    loaded: 1,
                    ..feed
                });
            });
            run.checked(true)
        });
    }

    /// The seek is told as the renderer does, with where the line ended.
    #[test]
    fn a_seek_after_the_device_stalled_sends_nothing_it_did_not_render() {
        for offset_ms in [0, 100] {
            not_held_back(HELD, || {
                let run = marks_across_a_stall(0, offset_ms, |_, feed, played_to, now| {
                    for (position, generation) in [(played_to, 1), (480_000, 2)] {
                        feed.map.publish(on_line(position, now, generation));
                    }
                    feed.map.rendered_until(now + 5_000_000);
                });
                // The last of them waited for its time when the device stalled.
                run.checked(run.sent.last() >= Some(&run.last))
            });
        }
    }

    /// Heard before the stall, the last 10 of them wait for their 100 ms when it comes.
    #[test]
    fn cues_waiting_for_their_offset_go_out_while_the_device_stalls() {
        not_held_back(HELD, || {
            let run = marks_across_a_stall(0, 100, |_, _, _, _| {});
            run.checked(run.sent.last() >= Some(&run.last))
        });
    }

    /// The line jumps by the stall as the device calls back: what was heard before keeps its time.
    #[test]
    fn cues_waiting_for_their_offset_are_not_put_off_by_a_stall() {
        not_held_back(HELD, || {
            let run = marks_across_a_stall(0, 250, |_, feed, played_to, now| {
                feed.map.publish(on_line(played_to, now, 1));
                feed.map.rendered_until(now + 5_000_000);
            });
            let good = each_once(&run.sent) && run.sent.last() >= Some(&run.last);
            (good, format!("{:?}", run.sent), run.held)
        });
    }

    const STALLED_AT: i64 = 7_680;

    /// The marks sent on a device that renders each 10 ms buffer 4 ms late and stops at
    /// `STALLED_AT` for `stall_ms`, until 150 ms after `then`: 1 to 15 were rendered, 20 to 22
    /// come at the first sample that was not, 2 ms and 10 ms past it. With them, the most the
    /// machine held the run back.
    fn marks_at_a_stall(
        offset_ms: i32,
        stall_ms: u64,
        then: impl Fn(&TimecodeSender<OscTrack>, Feed<OscTrack>, &dyn Fn() -> u64),
    ) -> (Vec<u8>, Duration) {
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let (sender, sent, stalls) = watched_sender(epoch);
        let mut events: Vec<_> = (1..=15).map(|k| event(480 * k, 0, k as u8)).collect();
        events.extend([(0, 20), (96, 21), (480, 22)].map(|(at, k)| event(STALLED_AT + at, 0, k)));
        let map = Arc::new(TimeMap::default());
        let feed = || Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(events.clone(), &[offset_ms])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        };
        let began = nanos();
        sender.feed(feed());
        for buffer in 0..16 {
            let at_nanos = began + buffer * 10_000_000;
            let due = Duration::from_nanos(at_nanos + 4_000_000);
            std::thread::sleep(due.saturating_sub(epoch.elapsed()));
            if buffer == 0 {
                stalls.lock().unwrap().starts(epoch.elapsed());
            }
            map.publish(on_line(480 * buffer as i64, at_nanos, 1));
            map.rendered_until(at_nanos + 10_000_000);
            let late = epoch.elapsed().saturating_sub(due);
            stalls.lock().unwrap().most(late);
        }
        stalls.lock().unwrap().idles_from(began + 160_000_000);
        std::thread::sleep(Duration::from_millis(stall_ms));
        then(&sender, feed(), &nanos);
        std::thread::sleep(Duration::from_millis(150));
        drop(sender);
        let sent = sent.lock().unwrap().clone();
        let held = stalls.lock().unwrap().worst();
        (sent, held)
    }

    fn on_line(position: i64, at_nanos: u64, generation: u64) -> Anchor {
        Anchor {
            position,
            at_nanos,
            playing: true,
            generation,
            loads: 0,
        }
    }

    #[test]
    fn a_cue_the_stalled_device_did_not_render_is_left_to_the_next_one() {
        not_held_back(HELD, || {
            let (sent, held) = marks_at_a_stall(100, 200, |sender, feed, nanos| {
                let other = Arc::new(TimeMap::default());
                other.publish(Anchor {
                    playing: false,
                    ..on_line(STALLED_AT, nanos(), 1)
                });
                sender.feed(Feed { map: other, ..feed });
            });
            let good = sent.iter().copied().eq(1..=15);
            (good, format!("{sent:?}"), held)
        });
    }

    /// Paused where it stalled and played on, told as the renderer does.
    #[test]
    fn a_pause_after_a_long_stall_sends_no_cue_again() {
        for offset_ms in [0, 100] {
            not_held_back(HELD, || {
                let (sent, held) = marks_at_a_stall(offset_ms, 600, |_, feed, nanos| {
                    let now = nanos();
                    feed.map.publish(on_line(STALLED_AT, now, 1));
                    feed.map.publish(Anchor {
                        playing: false,
                        ..on_line(STALLED_AT, now, 2)
                    });
                    feed.map.rendered_until(now + 10_000_000);
                    std::thread::sleep(Duration::from_millis(20));
                    let now = nanos();
                    feed.map.publish(on_line(STALLED_AT, now, 3));
                    feed.map.rendered_until(now + 200_000_000);
                });
                let good = sent.iter().copied().eq((1..=15).chain(20..=22));
                (good, format!("offset {offset_ms}: {sent:?}"), held)
            });
        }
    }

    #[test]
    fn a_cue_waiting_for_its_offset_does_not_make_another_destination_late() {
        // Again on a machine that held the sender between its look at the clock and its sleep.
        let runs: Vec<_> = std::iter::repeat_with(cues_slept_past).take(3).collect();
        let mut late = (runs.iter())
            .filter(|(_, of)| *of >= 100)
            .map(|(late, _)| *late)
            .peekable();
        if late.peek().is_none() {
            return not_checked();
        }
        assert!(late.any(|late| late <= 2), "slept past, of: {runs:?}");
    }

    /// The device renders just as each buffer is due, so a cue on time is only sure late: how
    /// often the sender slept past one while a cue of another destination waited for its offset,
    /// and of how many. Not of those in a buffer rendered late or in the next one: the sender
    /// may still sleep as it begins, waiting for the late one.
    fn cues_slept_past() -> (usize, usize) {
        let epoch = Instant::now();
        let nanos = move || epoch.elapsed().as_nanos() as u64;
        let slept: Arc<Mutex<Vec<(u64, u64)>>> = Arc::default();
        let sleeps = slept.clone();
        let wait = Box::new(move |most: Duration| {
            let now = nanos();
            let until = now + most.as_nanos() as u64;
            sleeps.lock().unwrap().push((now, until));
            spin_sleep::sleep(most);
        });
        let send = Box::new(|_: &OscPacket| Ok(()));
        let sender =
            TimecodeSender::start_waiting::<OscSchedule>("test-osc", send, epoch, wait).unwrap();
        // 3.7 ms apart, so they fall anywhere in a buffer.
        let on_time: Vec<_> = (10..260).map(|k| 178 * k).collect();
        let waiting = (0..140).map(|k| event(350 * k, 1, 2));
        let events = (on_time.iter().map(|&at| event(at, 0, 1))).chain(waiting);
        let map = Arc::new(TimeMap::default());
        sender.feed(Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(events.collect(), &[0, 203])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        });
        let began = nanos();
        let mut rendered = Vec::new();
        for buffer in 0..100 {
            let at_nanos = began + buffer * 10_000_000;
            std::thread::sleep(Duration::from_nanos(at_nanos.saturating_sub(nanos())));
            map.publish(on_line(480 * buffer as i64, at_nanos, 1));
            map.rendered_until(at_nanos + 10_000_000);
            rendered.push(nanos() - at_nanos);
        }
        drop(sender);
        let slept = slept.lock().unwrap();
        let due: Vec<_> = (on_time.iter())
            .filter(|at| {
                let buffer = **at as usize / 480;
                let late = rendered[buffer - 1].max(rendered[buffer]);
                Duration::from_nanos(late) < HELD
            })
            .map(|at| began + *at as u64 * 1_000_000 / 48)
            .collect();
        let late = (due.iter())
            .filter(|due| (slept.iter()).any(|(from, to)| from < *due && *to > *due + 300_000));
        (late.count(), due.len())
    }

    #[test]
    fn cues_waiting_for_their_offset_go_out_on_another_clock() {
        not_held_back(HELD, one_onto_another_clock);
    }

    fn one_onto_another_clock() -> (bool, String, Duration) {
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let (sender, sent, stalls) = watched_sender(epoch);
        let events: Vec<_> = (1..=30).map(|k| event(480 * k, 0, k as u8)).collect();
        let feed = |map: &Arc<TimeMap>| Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(events.clone(), &[100])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        };
        let (old, new) = (Arc::new(TimeMap::default()), Arc::new(TimeMap::default()));
        let began = nanos();
        sender.feed(feed(&old));
        let anchor = |playing| Anchor {
            position: ((nanos() - began) * 48 / 1_000_000) as i64,
            at_nanos: nanos(),
            playing,
            generation: 1,
            loads: 0,
        };
        renders_150_ms(epoch, &stalls, || {
            old.publish(anchor(true));
            let until = nanos() + 5_000_000;
            old.rendered_until(until);
            until
        });
        let stands = anchor(false);
        new.publish(stands);
        sender.feed(feed(&new));
        std::thread::sleep(Duration::from_millis(200));
        drop(sender);
        let sent = sent.lock().unwrap().clone();
        // One heard just as the clock changed may go or not.
        let heard = (stands.position / 480) as u8;
        let near = heard - 1..=heard + 1;
        let good = each_once(&sent) && sent.last().is_some_and(|last| near.contains(last));
        let held = stalls.lock().unwrap().worst();
        (good, format!("{heard}: {sent:?}"), held)
    }

    #[test]
    fn another_clock_in_the_pre_roll_sends_nothing_of_the_line_before() {
        not_held_back(HELD, || {
            let run = marks_across_a_stall(-96_000, 0, |sender, feed, _, _| {
                sender.feed(Feed {
                    map: Arc::default(),
                    ..feed
                });
            });
            run.checked(true)
        });
    }

    /// Edited 50 ms in, as the clock changes: the new cue is at 10 ms.
    #[test]
    fn a_cue_added_behind_the_playhead_as_a_clock_runs_on_is_not_sent() {
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let times: Times = Arc::default();
        let counts: Arc<[Counts]> = vec![Counts::default()].into();
        let sink: SharedSink = Arc::new(Mutex::new(Box::new(Clocked(epoch, times.clone()))));
        let sender = start_sender(sink, Arc::default(), counts, epoch).unwrap();
        let feed = |map: &Arc<TimeMap>, events, runs_on| Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(events, &[0])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on,
        };
        let began = nanos();
        let publish = |map: &TimeMap| {
            map.publish(Anchor {
                position: ((nanos() - began) * 48 / 1_000_000) as i64,
                at_nanos: nanos(),
                playing: true,
                generation: 1,
                loads: 0,
            });
        };
        let (old, new) = (Arc::new(TimeMap::default()), Arc::new(TimeMap::default()));
        publish(&old);
        sender.feed(feed(&old, vec![event(480_000, 0, 1)], false));
        std::thread::sleep(Duration::from_millis(50));
        publish(&new);
        let edited = vec![event(480, 0, 2), event(480_000, 0, 1)];
        sender.feed(feed(&new, edited, true));
        std::thread::sleep(Duration::from_millis(50));
        drop(sender);
        assert!(times.lock().unwrap().is_empty());
    }

    fn each_once(marks: &[u8]) -> bool {
        marks.windows(2).all(|two| two[1] == two[0] + 1)
    }

    #[test]
    fn a_track_loaded_while_playing_and_seen_late_still_sends_its_first_cue() {
        assert_eq!(first_cue_seen_late_after(&[true]), [1]);
    }

    #[test]
    fn a_track_loaded_after_no_track_and_seen_late_still_sends_its_first_cue() {
        assert_eq!(first_cue_seen_late_after(&[false]), [1]);
    }

    #[test]
    fn a_track_loaded_after_a_track_then_none_and_seen_late_still_sends_its_first_cue() {
        assert_eq!(first_cue_seen_late_after(&[true, false]), [1]);
    }

    /// What is sent of a track with its cue at 0.0, loaded while playing after the tracks
    /// before (each with or without one) and first seen 10 ms after it is heard.
    fn first_cue_seen_late_after(before: &[bool]) -> Vec<u8> {
        let epoch = Instant::now();
        let nanos = || epoch.elapsed().as_nanos() as u64;
        let times: Times = Arc::default();
        let counts: Arc<[Counts]> = vec![Counts::default()].into();
        let sink: SharedSink = Arc::new(Mutex::new(Box::new(Clocked(epoch, times.clone()))));
        let sender = start_sender(sink, Arc::default(), counts, epoch).unwrap();
        let map = Arc::new(TimeMap::default());
        let feed = |loads, track: Option<Vec<OscEvent>>| Feed {
            map: map.clone(),
            engine_rate: SR,
            track: track.map(|events| OscTrack {
                id: format!("{loads}"),
                ..self::track(events, &[0])
            }),
            offset_frames: 0,
            loads,
            loaded: 0,
            next: None,
            runs_on: false,
        };
        let on_line = |since: u64, generation, loads| Anchor {
            position: ((nanos() - since) * 48 / 1_000_000) as i64,
            at_nanos: nanos(),
            playing: true,
            generation,
            loads,
        };
        for (loads, &with_track) in (0..).zip(before) {
            sender.feed(feed(loads, with_track.then(Vec::new)));
            let began = nanos();
            while nanos() - began < 50_000_000 {
                map.publish(on_line(began, loads + 1, loads));
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let loads = before.len() as u64;
        sender.feed(feed(loads, Some(vec![event(0, 0, 1)])));
        std::thread::sleep(Duration::from_millis(20));
        // As a sender held up 10 ms reads it: heard already when first seen.
        let loaded = nanos() - 10_000_000;
        map.publish(Anchor {
            position: 0,
            at_nanos: loaded,
            ..on_line(nanos(), loads + 1, loads)
        });
        while nanos() - loaded < 100_000_000 {
            map.publish(on_line(loaded, loads + 1, loads));
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let times = times.lock().unwrap();
        times.iter().map(|(_, mark, _)| *mark).collect()
    }

    #[test]
    fn a_clock_run_on_into_ahead_sends_what_waited_once() {
        let Some(marks) = marks_across_a_run_on(5, 0, false) else {
            return;
        };
        assert!(marks.go_on(), "{:?}", marks.sent);
    }

    #[test]
    fn a_clock_fed_again_while_it_is_not_heard_still_goes_on() {
        let Some(marks) = marks_across_a_run_on(5, 50, true) else {
            return;
        };
        assert!(marks.go_on(), "{:?}", marks.sent);
    }

    #[test]
    fn a_clock_run_on_into_just_within_the_slack_goes_on() {
        let Some(marks) = marks_across_a_run_on(10, 0, false) else {
            return;
        };
        assert!(marks.go_on(), "{:?}", marks.sent);
    }

    #[test]
    fn a_clock_run_on_into_behind_sends_nothing_twice() {
        let Some(marks) = marks_across_a_run_on(-5, 0, false) else {
            return;
        };
        assert!(marks.go_on(), "{:?}", marks.sent);
    }

    /// Too far off to take the line before over, the new clock is held back until it is heard.
    #[test]
    fn a_clock_run_on_into_past_the_slack_waits_while_the_line_before_goes_on() {
        for fed_again in [false, true] {
            let Some(marks) = marks_across_a_run_on(50, 200, fed_again) else {
                return;
            };
            // 100 ms of cues, all due at least 90 ms before the new clock is heard.
            let due = marks.at_switch + 1..=marks.at_switch + 50;
            let sent: Vec<u8> = (marks.sent.iter().copied())
                .filter(|mark| due.contains(mark))
                .collect();
            assert_eq!(sent, due.collect::<Vec<u8>>(), "{:?}", marks.sent);
        }
    }

    #[test]
    fn a_clock_run_on_into_past_the_slack_starts_over() {
        let Some(marks) = marks_across_a_run_on(20, 0, false) else {
            return;
        };
        let jumped = marks.sent.windows(2).filter(|two| two[1] > two[0] + 5);
        assert_eq!(jumped.count(), 1, "{:?}", marks.sent);
    }

    enum Run {
        Held,
        Off(String),
        /// The machine stalled threads, so the sender's own timing does not show.
        Unseen(String),
    }

    #[test]
    fn each_message_goes_out_when_its_sample_is_heard() {
        // Where the system does not report what the sender waited to run, a stall of the
        // sender alone still does not come back three runs in a row; a fault in its timing does.
        let mut off = Vec::new();
        for _ in 0..3 {
            match timed_run() {
                Run::Held => return,
                Run::Off(why) => off.push(why),
                Run::Unseen(why) => eprintln!("timing not checked: {why}"),
            }
        }
        assert!(off.is_empty(), "{off:?}");
    }

    fn timed_run() -> Run {
        // A machine that stalls threads during the run cannot show the sender's own timing.
        // The probe sees the whole machine stall (a VM losing its CPU among them); a stall of
        // the sender alone shows in its own wait to run, where Linux reports it.
        let probing = Arc::new(AtomicBool::new(true));
        let probe = {
            let probing = probing.clone();
            std::thread::spawn(move || {
                let mut worst = Duration::ZERO;
                while probing.load(Ordering::Relaxed) {
                    worst = worst.max(overslept_1_ms());
                }
                worst
            })
        };
        let epoch = Instant::now();
        let times: Times = Arc::default();
        let counts: Arc<[Counts]> = vec![Counts::default()].into();
        let sink: SharedSink = Arc::new(Mutex::new(Box::new(Clocked(epoch, times.clone()))));
        let sender = start_sender(sink, Arc::default(), counts.clone(), epoch).unwrap();
        let map = Arc::new(TimeMap::default());
        let events = (1..=9).map(|k| event(4_800 * k, 0, k as u8)).collect();
        sender.feed(Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track(events, &[0])),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        });
        let began = epoch.elapsed().as_nanos() as u64 + 20_000_000;
        for k in 0..110u64 {
            map.publish(Anchor {
                position: 480 * k as i64,
                at_nanos: began + k * 10_000_000,
                playing: true,
                generation: 1,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        probing.store(false, Ordering::Relaxed);
        let overslept = probe.join().unwrap();
        let times = times.lock().unwrap();
        let sent: Vec<u8> = times.iter().map(|(_, mark, _)| *mark).collect();
        assert_eq!(sent, (1..=9).collect::<Vec<u8>>());
        let late: Vec<f64> = times
            .iter()
            .map(|(at, mark, _)| {
                let due = began + u64::from(*mark) * 100_000_000;
                (*at as f64 - due as f64) / 1e6
            })
            .collect();
        let worst = late.iter().fold(0.0f64, |worst, ms| worst.max(ms.abs()));
        let mean = late.iter().sum::<f64>() / late.len() as f64;
        eprintln!("osc send vs nanos_at: mean {mean:+.3} ms, worst {worst:.3} ms");
        assert_eq!(counts[0].sent.load(Ordering::Relaxed), 9);
        if overslept > Duration::from_millis(1) {
            return Run::Unseen(format!("this machine overslept 1 ms by {overslept:?}"));
        }
        // A send may be late by what its thread waited to run since the send before: the
        // scheduler decided that, not the sender.
        let mut before = Some(Duration::ZERO);
        for (ms, (_, _, waited)) in late.iter().zip(times.iter()) {
            let allowed = match (before, waited) {
                (Some(before), Some(waited)) => {
                    2.0 + waited.saturating_sub(before).as_secs_f64() * 1e3
                }
                _ => 2.0,
            };
            before = *waited;
            if *ms < -2.0 || *ms > allowed {
                return Run::Off(format!("{late:?}: allowed {allowed:.3} ms"));
            }
        }
        Run::Held
    }

    #[test]
    fn an_art_net_and_an_osc_sender_each_mark_only_their_own_address() {
        use crate::outputs::artnet::{udp, ArtnetConfig, ArtnetTarget};
        let osc = connect(&[OscDestination {
            target: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9),
            interface: Some(Ipv4Addr::LOCALHOST),
            offset_ms: 0,
        }]);
        let osc_at = osc.sockets[0]
            .as_ref()
            .unwrap()
            .socket
            .local_addr()
            .unwrap();
        let config = ArtnetConfig {
            enabled: true,
            interface: None,
            target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
            offset_frames: 0,
        };
        let artnet = udp(&config, &[], 9).unwrap();
        // Bound to every interface, it is heard from loopback.
        let artnet_at = SocketAddr::from((Ipv4Addr::LOCALHOST, artnet.socket_address().port()));
        let nowhere = |_| false;
        assert!(own::OSC.sent(osc_at, nowhere));
        assert!(!own::ARTNET.sent(osc_at, nowhere));
        assert!(own::ARTNET.sent(artnet_at, nowhere));
        assert!(!own::OSC.sent(artnet_at, nowhere));
        let other_port = SocketAddr::from((Ipv4Addr::LOCALHOST, osc_at.port() ^ 1));
        assert!(!own::from_own_socket(osc_at, other_port, nowhere));
        drop((osc, artnet));
        assert!(!own::OSC.sent(osc_at, nowhere));
        assert!(!own::ARTNET.sent(artnet_at, nowhere));
    }
}
