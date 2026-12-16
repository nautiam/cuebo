//! MIDI timecode: four quarter frames a frame while playing, one full frame at every break.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use thread_priority::{set_current_thread_priority, ThreadPriority};
use timecode::mtc::{mtc_full_frame, mtc_quarter_frame, quarter_frame_at_sample};
use timecode::{frame_at_sample, wrap_frame, FrameRate, Timecode};

use crate::timemap::{Smoother, TimeMap};

/// The port made on macOS and Linux when no port is chosen.
pub const VIRTUAL_PORT_NAME: &str = "Cuebo";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MtcConfig {
    pub enabled: bool,
    /// A real output port by name; `None` is the virtual port.
    pub port: Option<String>,
    pub offset_frames: i32,
}

pub trait MidiSink: Send {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
}

const PIECES: i64 = 8;

/// Which message goes out at which engine sample, for one track.
pub struct MtcSchedule {
    rate: FrameRate,
    engine_rate: u32,
    /// Timecode frame at engine sample 0, with the output's offset added.
    origin: i64,
    next: i64,
}

impl MtcSchedule {
    pub fn new(rate: FrameRate, engine_rate: u32, origin_frame: u64, offset_frames: i32) -> Self {
        MtcSchedule {
            rate,
            engine_rate,
            origin: (origin_frame % rate.frames_per_day()) as i64 + i64::from(offset_frames),
            next: 0,
        }
    }

    /// The full frame for `position`; quarter frames start again at the first cycle boundary
    /// at or after it.
    pub fn locate(&mut self, position: i64) -> [u8; 10] {
        let quarter = quarter_frame_at_sample(position, self.engine_rate, self.rate);
        let first = if self.sample_at_quarter(quarter) == position {
            quarter
        } else {
            quarter + 1
        };
        self.next = first + (PIECES - first.rem_euclid(PIECES)) % PIECES;
        let frame = frame_at_sample(position, self.engine_rate, self.rate);
        mtc_full_frame(self.timecode(frame), self.rate)
    }

    // Never runs out, so not an `Iterator`: the name is the plan's.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> (i64, [u8; 2]) {
        let quarter = self.next;
        self.next += 1;
        let piece = quarter.rem_euclid(PIECES);
        // A cycle carries the timecode of the frame it starts on.
        let cycle_frame = (quarter - piece) / 4;
        let message = mtc_quarter_frame(self.timecode(cycle_frame), self.rate, piece as u8);
        (self.sample_at_quarter(quarter), message)
    }

    /// The first engine sample of quarter frame `quarter`.
    fn sample_at_quarter(&self, quarter: i64) -> i64 {
        let (num, den) = self.rate.exact();
        let scaled = i128::from(quarter) * i128::from(den) * i128::from(self.engine_rate);
        (-(-scaled).div_euclid(4 * i128::from(num))) as i64
    }

    fn timecode(&self, frame: i64) -> Timecode {
        Timecode::from_frame_number(wrap_frame(self.origin + frame, self.rate), self.rate)
    }
}

/// What the sender follows: the time map of the audio side, and the track it plays.
pub(crate) struct Feed {
    pub map: Arc<TimeMap>,
    pub engine_rate: u32,
    /// Frame rate and the timecode frame of the music's first sample.
    pub track: Option<(FrameRate, u64)>,
    pub offset_frames: i32,
    /// Tracks sent to the audio side so far: until it has applied them all, its time map
    /// still shows the old track.
    pub loads: u64,
}

const IDLE: Duration = Duration::from_millis(2);
/// The longest sleep while a message waits, so that a break is seen soon.
const LOOK: Duration = Duration::from_millis(4);
const FAILURES: u32 = 3;

pub(crate) struct MtcSender {
    feeds: Sender<Feed>,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl MtcSender {
    pub(crate) fn start(sink: Box<dyn MidiSink>, epoch: Instant) -> std::io::Result<MtcSender> {
        let (feeds, inbox) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(Mutex::new(None));
        let mut run = Run {
            sink,
            inbox,
            epoch,
            stop: stop.clone(),
            failed: failed.clone(),
        };
        let thread = thread::Builder::new()
            .name("cuebo-mtc".into())
            .spawn(move || {
                // Refused: it still runs, at normal priority.
                let _ = set_current_thread_priority(ThreadPriority::Max);
                run.run();
            })?;
        Ok(MtcSender {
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

impl Drop for MtcSender {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Run {
    sink: Box<dyn MidiSink>,
    inbox: Receiver<Feed>,
    epoch: Instant,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
}

enum Message {
    Full([u8; 10]),
    Quarter([u8; 2]),
}

impl Run {
    fn run(&mut self) {
        let mut feed: Option<Feed> = None;
        let mut schedule: Option<MtcSchedule> = None;
        let mut smoother = Smoother::new(48_000);
        let mut generation = None;
        let mut playing = false;
        let mut pending: Option<(u64, Message)> = None;
        let mut failures = 0;
        while !self.stop.load(Ordering::Acquire) {
            while let Ok(next) = self.inbox.try_recv() {
                smoother = Smoother::new(next.engine_rate);
                schedule = next.track.map(|(rate, origin)| {
                    MtcSchedule::new(rate, next.engine_rate, origin, next.offset_frames)
                });
                generation = None;
                pending = None;
                feed = Some(next);
            }
            let (Some(feed), Some(schedule)) = (&feed, schedule.as_mut()) else {
                thread::sleep(IDLE);
                continue;
            };
            let anchor = feed.map.read();
            // Nothing rendered yet, or still the track before this feed's.
            if anchor.at_nanos == 0 || anchor.loads < feed.loads {
                thread::sleep(IDLE);
                continue;
            }
            smoother.update(anchor);
            if generation != Some(anchor.generation) {
                generation = Some(anchor.generation);
                playing = anchor.playing;
                let full = schedule.locate(anchor.position);
                pending = Some((anchor.at_nanos, Message::Full(full)));
            }
            if pending.is_none() && playing && smoother.generation() == generation {
                let (position, message) = schedule.next();
                pending = Some((smoother.nanos_at(position), Message::Quarter(message)));
            }
            let Some((at, message)) = &pending else {
                thread::sleep(IDLE);
                continue;
            };
            let now = self.epoch.elapsed().as_nanos() as u64;
            if *at > now {
                let wait = Duration::from_nanos(*at - now).min(LOOK);
                spin_sleep::sleep(wait);
                continue;
            }
            let sent = match message {
                Message::Full(bytes) => self.sink.send(bytes),
                Message::Quarter(bytes) => self.sink.send(bytes),
            };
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

#[cfg(feature = "audio")]
struct Port(midir::MidiOutputConnection);

#[cfg(feature = "audio")]
impl MidiSink for Port {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0.send(bytes).map_err(|error| error.to_string())
    }
}

#[cfg(feature = "audio")]
pub(crate) fn open_port(name: Option<&str>) -> Result<Box<dyn MidiSink>, String> {
    let output = midir::MidiOutput::new(VIRTUAL_PORT_NAME).map_err(|error| error.to_string())?;
    let Some(name) = name else {
        #[cfg(unix)]
        {
            use midir::os::unix::VirtualOutput;
            let port = output
                .create_virtual(VIRTUAL_PORT_NAME)
                .map_err(|error| error.to_string())?;
            return Ok(Box::new(Port(port)));
        }
        #[cfg(not(unix))]
        return Err(
            "Windows has no virtual MIDI port: install loopMIDI and choose its port".into(),
        );
    };
    let port = output
        .ports()
        .into_iter()
        .find(|port| output.port_name(port).is_ok_and(|found| found == name))
        .ok_or_else(|| format!("no MIDI output port is named {name}"))?;
    let connection = output
        .connect(&port, VIRTUAL_PORT_NAME)
        .map_err(|error| error.to_string())?;
    Ok(Box::new(Port(connection)))
}

#[cfg(not(feature = "audio"))]
pub(crate) fn open_port(_: Option<&str>) -> Result<Box<dyn MidiSink>, String> {
    Err("this build has no MIDI".into())
}

pub(crate) fn port_names() -> Vec<String> {
    #[cfg(feature = "audio")]
    if let Ok(output) = midir::MidiOutput::new(VIRTUAL_PORT_NAME) {
        return output
            .ports()
            .iter()
            .filter_map(|port| output.port_name(port).ok())
            .collect();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timemap::Anchor;
    use timecode::mtc::mtc_message_for_quarter;
    use timecode::sample_at_frame;

    const SR: u32 = 48_000;

    fn frame(tc: &str, rate: FrameRate) -> u64 {
        Timecode::parse(tc, rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap()
    }

    fn full_frame_at(frame: i64, rate: FrameRate) -> [u8; 10] {
        mtc_full_frame(
            Timecode::from_frame_number(wrap_frame(frame, rate), rate),
            rate,
        )
    }

    /// The timecode the eight pieces of one cycle carry, as a frame number.
    fn assemble(pieces: &[[u8; 2]], rate: FrameRate) -> u64 {
        let nibbles: Vec<u8> = pieces.iter().map(|message| message[1] & 0x0F).collect();
        let tc = Timecode {
            frames: nibbles[0] | (nibbles[1] << 4),
            seconds: nibbles[2] | (nibbles[3] << 4),
            minutes: nibbles[4] | (nibbles[5] << 4),
            hours: nibbles[6] | ((nibbles[7] & 0x01) << 4),
        };
        tc.to_frame_number(rate).unwrap()
    }

    fn piece(message: [u8; 2]) -> u8 {
        message[1] >> 4
    }

    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.0 >> 33) % n
        }
    }

    #[test]
    fn quarter_frames_match_the_timecode_crate() {
        let rate = FrameRate::F30;
        let origin = frame("01:00:00:00", rate);
        let mut schedule = MtcSchedule::new(rate, SR, origin, 0);
        for q in 0..16 {
            assert_eq!(
                schedule.next().1,
                mtc_message_for_quarter(q, origin, rate),
                "q {q}"
            );
        }
    }

    #[test]
    fn pieces_run_0_to_7_without_gaps() {
        for rate in FrameRate::ALL {
            let mut schedule = MtcSchedule::new(rate, SR, 0, 0);
            let mut last = -1;
            for q in 0.. {
                let (position, message) = schedule.next();
                if position >= 10 * i64::from(SR) {
                    break;
                }
                assert_eq!(piece(message), (q % 8) as u8, "{rate:?} q {q}");
                assert!(position > last, "{rate:?} q {q}");
                last = position;
            }
        }
    }

    #[test]
    fn four_quarter_frames_per_frame_at_the_right_samples() {
        for rate in FrameRate::ALL {
            let mut schedule = MtcSchedule::new(rate, SR, 0, 0);
            for q in 0..4000i64 {
                let (position, _) = schedule.next();
                assert_eq!(quarter_frame_at_sample(position, SR, rate), q, "{rate:?}");
                assert_eq!(
                    quarter_frame_at_sample(position - 1, SR, rate),
                    q - 1,
                    "{rate:?}"
                );
                if q % 4 == 0 {
                    assert_eq!(position, sample_at_frame(q / 4, SR, rate), "{rate:?}");
                }
            }
        }
    }

    #[test]
    fn locate_sends_a_full_frame_then_restarts_at_piece_0() {
        let rate = FrameRate::F25;
        let origin = frame("10:00:00:00", rate);
        let mut schedule = MtcSchedule::new(rate, SR, origin, 0);
        // Three quarter frames into a cycle.
        let at = sample_at_frame(40, SR, rate) + 3 * SR as i64 / (4 * 25) + 7;
        let full = schedule.locate(at);
        assert_eq!(full, full_frame_at(origin as i64 + 40, rate));
        let (position, message) = schedule.next();
        assert_eq!(piece(message), 0);
        assert_eq!(position, sample_at_frame(42, SR, rate));
        let tc = Timecode::from_frame_number(origin + 42, rate);
        assert_eq!(message[1] & 0x0F, tc.frames & 0x0F);
    }

    #[test]
    fn offset_frames_shift_the_timecode() {
        let rate = FrameRate::F30;
        let origin = frame("01:00:00:00", rate);
        let mut schedule = MtcSchedule::new(rate, SR, origin, 2);
        assert_eq!(schedule.locate(0), full_frame_at(origin as i64 + 2, rate));
        let pieces: Vec<[u8; 2]> = (0..8).map(|_| schedule.next().1).collect();
        assert_eq!(assemble(&pieces, rate), origin + 2);

        let mut schedule = MtcSchedule::new(rate, SR, 0, -2);
        assert_eq!(schedule.locate(0), full_frame_at(-2, rate));
        let pieces: Vec<[u8; 2]> = (0..8).map(|_| schedule.next().1).collect();
        assert_eq!(assemble(&pieces, rate), frame("23:59:59:28", rate));
    }

    #[test]
    fn pre_roll_counts_up_like_ltc() {
        let rate = FrameRate::F2997Df;
        let origin = frame("01:00:00:00", rate);
        let mut schedule = MtcSchedule::new(rate, SR, origin, 0);
        schedule.locate(-2 * i64::from(SR) + 123);
        let mut message = schedule.next();
        for _ in 0..30 {
            assert_eq!(piece(message.1), 0);
            let mut pieces = vec![message.1];
            for _ in 0..7 {
                pieces.push(schedule.next().1);
            }
            message = schedule.next();
            let heard = origin as i64 + frame_at_sample(message.0, SR, rate);
            assert_eq!(assemble(&pieces, rate) + 2, wrap_frame(heard, rate));
        }
        assert!(message.0 > 0, "the count reached the music");
    }

    #[test]
    fn drop_frame_sets_the_rate_bits() {
        let mut schedule = MtcSchedule::new(FrameRate::F2997Df, SR, 0, 0);
        let seventh = (0..8).map(|_| schedule.next().1).last().unwrap();
        assert_eq!((seventh[1] & 0x0F) >> 1, 2);
    }

    #[test]
    fn random_seeks_never_reorder_pieces() {
        let rate = FrameRate::F24;
        let mut schedule = MtcSchedule::new(rate, SR, 0, 0);
        let mut random = Lcg(7);
        for _ in 0..500 {
            let at = random.below(11_000_000) as i64 - 1_000_000;
            schedule.locate(at);
            let mut last: Option<(i64, u8)> = None;
            for _ in 0..random.below(20) + 1 {
                let (position, message) = schedule.next();
                match last {
                    None => {
                        assert_eq!(piece(message), 0);
                        assert!(position >= at);
                    }
                    Some((before, previous)) => {
                        assert_eq!(piece(message), (previous + 1) % 8);
                        assert!(position > before);
                    }
                }
                last = Some((position, piece(message)));
            }
        }
    }

    type Sent = Arc<Mutex<Vec<(Instant, Vec<u8>)>>>;

    struct Recorder(Sent);

    impl MidiSink for Recorder {
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .push((Instant::now(), bytes.to_vec()));
            Ok(())
        }
    }

    fn sender(map: &Arc<TimeMap>, epoch: Instant) -> (MtcSender, Sent) {
        let sent: Sent = Arc::default();
        let sender = MtcSender::start(Box::new(Recorder(sent.clone())), epoch).unwrap();
        sender.feed(feed(map, 0));
        (sender, sent)
    }

    fn feed(map: &Arc<TimeMap>, offset_frames: i32) -> Feed {
        Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some((FrameRate::F30, 0)),
            offset_frames,
            loads: 0,
        }
    }

    fn nanos(epoch: Instant) -> u64 {
        epoch.elapsed().as_nanos() as u64
    }

    #[test]
    fn sender_keeps_jitter_low_on_a_jittery_clock() {
        let worst = (0..50)
            .map(|_| {
                let asked = Instant::now();
                spin_sleep::sleep(Duration::from_millis(1));
                asked.elapsed().saturating_sub(Duration::from_millis(1))
            })
            .max()
            .unwrap();
        if worst > Duration::from_millis(1) {
            eprintln!("skipped: this machine overslept 1 ms by {worst:?}");
            return;
        }
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let (sender, sent) = sender(&map, epoch);
        let mut random = Lcg(3);
        let began = nanos(epoch) + 20_000_000;
        // Callbacks every 10 ms, each one's time off by up to 5 ms either way.
        for k in 0..200u64 {
            let jitter = random.below(10_000_001) as i64 - 5_000_000;
            map.publish(Anchor {
                position: 480 * k as i64,
                at_nanos: (began as i64 + k as i64 * 10_000_000 + jitter) as u64,
                playing: true,
                generation: 1,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let sent = sent.lock().unwrap();
        let quarters: Vec<Instant> = sent
            .iter()
            .filter(|(_, bytes)| bytes[0] == 0xF1)
            .map(|(at, _)| *at)
            .collect();
        assert!(quarters.len() > 200, "{} quarter frames", quarters.len());
        let step = Duration::from_nanos(1_000_000_000 / 120);
        let off: Vec<Duration> = quarters
            .windows(2)
            .skip(60)
            .map(|pair| (pair[1] - pair[0]).abs_diff(step))
            .collect();
        let good = off
            .iter()
            .filter(|off| **off < Duration::from_millis(2))
            .count();
        assert!(
            good * 100 >= off.len() * 99,
            "{} of {} within 2 ms",
            good,
            off.len()
        );
    }

    #[test]
    fn pause_sends_one_full_frame_and_goes_quiet() {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let (sender, sent) = sender(&map, epoch);
        for k in 0..30u64 {
            map.publish(Anchor {
                position: 480 * k as i64,
                at_nanos: nanos(epoch),
                playing: true,
                generation: 1,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        let paused_at = 480 * 30 + 17;
        for _ in 0..30 {
            map.publish(Anchor {
                position: paused_at,
                at_nanos: nanos(epoch),
                playing: false,
                generation: 2,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let sent = sent.lock().unwrap();
        assert_eq!(sent[0].1[0], 0xF0, "playing starts with a full frame");
        assert!(sent.iter().filter(|(_, bytes)| bytes[0] == 0xF1).count() > 20);
        let fulls: Vec<usize> = (0..sent.len()).filter(|&i| sent[i].1[0] == 0xF0).collect();
        assert_eq!(fulls.len(), 2, "one full frame to start, one at the pause");
        let rate = FrameRate::F30;
        let full = full_frame_at(frame_at_sample(paused_at, SR, rate), rate);
        assert_eq!(sent[fulls[1]].1, full.to_vec());
        assert_eq!(
            fulls[1],
            sent.len() - 1,
            "something was sent after the pause"
        );
    }

    #[test]
    fn a_new_offset_moves_the_timecode_on_the_same_port() {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let (sender, sent) = sender(&map, epoch);
        let paused_at = 48_000 * 3 + 5;
        let publish = || {
            map.publish(Anchor {
                position: paused_at,
                at_nanos: nanos(epoch),
                playing: false,
                generation: 1,
                loads: 0,
            })
        };
        publish();
        std::thread::sleep(Duration::from_millis(50));
        sender.feed(feed(&map, 10));
        publish();
        std::thread::sleep(Duration::from_millis(50));
        drop(sender);
        let sent = sent.lock().unwrap();
        let rate = FrameRate::F30;
        let frame = frame_at_sample(paused_at, SR, rate);
        let fulls: Vec<&Vec<u8>> = sent.iter().map(|(_, bytes)| bytes).collect();
        assert_eq!(
            fulls,
            [
                &full_frame_at(frame, rate).to_vec(),
                &full_frame_at(frame + 10, rate).to_vec()
            ]
        );
    }

    #[test]
    fn a_new_track_is_located_only_once_the_audio_side_has_it() {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let (sender, sent) = sender(&map, epoch);
        let old = |k: i64| Anchor {
            position: 480 * k,
            at_nanos: nanos(epoch),
            playing: true,
            generation: 1,
            loads: 1,
        };
        for k in 0..10 {
            map.publish(old(k));
            std::thread::sleep(Duration::from_millis(10));
        }
        let origin = 3_600 * 30;
        sender.feed(Feed {
            track: Some((FrameRate::F30, origin)),
            loads: 2,
            ..feed(&map, 0)
        });
        let fed = sent.lock().unwrap().len();
        for k in 10..20 {
            map.publish(old(k));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            sent.lock().unwrap().len(),
            fed,
            "sent before the track was loaded"
        );
        let new_at = 48_000 * 2 + 9;
        for _ in 0..5 {
            map.publish(Anchor {
                position: new_at,
                at_nanos: nanos(epoch),
                playing: false,
                generation: 2,
                loads: 2,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let sent = sent.lock().unwrap();
        let rate = FrameRate::F30;
        let frame = origin as i64 + frame_at_sample(new_at, SR, rate);
        assert_eq!(sent[fed..].len(), 1);
        assert_eq!(sent[fed].1, full_frame_at(frame, rate).to_vec());
    }
}
