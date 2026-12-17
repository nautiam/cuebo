//! MIDI timecode from a MIDI input port.
// Without devices, only the tests feed messages.
#![cfg_attr(not(feature = "audio"), allow(dead_code))]

use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use timecode::{wrap_frame, MtcEvent, MtcReader, MTC_CYCLE_DELAY_QUARTERS};

use crate::chase::{InputProblem, SampleKind, TimecodeSample, TimecodeSource};

/// The virtual input port Cuebo opens on macOS and Linux.
pub const VIRTUAL_INPUT_NAME: &str = "Cuebo In";

/// What the MIDI driver's callback runs for each message.
pub(crate) struct Feed {
    reader: MtcReader,
    samples: SyncSender<TimecodeSample>,
}

impl Feed {
    pub(crate) fn new(samples: SyncSender<TimecodeSample>) -> Self {
        Feed {
            reader: MtcReader::new(),
            samples,
        }
    }

    pub(crate) fn message(&mut self, bytes: &[u8], now: Instant) {
        if let Some(sample) = self
            .reader
            .push(bytes)
            .and_then(|event| sample_of(event, now))
        {
            let _ = self.samples.try_send(sample);
        }
    }
}

/// The last quarter frame of a cycle comes 1.75 frames after the frame the cycle names began,
/// so the frame after that one began three quarters of a frame ago.
fn sample_of(event: MtcEvent, now: Instant) -> Option<TimecodeSample> {
    match event {
        MtcEvent::Running { cycle, rate } => {
            let quarters_past = u64::from(MTC_CYCLE_DELAY_QUARTERS) - 4;
            let (num, den) = rate.exact();
            let ago = Duration::from_nanos(quarters_past * den * 1_000_000_000 / (4 * num));
            let frame = cycle.to_frame_number(rate).ok()?;
            Some(TimecodeSample {
                at: now.checked_sub(ago)?,
                frame: wrap_frame(frame as i64 + 1, rate),
                rate,
                kind: SampleKind::Running,
            })
        }
        MtcEvent::Locate { timecode, rate } => Some(TimecodeSample {
            at: now,
            frame: timecode.to_frame_number(rate).ok()?,
            rate,
            kind: SampleKind::Locate,
        }),
    }
}

/// `port: None` opens the virtual port "Cuebo In" on macOS and Linux; Windows has none.
#[cfg(feature = "audio")]
pub fn open_mtc(port: Option<&str>) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let (samples, received) = super::queue();
    let mut feed = Feed::new(samples);
    let callback = move |_: u64, bytes: &[u8], _: &mut ()| feed.message(bytes, Instant::now());
    let input = midir::MidiInput::new(VIRTUAL_INPUT_NAME).map_err(|_| InputProblem::InputDevice)?;
    let connection = match port {
        #[cfg(unix)]
        None => {
            use midir::os::unix::VirtualInput;
            input.create_virtual(VIRTUAL_INPUT_NAME, callback, ())
        }
        #[cfg(not(unix))]
        None => return Err(InputProblem::InputDevice),
        Some(name) => {
            let found = input
                .ports()
                .into_iter()
                .find(|port| input.port_name(port).is_ok_and(|found| found == name))
                .ok_or(InputProblem::InputDevice)?;
            input.connect(&found, VIRTUAL_INPUT_NAME, callback, ())
        }
    }
    .map_err(|_| InputProblem::InputDevice)?;
    let problem = super::ProblemFlag::default();
    let stop = Arc::new(AtomicBool::new(false));
    // midir says nothing when a port goes away, so a named port is looked for once a second.
    let watcher = port.map(str::to_string).and_then(|name| {
        let (problem, stop) = (problem.clone(), stop.clone());
        std::thread::Builder::new()
            .name("cuebo-mtc-watch".into())
            .spawn(move || watch(&name, &problem, &stop, port_listed))
            .ok()
    });
    Ok(Box::new(super::Fed::new(
        received,
        problem,
        stop,
        watcher,
        Some(Box::new(connection)),
    )))
}

const WATCH_EVERY: Duration = Duration::from_secs(1);
const WATCH_STEP: Duration = Duration::from_millis(50);

fn watch(
    name: &str,
    problem: &super::ProblemFlag,
    stop: &std::sync::atomic::AtomicBool,
    listed: impl Fn(&str) -> bool,
) {
    use std::sync::atomic::Ordering;
    let mut since = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(WATCH_STEP);
        if since.elapsed() < WATCH_EVERY {
            continue;
        }
        since = Instant::now();
        if !listed(name) {
            problem.set(InputProblem::InputDevice);
            return;
        }
    }
}

#[cfg(feature = "audio")]
fn port_listed(name: &str) -> bool {
    midir::MidiInput::new(VIRTUAL_INPUT_NAME).is_ok_and(|input| {
        input
            .ports()
            .iter()
            .any(|port| input.port_name(port).is_ok_and(|found| found == name))
    })
}

#[cfg(not(feature = "audio"))]
pub fn open_mtc(_: Option<&str>) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    Err(InputProblem::InputDevice)
}

/// MIDI input ports by name, Cuebo's own virtual ports left out.
pub fn mtc_input_ports() -> Vec<String> {
    #[cfg(feature = "audio")]
    if let Ok(input) = midir::MidiInput::new(VIRTUAL_INPUT_NAME) {
        return input
            .ports()
            .iter()
            .filter_map(|port| input.port_name(port).ok())
            .filter(|name| !name.contains(VIRTUAL_INPUT_NAME))
            .filter(|name| !name.contains(crate::outputs::mtc::VIRTUAL_PORT_NAME))
            .collect();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use timecode::mtc::{mtc_full_frame, mtc_message_for_quarter};
    use timecode::{FrameRate, Timecode};

    fn source() -> (Feed, Box<dyn TimecodeSource>) {
        let (samples, received) = crate::inputs::queue();
        let source = crate::inputs::Fed::new(
            received,
            crate::inputs::ProblemFlag::default(),
            Arc::new(AtomicBool::new(false)),
            None,
            None,
        );
        (Feed::new(samples), Box::new(source))
    }

    fn quarter_length(rate: FrameRate) -> Duration {
        let (num, den) = rate.exact();
        Duration::from_nanos(den * 1_000_000_000 / (4 * num))
    }

    #[test]
    fn quarter_frames_at_their_times_give_frame_starts() {
        for rate in FrameRate::ALL {
            let origin = Timecode::parse("01:00:00:00", rate)
                .unwrap()
                .to_frame_number(rate)
                .unwrap();
            let (mut feed, mut source) = source();
            let start = Instant::now();
            for q in 0..8 * 10u32 {
                let message = mtc_message_for_quarter(u64::from(q), origin, rate);
                feed.message(&message, start + quarter_length(rate) * q);
            }
            let mut found = Vec::new();
            source.poll(&mut found);
            assert_eq!(found.len(), 10, "{rate:?}");
            for sample in found {
                assert_eq!(sample.kind, SampleKind::Running);
                assert_eq!(sample.rate, rate);
                // Frame n of the stream starts at quarter 4n.
                let n = sample.frame - origin;
                let expected = start + quarter_length(rate) * (4 * n as u32);
                let error = if sample.at > expected {
                    sample.at - expected
                } else {
                    expected - sample.at
                };
                assert!(
                    error < Duration::from_micros(10),
                    "{rate:?} frame {n}: {error:?}"
                );
            }
        }
    }

    #[test]
    fn a_full_frame_is_a_locate_at_once() {
        let rate = FrameRate::F25;
        let tc = Timecode::parse("02:00:00:10", rate).unwrap();
        let (mut feed, mut source) = source();
        let now = Instant::now();
        feed.message(&mtc_full_frame(tc, rate), now);
        let mut found = Vec::new();
        source.poll(&mut found);
        assert_eq!(
            found,
            [TimecodeSample {
                at: now,
                frame: tc.to_frame_number(rate).unwrap(),
                rate,
                kind: SampleKind::Locate,
            }]
        );
    }

    #[test]
    fn other_midi_gives_nothing() {
        let (mut feed, mut source) = source();
        let now = Instant::now();
        for message in [
            &[0x90, 60, 100][..],
            &[0xF8][..],
            &[0xF1, 0x05][..],
            &[][..],
        ] {
            feed.message(message, now);
        }
        let mut found = Vec::new();
        source.poll(&mut found);
        assert!(found.is_empty());
        assert_eq!(source.problem(), None);
    }

    #[test]
    fn a_port_that_goes_away_is_noticed_within_two_seconds() {
        use std::sync::atomic::Ordering;
        let problem = crate::inputs::ProblemFlag::default();
        let stop = Arc::new(AtomicBool::new(false));
        let present = Arc::new(AtomicBool::new(true));
        let watcher = {
            let (problem, stop, present) = (problem.clone(), stop.clone(), present.clone());
            std::thread::spawn(move || {
                watch("Desk", &problem, &stop, |_| present.load(Ordering::Relaxed))
            })
        };
        std::thread::sleep(Duration::from_millis(1300));
        assert_eq!(problem.get(), None);
        present.store(false, Ordering::Relaxed);
        let deadline = Instant::now() + Duration::from_secs(3);
        while problem.get().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(problem.get(), Some(InputProblem::InputDevice));
        watcher.join().unwrap();
    }

    #[test]
    fn a_stopped_watcher_ends_without_a_problem() {
        let problem = crate::inputs::ProblemFlag::default();
        let stop = Arc::new(AtomicBool::new(true));
        watch("Desk", &problem, &stop, |_| false);
        assert_eq!(problem.get(), None);
    }

    #[test]
    fn a_closed_port_is_an_input_device_problem() {
        let (feed, mut source) = source();
        drop(feed);
        source.poll(&mut Vec::new());
        assert_eq!(source.problem(), Some(InputProblem::InputDevice));
    }
}
