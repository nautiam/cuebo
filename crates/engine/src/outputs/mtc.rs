//! MIDI timecode: four quarter frames a frame while playing, one full frame at every break.

use std::time::Instant;

use timecode::mtc::{mtc_full_frame, mtc_quarter_frame, quarter_frame_at_sample};
use timecode::{frame_at_sample, wrap_frame, FrameRate, Timecode};

use super::sender::{Schedule, TimecodeSender, Timecoded};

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
#[derive(Clone)]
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

/// What goes out at one moment: a full frame at a break, a quarter frame while playing.
pub(crate) enum MtcMessage {
    Full([u8; 10]),
    Quarter([u8; 2]),
}

impl MtcMessage {
    fn bytes(&self) -> &[u8] {
        match self {
            MtcMessage::Full(bytes) => bytes,
            MtcMessage::Quarter(bytes) => bytes,
        }
    }
}

impl Schedule for MtcSchedule {
    type Packet = MtcMessage;

    type Track = Timecoded;

    fn for_track(&(rate, origin_frame): &Timecoded, engine_rate: u32, offset_frames: i32) -> Self {
        MtcSchedule::new(rate, engine_rate, origin_frame, offset_frames)
    }

    fn locate_packet(
        &mut self,
        position: i64,
        began: i64,
        _from: Option<i64>,
    ) -> Option<MtcMessage> {
        Some(MtcMessage::Full(self.locate(position.max(began))))
    }

    fn next_packet(&mut self, end: Option<i64>) -> Option<(i64, MtcMessage)> {
        let (position, message) = self.clone().next();
        let before = end.is_none_or(|end| position < end);
        before.then_some((position, MtcMessage::Quarter(message)))
    }

    fn sent(&mut self) {
        self.next += 1;
    }
}

pub(crate) fn start_sender(
    mut sink: Box<dyn MidiSink>,
    epoch: Instant,
) -> std::io::Result<TimecodeSender> {
    let send = Box::new(move |message: &MtcMessage| sink.send(message.bytes()));
    TimecodeSender::start::<MtcSchedule>("cuebo-mtc", send, epoch)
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
    use crate::outputs::sender::Feed;
    use crate::outputs::stalls::{overslept_1_ms, waited_to_run};
    use crate::timemap::{Anchor, TimeMap};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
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

    type Sent = Arc<Mutex<Vec<(Stamp, Vec<u8>)>>>;

    /// When a message went out, and how long its thread had waited to run by then.
    #[derive(Clone, Copy)]
    struct Stamp {
        at: Instant,
        waited: Option<Duration>,
    }

    struct Recorder(Sent);

    impl MidiSink for Recorder {
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            let stamp = Stamp {
                at: Instant::now(),
                waited: waited_to_run(),
            };
            self.0.lock().unwrap().push((stamp, bytes.to_vec()));
            Ok(())
        }
    }

    fn sender(map: &Arc<TimeMap>, epoch: Instant) -> (TimecodeSender, Sent) {
        let sent: Sent = Arc::default();
        let sender = start_sender(Box::new(Recorder(sent.clone())), epoch).unwrap();
        sender.feed(feed(map, 0));
        (sender, sent)
    }

    // A slow machine runs the sender late; wait for what it sends instead of a fixed time.
    fn wait_for_sent(sent: &Sent, count: usize) {
        let until = Instant::now() + Duration::from_secs(2);
        while sent.lock().unwrap().len() < count && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn feed(map: &Arc<TimeMap>, offset_frames: i32) -> Feed {
        Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some((FrameRate::F30, 0)),
            offset_frames,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        }
    }

    fn nanos(epoch: Instant) -> u64 {
        epoch.elapsed().as_nanos() as u64
    }

    enum Run {
        Held,
        Off(String),
        /// The machine stalled threads, so the sender's own timing does not show.
        Unseen(String),
    }

    #[test]
    fn sender_keeps_jitter_low_on_a_jittery_clock() {
        // Each run probes the machine for as long as it lasts, so one held at the start is
        // just a run unseen. Where the system does not report what the sender waited to run,
        // a stall of the sender alone still does not come back three runs in a row; a fault in
        // its timing does.
        let mut off = Vec::new();
        for _ in 0..3 {
            match jittery_run() {
                Run::Held => return,
                Run::Off(why) => off.push(why),
                Run::Unseen(why) => eprintln!("not checked: {why}"),
            }
        }
        assert!(off.is_empty(), "{off:?}");
    }

    fn jittery_run() -> Run {
        // A machine that stalls threads during the run cannot show the sender's own timing.
        let probing = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let probe = {
            let probing = probing.clone();
            std::thread::spawn(move || {
                let mut worst = Duration::ZERO;
                while probing.load(std::sync::atomic::Ordering::Relaxed) {
                    worst = worst.max(overslept_1_ms());
                }
                worst
            })
        };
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
        probing.store(false, std::sync::atomic::Ordering::Relaxed);
        let worst = probe.join().unwrap();
        if worst > Duration::from_millis(1) {
            return Run::Unseen(format!("this machine overslept 1 ms by {worst:?}"));
        }
        let sent = sent.lock().unwrap();
        let quarters: Vec<Stamp> = sent
            .iter()
            .filter(|(_, bytes)| bytes[0] == 0xF1)
            .map(|(stamp, _)| *stamp)
            .collect();
        assert!(quarters.len() > 200, "{} quarter frames", quarters.len());
        let step = Duration::from_nanos(1_000_000_000 / 120);
        // A gap may be off by what the thread waited to run around its two sends.
        let pairs: Vec<(Duration, Duration)> = quarters
            .windows(3)
            .skip(59)
            .map(|three| {
                let off = (three[2].at - three[1].at).abs_diff(step);
                let waited = match (three[0].waited, three[2].waited) {
                    (Some(first), Some(last)) => last.saturating_sub(first),
                    _ => Duration::ZERO,
                };
                (off, Duration::from_millis(2) + waited)
            })
            .collect();
        let good = pairs.iter().filter(|(off, allowed)| off < allowed).count();
        if good * 100 < pairs.len() * 99 {
            return Run::Off(format!("{good} of {} within 2 ms", pairs.len()));
        }
        Run::Held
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
    fn a_new_map_whose_first_anchor_was_heard_does_not_step_back() {
        // A device found again: the new core's map comes with its first anchor already heard.
        let epoch = Instant::now();
        let old = Arc::new(TimeMap::default());
        let (sender, sent) = sender(&old, epoch);
        let began = nanos(epoch);
        let on_line = |at_nanos: u64| Anchor {
            position: ((at_nanos - began) * 48 / 1_000_000) as i64,
            at_nanos,
            playing: true,
            generation: 1,
            loads: 0,
        };
        for _ in 0..30 {
            old.publish(on_line(nanos(epoch)));
            std::thread::sleep(Duration::from_millis(10));
        }
        let new = Arc::new(TimeMap::default());
        new.publish(on_line(nanos(epoch) - 60_000_000));
        sender.feed(feed(&new, 0));
        std::thread::sleep(Duration::from_millis(30));
        for _ in 0..10 {
            new.publish(on_line(nanos(epoch)));
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let sent: Vec<Vec<u8>> = sent
            .lock()
            .unwrap()
            .iter()
            .map(|(_, m)| m.clone())
            .collect();
        let fulls: Vec<usize> = (0..sent.len()).filter(|&i| sent[i][0] == 0xF0).collect();
        let [_, join] = fulls[..] else {
            panic!("full frames at {fulls:?}");
        };
        let full = &sent[join];
        let at_join =
            ((u64::from(full[5] & 0x1F) * 60 + u64::from(full[6])) * 60 + u64::from(full[7])) * 30
                + u64::from(full[8]);
        // The frame of the last quarter frame before: its cycle's frame and how far into it.
        let quarters: Vec<[u8; 2]> = (sent[..join].iter())
            .filter(|m| m[0] == 0xF1)
            .map(|m| [m[0], m[1]])
            .collect();
        let start = (0..quarters.len().saturating_sub(7))
            .rev()
            .find(|&i| piece(quarters[i]) == 0)
            .expect("a whole cycle before the join");
        let cycle = assemble(&quarters[start..start + 8], FrameRate::F30);
        let last = (cycle * 4 + (quarters.len() - 1 - start) as u64) / 4;
        assert!(
            at_join >= last,
            "frame {at_join} after quarter frames at {last}"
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
        wait_for_sent(&sent, 1);
        sender.feed(feed(&map, 10));
        publish();
        wait_for_sent(&sent, 2);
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
            next: None,
            runs_on: false,
            ..feed(&map, 0)
        });
        for k in 10..20 {
            map.publish(old(k));
            std::thread::sleep(Duration::from_millis(10));
        }
        // A slow sender may still send the old track's after the feed: only the hour tells.
        let early = sent
            .lock()
            .unwrap()
            .iter()
            .any(|(_, bytes)| new_track(bytes));
        assert!(!early, "sent before the track was loaded");
        let new_at = 48_000 * 2 + 9;
        let new = || Anchor {
            position: new_at,
            at_nanos: nanos(epoch),
            playing: false,
            generation: 2,
            loads: 2,
        };
        map.publish(new());
        let until = Instant::now() + Duration::from_secs(2);
        while !sent
            .lock()
            .unwrap()
            .iter()
            .any(|(_, bytes)| new_track(bytes))
        {
            assert!(Instant::now() < until, "the new track was never located");
            std::thread::sleep(Duration::from_millis(2));
        }
        for _ in 0..5 {
            map.publish(new());
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let sent = sent.lock().unwrap();
        let rate = FrameRate::F30;
        let frame = origin as i64 + frame_at_sample(new_at, SR, rate);
        let fed = sent.iter().position(|(_, bytes)| new_track(bytes)).unwrap();
        assert_eq!(sent[fed..].len(), 1);
        assert_eq!(sent[fed].1, full_frame_at(frame, rate).to_vec());
    }

    /// Carries the new track's hour, 1: a full frame, or the quarter frame of the hour's low bits.
    fn new_track(bytes: &[u8]) -> bool {
        match bytes {
            [0xF0, _, _, _, _, hours, ..] => hours & 0x1F == 1,
            [0xF1, piece] => *piece == 0x61,
            _ => false,
        }
    }
}
