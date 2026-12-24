//! What is due in the last milliseconds before a break, which the sender reads ahead of.

use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use timecode::FrameRate;

use super::artnet::ArtnetSchedule;
use super::mtc::{MtcMessage, MtcSchedule};
use super::osc::{OscEvent, OscPacket, OscSchedule, OscTrack};
use super::sender::{Feed, Schedule, TimecodeSender, Timecoded};
use super::stalls::{not_held_back, sleep_watched, Stalls, HELD};
use crate::timemap::{Anchor, TimeMap};

const SR: u32 = 48_000;
const MS: i64 = 48;
/// Where A is broken off: 100 ms in.
const END: i64 = 100 * MS;
/// A sleep woken later than this may have dropped what was due.
const LATE: Duration = Duration::from_micros(500);

/// One track played from 0 on a clock that rendered up to the break and past it.
struct Scene<S: Schedule> {
    a: S::Track,
    /// The track that follows by itself at the break.
    next: Option<S::Track>,
    /// A's anchors: where, and when in ns from its start.
    line: Vec<(i64, u64)>,
    /// B of a loop A plays.
    loop_end: Option<i64>,
    /// When the break is heard, in ns from A's start, and what plays from then on.
    broken_at: u64,
    /// How long before it is heard the break is told, in ns; `None`: before A starts.
    told_ahead: Option<u64>,
    /// A's last anchor, as in `line`, told with the break, and B of the loop from it on.
    relooped: Option<((i64, u64), Option<i64>)>,
    after: Anchor,
    /// The break is the jump of a loop, not a command.
    jumps: bool,
    /// Rendered with it, `at_nanos` from the break on.
    then: Vec<Anchor>,
    /// Loaded by the user 20 ms before the break is heard.
    load: Option<S::Track>,
    /// A as edited 50 ms before the break is heard.
    edited: Option<S::Track>,
    /// The sleep that would wake just before the break wakes 3 ms after it.
    oversleeps: bool,
    /// Nothing more is rendered from this long after the break on, in ns.
    rendered_past: Option<u64>,
}

/// `timed`: in ms from the break, the first and last packets a test times.
fn stalls_near(broken: u64, timed: (i64, i64)) -> Stalls {
    let at = |ms: i64| Duration::from_nanos(broken.saturating_add_signed(ms * 1_000_000));
    Stalls::new(at(timed.0.min(0) - 10)..at(timed.1.max(0) + 5))
}

/// When in ns from the break, and the packet.
type Sent = (i64, Vec<u8>);

struct Ran {
    sent: Vec<Sent>,
    stalled: Duration,
}

impl Ran {
    fn bytes(&self) -> Vec<&[u8]> {
        self.sent.iter().map(|(_, bytes)| &bytes[..]).collect()
    }
}

fn nanos(samples: i64) -> u64 {
    samples as u64 * 1_000_000_000 / u64::from(SR)
}

fn after(position: i64, loads: u64) -> Anchor {
    Anchor {
        position,
        at_nanos: 0,
        playing: true,
        generation: 2,
        loads,
    }
}

impl<S: Schedule> Scene<S> {
    fn new(a: S::Track, end: i64, after: Anchor) -> Self {
        Scene {
            a,
            next: None,
            line: vec![(0, 0)],
            loop_end: None,
            broken_at: nanos(end),
            told_ahead: None,
            relooped: None,
            after,
            jumps: false,
            then: Vec::new(),
            load: None,
            edited: None,
            oversleeps: false,
            rendered_past: None,
        }
    }

    fn into_next(a: S::Track, b: S::Track, end: i64) -> Self {
        Scene {
            next: Some(b),
            ..Scene::new(a, end, after(0, 2))
        }
    }

    fn run(&self, bytes: fn(&S::Packet) -> Vec<u8>, timed: (i64, i64)) -> Ran {
        let epoch = Instant::now();
        let now = move || epoch.elapsed().as_nanos() as u64;
        let began = 30_000_000;
        let broken = began + self.broken_at;
        let sent: Arc<Mutex<Vec<Sent>>> = Arc::default();
        let stalls = Arc::new(Mutex::new(stalls_near(broken, timed)));
        let (record, sending) = (sent.clone(), stalls.clone());
        let send = Box::new(move |packet: &S::Packet| {
            sending.lock().unwrap().awake(epoch.elapsed());
            let at = now() as i64 - broken as i64;
            record.lock().unwrap().push((at, bytes(packet)));
            Ok(())
        });
        let sleeping = stalls.clone();
        let mut held = (self.oversleeps).then(|| {
            let at = Duration::from_nanos(broken);
            at - Duration::from_millis(4)..at + Duration::from_millis(3)
        });
        let wait = Box::new(move |wait: Duration| {
            let start = epoch.elapsed();
            let held = held.take_if(|held| start + wait > held.start);
            let wait = held.map_or(wait, |held| held.end.saturating_sub(start));
            sleep_watched(&sleeping, epoch, wait);
        });
        let sender = TimecodeSender::start_waiting::<S>("test", send, epoch, wait).unwrap();
        let map = Arc::new(TimeMap::default());
        let feed = |track: &S::Track, loads, next| Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track.clone()),
            offset_frames: 0,
            loads,
            loaded: loads,
            next,
            runs_on: false,
        };
        let on_line = |(position, at)| Anchor {
            position,
            at_nanos: began + at,
            playing: true,
            generation: 1,
            loads: 1,
        };
        for &told in &self.line {
            map.publish_in_loop(on_line(told), self.loop_end);
        }
        let next = self.next.clone().map(|b| (b, 2, 0));
        sender.feed(feed(&self.a, 1, next));
        // Fed past its start, A's first packets are gone.
        let fed = now().saturating_sub(began);
        stalls.lock().unwrap().most(Duration::from_nanos(fed));
        if let Some(past) = self.rendered_past {
            // Seen one by one, they tell the sender how far ahead the device renders.
            for before in (0..5).rev() {
                map.rendered_until(broken + past - before);
                thread::sleep(Duration::from_millis(4));
            }
        }
        if let Some(edited) = &self.edited {
            let at = broken - 50_000_000;
            thread::sleep(Duration::from_nanos(at.saturating_sub(now())));
            sender.feed(feed(edited, 1, None));
            let late = now().saturating_sub(at + 10_000_000);
            stalls.lock().unwrap().most(Duration::from_nanos(late));
        }
        if let Some(loaded) = &self.load {
            thread::sleep(Duration::from_nanos(
                (broken - 20_000_000).saturating_sub(now()),
            ));
            sender.feed(feed(loaded, self.after.loads, None));
            // Too late to stop what is due in the last few milliseconds.
            let fed = now().saturating_sub(broken - 12_000_000);
            stalls.lock().unwrap().most(Duration::from_nanos(fed));
        }
        if let Some(ahead) = self.told_ahead {
            thread::sleep(Duration::from_nanos((broken - ahead).saturating_sub(now())));
        }
        if let Some((told, loop_end)) = self.relooped {
            map.publish_in_loop(on_line(told), loop_end);
        }
        let broken_to = |anchor: Anchor| Anchor {
            at_nanos: broken + anchor.at_nanos,
            ..anchor
        };
        if self.jumps {
            map.publish_wrap(broken_to(self.after), self.loop_end);
        } else {
            map.publish(broken_to(self.after));
        }
        for &anchor in &self.then {
            map.publish(broken_to(anchor));
        }
        if let Some(ahead) = self.told_ahead {
            let late = now().saturating_sub(broken - ahead);
            stalls.lock().unwrap().most(Duration::from_nanos(late));
        }
        let after = (broken + 60_000_000).saturating_sub(now());
        thread::sleep(Duration::from_nanos(after));
        drop(sender);
        let sent = std::mem::take(&mut *sent.lock().unwrap());
        let stalled = stalls.lock().unwrap().worst();
        Ran { sent, stalled }
    }

    /// `good` on a run the machine held nothing back in; not checked when none of three was.
    fn check(&self, bytes: fn(&S::Packet) -> Vec<u8>, good: impl Fn(&Ran) -> bool) {
        self.check_timed(bytes, (0, 0), good);
    }

    fn check_timed(
        &self,
        bytes: fn(&S::Packet) -> Vec<u8>,
        timed: (i64, i64),
        good: impl Fn(&Ran) -> bool,
    ) {
        not_held_back(LATE, || {
            let ran = self.run(bytes, timed);
            (good(&ran), format!("{:?}", ran.sent), ran.stalled)
        });
    }
}

fn osc(id: &str, cues: &[(i64, u8)]) -> OscTrack {
    let events = cues.iter().map(|&(sample, mark)| OscEvent {
        sample,
        dest: 0,
        bytes: vec![mark],
    });
    OscTrack {
        id: id.into(),
        sample_rate: SR,
        end: i64::MAX,
        events: events.collect(),
        offsets_ms: [0].into(),
    }
}

/// Sent `ms` later than they are heard; earlier when negative.
fn osc_off_by(ms: i32, cues: &[(i64, u8)]) -> OscTrack {
    OscTrack {
        offsets_ms: [ms].into(),
        ..osc("a", cues)
    }
}

fn mark(packet: &OscPacket) -> Vec<u8> {
    packet.bytes.clone()
}

/// The marks sent, in order: those up to `before` ahead of the break, the others after it.
fn sends(scene: &Scene<OscSchedule>, before: usize, marks: &[u8]) {
    scene.check(mark, |ran| {
        ran.bytes().concat() == marks
            && ran.sent[..before].iter().all(|(at, _)| *at < 0)
            && ran.sent[before..].iter().all(|(at, _)| *at >= 0)
    });
}

#[test]
fn a_cue_just_before_the_end_goes_out_before_the_next_track() {
    let a = osc("a", &[(0, 1), (END - 2 * MS, 2)]);
    let b = osc("b", &[(0, 3)]);
    Scene::<OscSchedule>::into_next(a, b, END).check(mark, |ran| {
        ran.bytes().concat() == [1, 2, 3] && (-2_000_000..0).contains(&ran.sent[1].0)
    });
}

/// On a device of low latency the break is told when the sender already reads past it.
#[test]
fn a_break_told_just_before_it_is_heard_keeps_what_is_due_before_it() {
    let a = osc("a", &[(0, 1), (END - 3 * MS / 2, 2), (END + 5 * MS, 3)]);
    let b = osc("b", &[(0, 4)]);
    let paused = Anchor {
        playing: false,
        ..after(END, 1)
    };
    for ahead in [2_000_000, 4_000_000, 6_000_000] {
        let told = |scene: Scene<OscSchedule>| Scene {
            told_ahead: Some(ahead),
            ..scene
        };
        let next = Scene::into_next(a.clone(), b.clone(), END);
        sends(&told(next), 2, &[1, 2, 4]);
        sends(&told(Scene::new(a.clone(), END, paused)), 2, &[1, 2]);
    }
}

/// The last buffer of A told 3 ms early: the smoothed line puts what is just before A's end, or
/// B of its loop, after the break.
#[test]
fn a_cue_just_before_a_switch_or_a_jump_told_early_is_sent() {
    let a = osc("a", &[(END - MS / 2, 1), (END, 2)]);
    let b = osc("b", &[(0, 3)]);
    let early = |scene: Scene<OscSchedule>| Scene {
        line: vec![(0, 0), (END / 2, nanos(END / 2) - 3_000_000)],
        broken_at: nanos(END) - 3_000_000,
        ..scene
    };
    sends(&early(Scene::into_next(a.clone(), b, END)), 1, &[1, 3]);
    let looped = Scene {
        loop_end: Some(END),
        ..Scene::new(a, END, after(0, 1))
    };
    sends(&early(looped), 1, &[1]);
}

/// A seek landed past A's end goes on into B.
#[test]
fn a_cue_before_a_seek_that_lands_in_the_next_track_is_sent() {
    let a = osc("a", &[(END - 2 * MS, 1), (END + MS, 2)]);
    let b = osc("b", &[(10 * MS, 3)]);
    let landed = Scene {
        after: after(5 * MS, 2),
        ..Scene::into_next(a, b, END)
    };
    sends(&told_with_its_end(late_callback_before(landed)), 1, &[1, 3]);
}

#[test]
fn all_cues_just_before_the_end_go_out_in_order() {
    let a = osc(
        "a",
        &[
            (END - 6 * MS, 1),
            (END - 3 * MS, 2),
            (END - 3 * MS, 3),
            (END - 5 * MS / 2, 4),
            (END - 3 * MS / 2, 5),
        ],
    );
    let b = osc("b", &[(0, 6)]);
    sends(&Scene::into_next(a, b, END), 5, &[1, 2, 3, 4, 5, 6]);
}

#[test]
fn a_cue_at_the_end_or_past_it_is_not_sent() {
    let a = osc("a", &[(END - 2 * MS, 1), (END, 2), (END + MS, 3)]);
    let b = osc("b", &[(0, 4)]);
    sends(&Scene::into_next(a, b, END), 1, &[1, 4]);
}

/// The last buffer of A told 1 ms late: the smoothed line puts A's end that much too early.
#[test]
fn a_cue_at_the_end_is_not_sent_when_the_clock_jitters() {
    let a = osc("a", &[(END - 3 * MS, 1), (END, 2)]);
    let b = osc("b", &[(0, 3)]);
    let scene = Scene {
        line: vec![(0, 0), (END / 2, nanos(END / 2) + 1_000_000)],
        broken_at: nanos(END) + 1_000_000,
        ..Scene::into_next(a, b, END)
    };
    sends(&scene, 1, &[1, 3]);
}

#[test]
fn a_load_drops_what_the_track_before_still_had_due() {
    let a = osc("a", &[(0, 1), (END - 10 * MS, 2), (END - 2 * MS, 3)]);
    let load = |track, marks| {
        let scene = Scene {
            load: Some(track),
            ..Scene::new(a.clone(), END, after(0, 2))
        };
        sends(&scene, 1, marks);
    };
    load(osc("c", &[(MS, 4)]), &[1, 4]);
    // The same track again: its first cue went out just now, and is not sent again.
    load(a.clone(), &[1]);
}

/// The callback 10 ms before the break told 3 ms late, the break's own on time.
fn late_callback_before(scene: Scene<OscSchedule>) -> Scene<OscSchedule> {
    let position = END - 10 * MS;
    Scene {
        line: vec![(0, 0), (position, nanos(position) + 3_000_000)],
        ..scene
    }
}

#[test]
fn a_seek_sends_what_is_heard_before_it_and_nothing_past_it() {
    let a = osc(
        "a",
        &[
            (END - 3 * MS, 1),
            (END - 2 * MS, 2),
            (END + 40 * MS, 3),
            (20 * END + MS, 4),
        ],
    );
    let scene = Scene::new(a, END, after(20 * END, 1));
    sends(&scene, 2, &[1, 2, 4]);
    // What the old line had due later does not hold the sender.
    scene.check(mark, |ran| {
        ran.sent.get(2).is_some_and(|(at, _)| *at < 20_000_000)
    });
    sends(
        &told_with_its_end(late_callback_before(scene)),
        2,
        &[1, 2, 4],
    );
}

#[test]
fn cues_sent_just_before_a_short_seek_back_are_not_sent_again() {
    let a = osc("a", &[(END - 3 * MS, 1), (END - 2 * MS, 2)]);
    sends(&Scene::new(a, END, after(END - 20 * MS, 1)), 2, &[1, 2]);
}

#[test]
fn a_pause_sends_what_is_heard_before_it_and_nothing_past_it() {
    let a = osc("a", &[(END - 3 * MS, 1), (END - 2 * MS, 2), (END + MS, 3)]);
    let paused = Anchor {
        playing: false,
        ..after(END, 1)
    };
    let in_a_loop = Scene {
        loop_end: Some(END + 50 * MS),
        ..Scene::new(a.clone(), END, paused)
    };
    sends(&told_with_its_end(in_a_loop), 2, &[1, 2]);
    let scene = Scene::new(a.clone(), END, paused);
    sends(&told_with_its_end(late_callback_before(scene)), 2, &[1, 2]);
    let scene = Scene::new(a, END, paused);
    sends(&told_with_its_end(scene), 2, &[1, 2]);
}

/// As the renderer tells every break: with where the line ended.
fn told_with_its_end(scene: Scene<OscSchedule>) -> Scene<OscSchedule> {
    Scene {
        relooped: Some(((END, scene.broken_at), scene.loop_end)),
        ..scene
    }
}

fn standing(position: i64) -> Anchor {
    Anchor {
        playing: false,
        ..after(position, 1)
    }
}

/// `ms` late, or early: A's last buffer, told with its end.
fn end_told_off_by<S: Schedule>(ms: i64, scene: Scene<S>) -> Scene<S> {
    let off = |at: u64| at.saturating_add_signed(ms * 1_000_000);
    Scene {
        line: vec![(0, 0), (END / 2, off(nanos(END / 2)))],
        broken_at: off(nanos(END)),
        ..scene
    }
}

#[test]
fn a_cue_at_the_end_is_not_sent_when_the_track_stops_there() {
    let a = osc("a", &[(END - 3 * MS, 1), (END, 2)]);
    for ms in [0, 1, 3] {
        for stands in [END, 0] {
            let scene = Scene::new(a.clone(), END, standing(stands));
            sends(&end_told_off_by(ms, scene), 1, &[1]);
        }
    }
}

#[test]
fn a_cue_just_before_the_end_is_sent_when_the_track_stops_there_early() {
    let a = osc("a", &[(END - MS / 2, 1), (END, 2)]);
    let scene = Scene::new(a, END, standing(END));
    sends(&end_told_off_by(-3, scene), 1, &[1]);
}

/// Heard at `END`, told on time, late and early; returning to the start, the playhead then stands
/// where it was started from, near `END` or not.
#[test]
fn a_pause_or_a_seek_sends_what_is_before_it_and_nothing_from_it_on() {
    let a = osc("a", &[(END - MS / 2, 1), (END, 2), (END + 5 * MS, 3)]);
    for ms in [0, 1, 3, -1, -3] {
        let paused = nanos(END).saturating_add_signed(ms * 1_000_000);
        let stands = [END, 0, END - 10 * MS, END + 10 * MS].map(standing);
        for then in stands.into_iter().chain([after(20 * END, 1)]) {
            let scene = Scene {
                broken_at: paused,
                ..Scene::new(a.clone(), END, then)
            };
            sends(&told_with_its_end(scene), 1, &[1]);
        }
    }
}

/// As on a device with almost no delay, 3 ms early: the sender may see it only once it is heard.
#[test]
fn a_cue_just_before_a_pause_told_as_it_is_heard_is_sent() {
    let scene = Scene {
        broken_at: nanos(END - 3 * MS),
        told_ahead: Some(0),
        ..Scene::new(osc("a", &[(END - MS / 2, 1), (END, 2)]), END, standing(END))
    };
    sends_at(&told_with_its_end(scene), &[(1, 1)]);
}

#[test]
fn a_cue_sent_late_past_a_switch_still_goes_before_those_after_it() {
    let scene = Scene {
        oversleeps: true,
        ..Scene::into_next(osc("a", &[(END - MS, 1)]), osc("b", &[(0, 2)]), END)
    };
    sends_at(&scene, &[(1, 3), (2, 3)]);
}

/// A frame of the track before would be read as a jump back.
#[test]
fn artnet_sends_nothing_of_a_track_once_the_next_is_heard() {
    let (a, b) = ((FrameRate::F30, 0), (FrameRate::F30, 900));
    // Frame 3 of A is at 4 800.
    let scene = Scene::<ArtnetSchedule> {
        oversleeps: true,
        ..Scene::into_next(a, b, 4_800 + MS)
    };
    let mut before = ArtnetSchedule::for_track(&a, SR, 0);
    let old: Vec<_> = (0..4).map(|frame| before.locate(frame * 1_600)).collect();
    let new = ArtnetSchedule::for_track(&b, SR, 0).locate(0);
    scene.check(
        |packet| packet.to_vec(),
        |ran| {
            let first = ran.sent.iter().find(|(at, _)| *at >= 0);
            let after = ran.sent.iter().filter(|(at, _)| *at >= 0);
            first.is_some_and(|(_, bytes)| *bytes == new)
                && after
                    .clone()
                    .all(|(_, bytes)| !old.iter().any(|old| bytes == old))
        },
    );
}

/// Told 1 ms late, 1 ms before B, with the jump: the sender never saw the loop before it.
#[test]
fn a_cue_at_b_is_not_sent_when_the_loop_came_with_its_jump() {
    let a = osc("a", &[(END - 3 * MS, 1), (END, 2)]);
    for before in [None, Some(END + 50 * MS)] {
        let scene = Scene {
            loop_end: before,
            told_ahead: Some(3_000_000),
            relooped: Some(((END - MS, nanos(END)), Some(END))),
            broken_at: nanos(END + MS),
            ..Scene::new(a.clone(), END, after(0, 1))
        };
        sends(&scene, 1, &[1]);
    }
}

#[test]
fn a_loop_turned_on_or_off_just_before_a_break_hides_nothing_before_it() {
    let a = osc("a", &[(END - 3 * MS, 1), (END - MS, 2), (END + MS, 3)]);
    let far = Some(END + 50 * MS);
    for (before, then) in [(None, far), (far, None)] {
        let scene = Scene {
            loop_end: before,
            told_ahead: Some(4_000_000),
            relooped: Some(((END - 2 * MS, nanos(END - 2 * MS)), then)),
            ..Scene::new(a.clone(), END, standing(END))
        };
        sends(&scene, 2, &[1, 2]);
    }
}

#[test]
fn a_loop_sends_what_is_before_b_and_nothing_from_b_on() {
    let a = osc(
        "a",
        &[
            (END - 3 * MS, 1),
            (END - 2 * MS, 2),
            (END, 3),
            (END + MS, 4),
        ],
    );
    let scene = Scene {
        loop_end: Some(END),
        ..Scene::new(a, END, after(0, 1))
    };
    sends(&scene, 2, &[1, 2]);
    // Told 1 ms late, the jump leaves B a little before it on every line but the loop's own.
    let late = Scene {
        broken_at: nanos(END) + 1_000_000,
        ..scene
    };
    sends(&told_with_its_end(late), 2, &[1, 2]);
}

/// More jumps in a buffer than the map keeps: the first one kept is some rounds after B.
#[test]
fn a_loop_whose_first_jumps_are_not_kept_sends_nothing_from_b_on() {
    let a = osc("a", &[(END - 2 * MS, 1), (END + 2 * MS, 2)]);
    let scene = Scene {
        loop_end: Some(END),
        broken_at: nanos(END + 50 * MS),
        ..Scene::new(a, END, after(0, 1))
    };
    sends_at(&scene, &[(1, -52)]);
}

/// Both go from B to 20 ms before it: only the loop's own jump begins a new round.
#[test]
fn a_loop_sends_its_cues_again_and_a_seek_made_as_it_reaches_b_does_not() {
    let a = osc("a", &[(END - 2 * MS, 1), (END, 2)]);
    let jump = Scene {
        loop_end: Some(END),
        jumps: true,
        ..Scene::new(a, END, after(END - 20 * MS, 1))
    };
    sends_at(&jump, &[(1, -2), (1, 18)]);
    let seek = Scene {
        jumps: false,
        ..jump
    };
    // The seek ends the loop here: A plays on past B.
    sends_at(&seek, &[(1, -2), (2, 20)]);
}

/// 50 ms of rounds not kept are gone: the round heard next is sent, not those too.
#[test]
fn a_loop_whose_first_jumps_are_not_kept_sends_the_round_it_is_in_once() {
    let scene = Scene {
        loop_end: Some(END),
        broken_at: nanos(END + 50 * MS),
        jumps: true,
        ..Scene::new(osc("a", &[(END - 2 * MS, 1)]), END, after(END - 20 * MS, 1))
    };
    sends_at(&scene, &[(1, -52), (1, 18)]);
}

#[test]
fn a_cue_added_before_b_is_sent_while_one_past_b_waits() {
    let a = osc("a", &[(10 * MS, 1), (END + MS, 2)]);
    let edited = osc("a", &[(10 * MS, 1), (END - 20 * MS, 3), (END + MS, 2)]);
    let scene = Scene {
        loop_end: Some(END),
        edited: Some(edited),
        ..Scene::new(a, END, after(0, 1))
    };
    sends(&scene, 2, &[1, 3]);
}

/// The loop turned off 5 ms before B: A plays on past it, on the same line.
#[test]
fn a_cue_past_b_is_sent_once_when_the_loop_is_turned_off_after_an_edit() {
    let a = osc("a", &[(10 * MS, 1), (END + MS, 2)]);
    let edited = osc("a", &[(10 * MS, 1), (END - 20 * MS, 3), (END + MS, 2)]);
    let off = END - 5 * MS;
    let scene = Scene {
        loop_end: Some(END),
        edited: Some(edited),
        broken_at: nanos(off),
        ..Scene::new(
            a,
            END,
            Anchor {
                generation: 1,
                ..after(off, 1)
            },
        )
    };
    sends(&scene, 2, &[1, 3, 2]);
}

/// Every packet of A up to `end`, each once and before the switch, then B's first.
fn runs_into_b<S: Schedule<Track = Timecoded>>(
    b: Timecoded,
    end: i64,
    told: fn(Scene<S>) -> Scene<S>,
    bytes: fn(&S::Packet) -> Vec<u8>,
) {
    let a = (FrameRate::F30, 0);
    let mut schedule = S::for_track(&a, SR, 0);
    let mut expected: Vec<_> = (schedule.locate_packet(0, 0, None).iter())
        .map(bytes)
        .collect();
    expected.extend(
        std::iter::from_fn(|| {
            let next = schedule.next_packet(None);
            schedule.sent();
            next
        })
        .take_while(|(position, _)| *position < end)
        .map(|(_, packet)| bytes(&packet)),
    );
    let last = expected.len() - 1;
    let first = S::for_track(&b, SR, 0).locate_packet(0, 0, None);
    expected.extend(first.iter().map(bytes));
    told(Scene::into_next(a, b, end)).check(bytes, |ran| {
        ran.bytes()
            .starts_with(&expected.iter().map(|b| &b[..]).collect::<Vec<_>>())
            && ran.sent[last].0 < 0
    });
}

#[test]
fn artnet_sends_the_last_frame_just_before_a_track_with_another_timecode() {
    // Frame 3 of A is at 4 800.
    for b in [(FrameRate::F30, 900), (FrameRate::F25, 0)] {
        runs_into_b::<ArtnetSchedule>(b, 4_800 + 2 * MS, |scene| scene, |packet| packet.to_vec());
    }
}

#[test]
fn mtc_sends_the_last_quarter_frame_just_before_a_track_with_another_timecode() {
    // A quarter frame each 400 samples.
    for b in [(FrameRate::F30, 900), (FrameRate::F25, 0)] {
        runs_into_b::<MtcSchedule>(b, 4_800 + 2 * MS, |scene| scene, mtc);
    }
}

/// A quarter frame of A would be at its end, where B begins.
#[test]
fn mtc_sends_no_quarter_frame_at_an_end_told_far_too_late() {
    let late: [fn(_) -> _; 3] = [
        |scene| end_told_off_by(5, scene),
        |scene| end_told_off_by(8, scene),
        |scene| end_told_off_by(15, scene),
    ];
    for told in late {
        runs_into_b::<MtcSchedule>((FrameRate::F30, 900), END, told, mtc);
    }
}

fn mtc(message: &MtcMessage) -> Vec<u8> {
    match message {
        MtcMessage::Full(bytes) => bytes.to_vec(),
        MtcMessage::Quarter(bytes) => bytes.to_vec(),
    }
}

/// Each packet by its mark, and when from the break it goes out, in ms: within 5 of it.
fn sends_at(scene: &Scene<OscSchedule>, expected: &[(u8, i64)]) {
    let first = expected.first().map_or(0, |(_, ms)| *ms);
    let last = expected.last().map_or(0, |(_, ms)| *ms);
    scene.check_timed(mark, (first, last), |ran| {
        ran.bytes().concat() == expected.iter().map(|(mark, _)| *mark).collect::<Vec<_>>()
            && (ran.sent.iter().zip(expected))
                .all(|((at, _), (_, ms))| (at - ms * 1_000_000).abs() < 5_000_000)
    });
}

/// 40 ms late: heard 30, 10 and 1 ms before the break, at it and just after it.
fn late_cues() -> OscTrack {
    let heard = [-30, -10, -1, 0, 5];
    let cues: Vec<_> = (1..)
        .zip(heard)
        .map(|(mark, ms)| (END + ms * MS, mark))
        .collect();
    osc_off_by(40, &cues)
}

const HEARD: [(u8, i64); 3] = [(1, 10), (2, 30), (3, 39)];

#[test]
fn late_cues_heard_before_the_end_go_out_after_it() {
    for stands in [END, 0] {
        sends_at(&Scene::new(late_cues(), END, standing(stands)), &HEARD);
    }
}

#[test]
fn late_cues_heard_before_a_pause_go_out_after_it() {
    for stands in [END, 0] {
        let scene = Scene::new(late_cues(), END, standing(stands));
        sends_at(&told_with_its_end(scene), &HEARD);
    }
}

#[test]
fn late_cues_heard_before_a_switch_go_out_after_it() {
    let b = osc("b", &[(20 * MS, 9)]);
    let expected = [(1, 10), (9, 20), (2, 30), (3, 39)];
    sends_at(&Scene::into_next(late_cues(), b, END), &expected);
}

#[test]
fn late_cues_heard_before_a_loop_jumps_go_out_after_it() {
    let scene = Scene {
        loop_end: Some(END),
        ..Scene::new(late_cues(), END, after(0, 1))
    };
    sends_at(&scene, &HEARD);
}

#[test]
fn late_cues_heard_before_a_seek_go_out_after_it() {
    for to in [END + 500 * MS, END - 50 * MS] {
        let cues = [(END - 30 * MS, 1), (END - 10 * MS, 2)];
        let scene = Scene::new(osc_off_by(40, &cues), END, after(to, 1));
        sends_at(&scene, &HEARD[..2]);
    }
}

/// Seen 3 ms after it is heard, in the buffer after its first, with a pause rendered 50 ms on.
#[test]
fn a_cue_just_after_a_break_seen_late_is_sent_though_the_next_break_is_rendered() {
    let seen_late = |cues: &[(i64, u8)], to: i64| {
        let on = Anchor {
            at_nanos: 2_000_000,
            ..after(to + 2 * MS, 1)
        };
        let paused = Anchor {
            at_nanos: 50_000_000,
            generation: 3,
            ..standing(to + 50 * MS)
        };
        Scene {
            told_ahead: Some(1_000_000),
            oversleeps: true,
            then: vec![on, paused],
            ..Scene::new(osc("a", cues), END, after(to, 1))
        }
    };
    let far = -1_000 * MS;
    let cues = [
        (far - MS, 1),
        (far, 2),
        (far + MS, 3),
        (far + 20 * MS, 4),
        (far + 50 * MS, 5),
    ];
    sends_at(&seen_late(&cues, far), &[(2, 3), (3, 3), (4, 20)]);
    // A short way back: what went out before the break does not go again.
    let back = END - 20 * MS;
    let cues = [(back + MS, 1), (back + 30 * MS, 2)];
    sends_at(&seen_late(&cues, back), &[(1, -19), (2, 30)]);
}

/// Told 3 ms early, by the line before it a cue would be heard after what the break begins with.
#[test]
fn a_late_cue_before_a_break_goes_before_a_late_cue_after_it() {
    for before in [MS / 2, 2 * MS] {
        let a = osc_off_by(40, &[(END - before, 1), (20 * END, 2)]);
        let b = OscTrack {
            id: "b".into(),
            ..osc_off_by(40, &[(0, 2)])
        };
        let expected = [(1, 40 - before / MS), (2, 40)];
        let switch = end_told_off_by(-3, Scene::into_next(a.clone(), b, END));
        sends_at(&switch, &expected);
        let seek = Scene {
            broken_at: nanos(END - 3 * MS),
            ..Scene::new(a, END, after(20 * END, 1))
        };
        sends_at(&told_with_its_end(seek), &expected);
        let start = END - 1_000 * MS;
        let looped = Scene {
            loop_end: Some(END),
            ..Scene::new(
                osc_off_by(40, &[(start, 2), (END - before, 1)]),
                END,
                after(start, 1),
            )
        };
        sends_at(&end_told_off_by(-3, looped), &expected);
    }
}

/// Loaded 20 ms before the break: what is heard after that stays unsent.
#[test]
fn late_cues_heard_before_a_load_go_out_after_it() {
    let scene = Scene {
        load: Some(osc("b", &[(15 * MS, 9)])),
        ..Scene::new(late_cues(), END, after(0, 2))
    };
    sends_at(&scene, &[(1, 10), (9, 15)]);
}

/// 20 ms early.
#[test]
fn an_early_cue_at_b_is_not_sent() {
    let scene = Scene {
        loop_end: Some(END),
        ..Scene::new(
            osc_off_by(-20, &[(END - 5 * MS, 1), (END, 2)]),
            END,
            after(END - 60 * MS, 1),
        )
    };
    // The loop is off after the jump, and plays through B.
    sends_at(&scene, &[(1, -25), (2, 40)]);
}

#[test]
fn an_early_cue_at_the_end_is_not_sent() {
    let a = OscTrack {
        end: END,
        ..osc_off_by(-20, &[(END - 5 * MS, 1), (END, 2)])
    };
    sends_at(&Scene::new(a, END, standing(END)), &[(1, -25)]);
}

/// Told long before it is heard, by a callback later than the sender reads ahead.
#[test]
fn a_cue_at_a_break_told_far_too_late_is_not_sent() {
    let a = osc("a", &[(END - MS / 2, 1), (END, 2), (END + 2 * MS, 3)]);
    let b = osc("b", &[(0, 4)]);
    for ms in [5, 8, 15] {
        let stop = Scene::new(a.clone(), END, standing(END));
        sends(&end_told_off_by(ms, stop), 1, &[1]);
        let next = Scene::into_next(a.clone(), b.clone(), END);
        sends(&end_told_off_by(ms, next), 1, &[1, 4]);
        for then in [standing(END), after(20 * END, 1)] {
            let scene = Scene {
                broken_at: nanos(END) + ms as u64 * 1_000_000,
                ..Scene::new(a.clone(), END, then)
            };
            sends(&told_with_its_end(scene), 1, &[1]);
        }
    }
}

/// A's frame 3 would be at its end, where B begins.
#[test]
fn artnet_sends_no_frame_at_an_end_told_far_too_late() {
    let (a, b) = ((FrameRate::F30, 0), (FrameRate::F30, 900));
    let mut before = ArtnetSchedule::for_track(&a, SR, 0);
    let mut expected: Vec<_> = (0..3).map(|frame| before.locate(frame * 1_600)).collect();
    expected.push(ArtnetSchedule::for_track(&b, SR, 0).locate(0));
    for ms in [5, 8, 15] {
        let scene = Scene::<ArtnetSchedule>::into_next(a, b, END);
        end_told_off_by(ms, scene).check(
            |packet| packet.to_vec(),
            |ran| {
                let expected: Vec<_> = expected.iter().map(|packet| &packet[..]).collect();
                ran.bytes().starts_with(&expected)
            },
        );
    }
}

/// A device that renders `buffer` samples at a time, `lead` ms ahead, and stalls on its way.
#[derive(Clone, Copy)]
struct Stalling<'a> {
    lead: i64,
    buffer: i64,
    /// Before which buffer, and for how many ms.
    stalls: &'a [(i64, u64)],
    /// Before which buffer it is sought to `SOUGHT`.
    seek: Option<i64>,
    /// It loops over this many buffers from 0.
    round: Option<i64>,
    buffers: i64,
    /// The sender is fed this many ms after the first buffer is heard, not before it.
    fed: Option<u64>,
}

const SOUGHT: i64 = 10_000 * MS;

const ONCE: Stalling = Stalling {
    lead: 10,
    buffer: 10 * MS,
    stalls: &[(15, 700)],
    seek: None,
    round: None,
    buffers: 40,
    fed: None,
};

const TWICE: Stalling = Stalling {
    lead: 200,
    stalls: &[(30, 60), (38, 60)],
    buffers: 60,
    ..ONCE
};

const AFTER_A_SEEK: Stalling = Stalling {
    lead: 200,
    stalls: &[(34, 100)],
    seek: Some(30),
    buffers: 60,
    ..ONCE
};

/// When in ns from the epoch, and the packet.
type Timed = (u64, Vec<u8>);

/// What went out and what was heard, in ns: each buffer from its first sample, and the silences.
struct Played {
    sent: Vec<Timed>,
    heard: Vec<(i64, u64)>,
    silent: Vec<std::ops::Range<u64>>,
    /// The most the machine held back the sender, or the thread that renders.
    held: Duration,
}

impl Stalling<'_> {
    fn play<S: Schedule>(&self, track: S::Track, bytes: fn(&S::Packet) -> Vec<u8>) -> Played {
        let epoch = Instant::now();
        let now = move || epoch.elapsed().as_nanos() as u64;
        let sent: Arc<Mutex<Vec<Timed>>> = Arc::default();
        let stalls = Arc::new(Mutex::new(Stalls::new(Duration::ZERO..Duration::MAX)));
        let (record, sending, sleeping) = (sent.clone(), stalls.clone(), stalls.clone());
        let send = Box::new(move |packet: &S::Packet| {
            sending.lock().unwrap().awake(epoch.elapsed());
            record.lock().unwrap().push((now(), bytes(packet)));
            Ok(())
        });
        let wait = Box::new(move |wait| sleep_watched(&sleeping, epoch, wait));
        let sender = TimecodeSender::start_waiting::<S>("test", send, epoch, wait).unwrap();
        let map = Arc::new(TimeMap::default());
        let mut feed = Some(Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some(track),
            offset_frames: 0,
            loads: 1,
            loaded: 1,
            next: None,
            runs_on: false,
        });
        if self.fed.is_none() {
            feed.take().into_iter().for_each(|feed| sender.feed(feed));
        }
        let lead = self.lead * 1_000_000;
        let told = |at_nanos: u64| at_nanos.saturating_add_signed(-lead);
        let sleep_to = |at: u64| thread::sleep(Duration::from_nanos(at.saturating_sub(now())));
        let b = self.round.map(|buffers| buffers * self.buffer);
        let (mut position, mut generation) = (0, 1);
        let mut from = now() + lead.max(0) as u64 + 10_000_000;
        let fed_at = from + self.fed.unwrap_or(0) * 1_000_000;
        let (mut heard, mut silent) = (Vec::new(), Vec::new());
        for buffer in 0..self.buffers {
            let mut at_nanos = from + nanos(buffer * self.buffer);
            for (_, ms) in self.stalls.iter().filter(|(before, _)| *before == buffer) {
                let stopped = at_nanos;
                from += ms * 1_000_000;
                at_nanos += ms * 1_000_000;
                silent.push(stopped..at_nanos);
                stalls.lock().unwrap().idles_from(stopped);
            }
            if let Some(feed) = feed.take_if(|_| fed_at < told(at_nanos)) {
                sleep_to(fed_at);
                // All rendered was heard: it waits for the next render, however late that is told.
                let waits = map.heard_rendered_until() < fed_at;
                let starts = if waits { told(at_nanos) } else { now() };
                stalls.lock().unwrap().starts(Duration::from_nanos(starts));
                sender.feed(feed);
            }
            sleep_to(told(at_nanos));
            if buffer == 0 {
                let mut stalls = stalls.lock().unwrap();
                if self.fed.is_none() {
                    stalls.starts(epoch.elapsed());
                }
                if let Some(b) = b {
                    stalls.idles_from(from + nanos(b));
                }
            }
            let anchor = |position, at_nanos, generation| Anchor {
                position,
                at_nanos,
                playing: true,
                generation,
                loads: 1,
            };
            if self.seek == Some(buffer) {
                stalls.lock().unwrap().idles_from(told(at_nanos));
                map.publish(anchor(position, at_nanos, generation));
                position = SOUGHT;
                generation += 1;
            }
            map.publish_in_loop(anchor(position, at_nanos, generation), b);
            heard.push((position, at_nanos));
            position += self.buffer;
            let until = at_nanos + nanos(self.buffer);
            if b == Some(position) {
                position = 0;
                generation += 1;
                map.publish_wrap(anchor(0, until, generation), b);
            }
            map.rendered_until(until);
            let late = now().saturating_sub(told(at_nanos));
            stalls.lock().unwrap().most(Duration::from_nanos(late));
        }
        thread::sleep(Duration::from_millis(self.lead.max(0) as u64 + 20));
        drop(sender);
        let sent = std::mem::take(&mut *sent.lock().unwrap());
        let held = stalls.lock().unwrap().worst();
        Played {
            sent,
            heard,
            silent,
            held,
        }
    }

    /// What was heard before a stall is sent: nothing more is due until the music goes on.
    fn timecode_waits_to_be_heard<S>(&self, what: &str, bytes: fn(&S::Packet) -> Vec<u8>)
    where
        S: Schedule<Track = Timecoded>,
    {
        not_held_back(HELD, || {
            let played = self.play::<S>((FrameRate::F30, 0), bytes);
            let (sent, silent) = (played.sent, played.silent);
            // What was due just before it may go out a little late.
            let in_silence = |at: u64| {
                let mut silent = silent.iter();
                silent.any(|silent| (silent.start + 5_000_000..silent.end - 500_000).contains(&at))
            };
            let early = sent.iter().filter(|(at, _)| in_silence(*at)).count();
            let after = (sent.iter())
                .filter(|(at, _)| silent.iter().all(|silent| *at >= silent.end))
                .count();
            let seen = format!("{what}: {early} early, {after} after");
            (early == 0 && after > 0, seen, played.held)
        });
    }

    /// Of a cue each 5 ms where it plays: which went out, and how late in ns. With them, the most
    /// the machine held the run back.
    fn cues(&self, ms: i64) -> (Vec<(u8, i64)>, Duration) {
        let first = self.seek.map_or(0, |_| SOUGHT);
        let count = self.round.map_or(200, |buffers| {
            u8::try_from(buffers * self.buffer / (5 * MS)).unwrap()
        });
        // Off the edges of the buffers, where a stall cuts.
        let sample = |mark: u8| first + (5 * i64::from(mark) + 2) * MS;
        let cues: Vec<_> = (0..count).map(|mark| (sample(mark), mark)).collect();
        let track = osc_off_by(ms as i32, &cues);
        let Played {
            sent, heard, held, ..
        } = self.play::<OscSchedule>(track, mark);
        // An early one goes by where it is sent, a late one waits from where it is heard.
        let due = |mark: u8, round: usize| {
            let at = sample(mark) + ms.min(0) * MS;
            if at < first {
                // Due before the music starts there: sent as soon as that is seen.
                return None;
            }
            let mut rounds =
                (heard.iter()).filter(|(from, _)| (0..self.buffer).contains(&(at - from)));
            let (from, heard) = rounds.nth(round)?;
            Some(heard + nanos(at - from) + ms.max(0) as u64 * 1_000_000)
        };
        let mut rounds = [0; 256];
        let late = |(at, packet): Timed| {
            let mark = packet[0];
            let round = &mut rounds[usize::from(mark)];
            let due = due(mark, *round);
            *round += 1;
            (mark, due.map_or(0, |due| at as i64 - due as i64))
        };
        (sent.into_iter().map(late).collect(), held)
    }

    /// Each sent once, in order and no earlier than it is due.
    fn cues_wait_to_be_heard(&self, ms: i64) {
        not_held_back(HELD, || {
            let (sent, held) = self.cues(ms);
            let marks: Vec<u8> = sent.iter().map(|(mark, _)| *mark).collect();
            let early = sent.iter().filter(|(_, late)| *late < -500_000).count();
            let last = marks.iter().max().copied().filter(|_| self.round.is_some());
            let goes_on =
                |two: &[u8]| two[1] == two[0] + 1 || (Some(two[0]) == last && two[1] == 0);
            let missed = marks.windows(2).filter(|two| !goes_on(two)).count();
            let seen = format!("OSC {ms} ms: {early} early, {missed} out of order: {marks:?}");
            (early == 0 && missed == 0 && marks.len() > 20, seen, held)
        });
    }

    fn all_wait_to_be_heard(&self) {
        for ms in [0, 200, -100] {
            self.cues_wait_to_be_heard(ms);
        }
        self.timecode_waits_to_be_heard::<MtcSchedule>("MTC", mtc);
        self.timecode_waits_to_be_heard::<ArtnetSchedule>("Art-Net", |packet| packet.to_vec());
    }
}

#[test]
fn nothing_goes_out_in_a_burst_as_a_stalled_device_plays_on() {
    ONCE.all_wait_to_be_heard();
}

#[test]
fn nothing_goes_out_in_a_burst_when_a_device_far_ahead_stalls_twice() {
    TWICE.all_wait_to_be_heard();
}

#[test]
fn nothing_goes_out_in_a_burst_when_it_stalls_before_a_seek_is_heard() {
    AFTER_A_SEEK.all_wait_to_be_heard();
}

#[test]
fn nothing_goes_out_in_a_burst_when_it_stalls_rounds_ahead_in_a_loop() {
    let looping = Stalling {
        lead: 200,
        stalls: &[(34, 100)],
        round: Some(10),
        buffers: 60,
        ..ONCE
    };
    looping.cues_wait_to_be_heard(0);
}

/// Its lead is not learned yet: only what is due just past what is rendered may go out.
#[test]
fn little_goes_out_when_a_device_stalls_after_a_buffer_or_two() {
    for before in 1..=4 {
        let soon = Stalling {
            stalls: &[(before, 400)],
            ..ONCE
        };
        for ms in [0, 200] {
            not_held_back(HELD, || {
                let (sent, held) = soon.cues(ms);
                let early = sent.iter().filter(|(_, late)| *late < -500_000).count();
                let in_order = sent.is_sorted_by(|(a, _), (b, _)| a + 1 == *b);
                let seen = format!("before {before}, {ms} ms: {early} early: {sent:?}");
                // A cue each 5 ms, over 20 ms.
                (early <= 4 && in_order && sent.len() > 20, seen, held)
            });
        }
    }
}

/// Sent ahead of its sound, which plays once the device goes on: the stall is no reason to wait.
#[test]
fn a_cue_ahead_of_its_sound_is_not_held_back_by_a_stall_told_early() {
    not_held_back(HELD, || {
        let (sent, held) = TWICE.cues(-100);
        let late: Vec<_> = (sent.into_iter())
            .filter(|(_, late)| *late > 15_000_000)
            .collect();
        (late.is_empty(), format!("late: {late:?}"), held)
    });
}

/// Buffers shorter than the anchors kept are apart.
#[test]
fn nothing_goes_out_in_a_burst_when_small_buffers_stall() {
    let small = Stalling {
        lead: 200,
        buffer: 128,
        stalls: &[(110, 60), (142, 60)],
        buffers: 220,
        ..ONCE
    };
    small.cues_wait_to_be_heard(0);
}

/// The pause is rendered but told 8 ms late, and nothing after it: a cue waiting for its offset
/// does not let through one past the pause, to a destination with none.
#[test]
fn a_waiting_cue_lets_nothing_past_a_pause_told_far_too_late() {
    let cue = |sample, dest, mark| OscEvent {
        sample,
        dest,
        bytes: vec![mark],
    };
    let a = OscTrack {
        events: [cue(END - 5 * MS, 0, 1), cue(END + MS, 1, 2)].into(),
        offsets_ms: [50, 0].into(),
        ..osc("a", &[])
    };
    let scene = Scene::<OscSchedule> {
        rendered_past: Some(5_000_000),
        ..Scene::new(a, END, standing(END))
    };
    end_told_off_by(8, scene).check(mark, |ran| ran.bytes().concat() == [1]);
}

/// Fed while it plays: one of `first` is sent first, then each once, in order, and none early.
fn joined_sends_from(joined: Stalling, first: RangeInclusive<u8>) {
    not_held_back(HELD, || {
        let (sent, held) = joined.cues(0);
        let early = sent.iter().filter(|(_, late)| *late < -500_000).count();
        let in_order = sent.is_sorted_by(|(a, _), (b, _)| a + 1 == *b);
        let starts = sent.first().is_some_and(|(mark, _)| first.contains(mark));
        let seen = format!("{early} early: {sent:?}");
        (
            early == 0 && in_order && starts && sent.len() > 20,
            seen,
            held,
        )
    });
}

/// The stall is from 150 to 550 ms, and the device renders again `lead` ms before its end.
#[test]
fn a_sender_fed_while_the_device_stalls_sends_all_that_is_heard_after_it() {
    for (lead, fed) in [(10, 200), (10, 500), (200, 300), (200, 500)] {
        joined_sends_from(
            Stalling {
                lead,
                stalls: &[(15, 400)],
                fed: Some(fed),
                ..ONCE
            },
            30..=30,
        );
    }
}

/// Also when each buffer is told after it was heard, which at first looks like a stall: told at
/// 90 ms and at 130 ms.
#[test]
fn a_sender_fed_while_the_device_plays_sends_nothing_heard_before_that() {
    let fed = Stalling {
        stalls: &[],
        fed: Some(100),
        ..ONCE
    };
    // Cue 20 is heard 2 ms after the feed, which an idle sender may take as long to see.
    joined_sends_from(fed, 20..=21);
    let told_late = Stalling {
        lead: -50,
        buffer: 40 * MS,
        buffers: 10,
        ..fed
    };
    // Held back before that render it says nothing of it; at the render, cue 26 is the first.
    joined_sends_from(told_late, 20..=25);
}
