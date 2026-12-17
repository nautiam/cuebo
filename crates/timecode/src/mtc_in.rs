//! Reading MIDI timecode: quarter frames gathered into a timecode, full frames as locates.

use crate::{FrameRate, Timecode};

const QUARTER_FRAME_STATUS: u8 = 0xF1;
const PIECES: u8 = 8;

/// Quarter frames from the start of a cycle's frame to the arrival of its last piece.
pub const MTC_CYCLE_DELAY_QUARTERS: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MtcEvent {
    /// Eight pieces in order carried `cycle`. The last of them arrived
    /// `MTC_CYCLE_DELAY_QUARTERS` quarter frames after `cycle` began.
    Running { cycle: Timecode, rate: FrameRate },
    /// A full-frame message: the sender stands at `timecode`.
    Locate { timecode: Timecode, rate: FrameRate },
}

/// Gathers quarter frames; a piece out of order drops the cycle it belongs to.
#[derive(Clone, Debug, Default)]
pub struct MtcReader {
    nibbles: [u8; PIECES as usize],
    /// The piece expected next, once piece 0 of a cycle has arrived.
    next: Option<u8>,
}

impl MtcReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// One whole MIDI message, status byte first. Anything that is not MTC gives `None`.
    pub fn push(&mut self, message: &[u8]) -> Option<MtcEvent> {
        match message {
            [QUARTER_FRAME_STATUS, data] if data & 0x80 == 0 => self.quarter(*data),
            [0xF0, 0x7F, _device, 0x01, 0x01, hours, minutes, seconds, frames, 0xF7] => {
                self.next = None;
                let rate = rate_from_code((hours >> 5) & 0x03);
                let timecode = Timecode {
                    hours: hours & 0x1F,
                    minutes: *minutes,
                    seconds: *seconds,
                    frames: *frames,
                };
                valid(timecode, rate).then_some(MtcEvent::Locate { timecode, rate })
            }
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.next = None;
    }

    fn quarter(&mut self, data: u8) -> Option<MtcEvent> {
        let piece = data >> 4;
        let nibble = data & 0x0F;
        if piece == 0 {
            self.next = Some(0);
        }
        if self.next != Some(piece) {
            self.next = None;
            return None;
        }
        self.nibbles[usize::from(piece)] = nibble;
        if piece + 1 < PIECES {
            self.next = Some(piece + 1);
            return None;
        }
        self.next = None;
        let n = &self.nibbles;
        let rate = rate_from_code((n[7] >> 1) & 0x03);
        let cycle = Timecode {
            frames: n[0] | (n[1] << 4),
            seconds: n[2] | (n[3] << 4),
            minutes: n[4] | (n[5] << 4),
            hours: n[6] | ((n[7] & 0x01) << 4),
        };
        valid(cycle, rate).then_some(MtcEvent::Running { cycle, rate })
    }
}

fn rate_from_code(code: u8) -> FrameRate {
    match code {
        0 => FrameRate::F24,
        1 => FrameRate::F25,
        2 => FrameRate::F2997Df,
        _ => FrameRate::F30,
    }
}

/// In range for the rate, and not a label drop-frame skips.
fn valid(tc: Timecode, rate: FrameRate) -> bool {
    tc.to_frame_number(rate).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mtc::{mtc_full_frame, mtc_message_for_quarter, mtc_quarter_frame};
    use crate::wrap_frame;

    fn label(text: &str, rate: FrameRate) -> Timecode {
        Timecode::parse(text, rate).unwrap()
    }

    fn frame(text: &str, rate: FrameRate) -> u64 {
        label(text, rate).to_frame_number(rate).unwrap()
    }

    fn feed(reader: &mut MtcReader, messages: impl IntoIterator<Item = [u8; 2]>) -> Vec<MtcEvent> {
        messages
            .into_iter()
            .filter_map(|message| reader.push(&message))
            .collect()
    }

    fn quarters(origin: u64, rate: FrameRate, range: std::ops::Range<u64>) -> Vec<[u8; 2]> {
        range
            .map(|q| mtc_message_for_quarter(q, origin, rate))
            .collect()
    }

    #[test]
    fn every_rate_round_trips_through_the_encoder() {
        for rate in FrameRate::ALL {
            for start in ["00:00:00:00", "01:00:00:00", "23:59:58:00"] {
                let origin = frame(start, rate);
                let events = feed(&mut MtcReader::new(), quarters(origin, rate, 0..8 * 40));
                assert_eq!(events.len(), 40, "{rate:?} {start}");
                for (k, event) in events.iter().enumerate() {
                    let cycle = wrap_frame(origin as i64 + 2 * k as i64, rate);
                    assert_eq!(
                        *event,
                        MtcEvent::Running {
                            cycle: Timecode::from_frame_number(cycle, rate),
                            rate
                        },
                        "{rate:?} {start} cycle {k}"
                    );
                }
            }
        }
    }

    #[test]
    fn drop_frame_cycles_cross_minute_marks() {
        let rate = FrameRate::F2997Df;
        for start in ["00:00:59;26", "00:09:59;26"] {
            let events = feed(
                &mut MtcReader::new(),
                quarters(frame(start, rate), rate, 0..8 * 4),
            );
            let labels: Vec<_> = events
                .iter()
                .map(|event| match event {
                    MtcEvent::Running { cycle, .. } => cycle.to_string(),
                    other => panic!("{other:?}"),
                })
                .collect();
            let expected: Vec<String> = (0..4)
                .map(|k| Timecode::from_frame_number(frame(start, rate) + 2 * k, rate).to_string())
                .collect();
            assert_eq!(labels, expected, "{start}");
        }
    }

    #[test]
    fn a_reader_joining_mid_cycle_waits_for_the_next_piece_zero() {
        let rate = FrameRate::F25;
        let origin = frame("01:00:00:00", rate);
        let events = feed(&mut MtcReader::new(), quarters(origin, rate, 3..8 * 3));
        assert_eq!(
            events.first(),
            Some(&MtcEvent::Running {
                cycle: Timecode::from_frame_number(origin + 2, rate),
                rate
            })
        );
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn a_lost_piece_drops_its_cycle_only() {
        let rate = FrameRate::F30;
        let origin = frame("02:00:00:00", rate);
        let mut messages = quarters(origin, rate, 0..8 * 3);
        messages.remove(8 + 5);
        let events = feed(&mut MtcReader::new(), messages);
        let cycles: Vec<_> = events
            .iter()
            .map(|event| match event {
                MtcEvent::Running { cycle, .. } => cycle.to_frame_number(rate).unwrap(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(cycles, [origin, origin + 4]);
    }

    #[test]
    fn pieces_out_of_order_or_backwards_give_nothing() {
        let rate = FrameRate::F25;
        let origin = frame("01:00:00:00", rate);
        let mut backwards = quarters(origin, rate, 0..8 * 3);
        backwards.reverse();
        assert!(feed(&mut MtcReader::new(), backwards).is_empty());

        let mut swapped = quarters(origin, rate, 0..8);
        swapped.swap(2, 3);
        assert!(feed(&mut MtcReader::new(), swapped).is_empty());
    }

    #[test]
    fn a_full_frame_is_a_locate_and_drops_the_cycle_in_progress() {
        for rate in FrameRate::ALL {
            let tc = label("10:20:30:12", rate);
            let mut full = mtc_full_frame(tc, rate);
            assert_eq!(
                MtcReader::new().push(&full),
                Some(MtcEvent::Locate { timecode: tc, rate })
            );
            full[2] = 0x05;
            assert_eq!(
                MtcReader::new().push(&full),
                Some(MtcEvent::Locate { timecode: tc, rate }),
                "any device id"
            );
        }

        let rate = FrameRate::F25;
        let origin = frame("01:00:00:00", rate);
        let messages = quarters(origin, rate, 0..8);
        let mut reader = MtcReader::new();
        assert!(feed(&mut reader, messages[..4].iter().copied()).is_empty());
        assert!(matches!(
            reader.push(&mtc_full_frame(label("05:00:00:00", rate), rate)),
            Some(MtcEvent::Locate { .. })
        ));
        assert!(feed(&mut reader, messages[4..].iter().copied()).is_empty());
    }

    #[test]
    fn impossible_timecodes_are_ignored() {
        let rate = FrameRate::F25;
        let late = Timecode {
            hours: 1,
            minutes: 0,
            seconds: 0,
            frames: 25,
        };
        assert_eq!(MtcReader::new().push(&mtc_full_frame(late, rate)), None);

        let dropped = Timecode {
            hours: 0,
            minutes: 1,
            seconds: 0,
            frames: 0,
        };
        let df = FrameRate::F2997Df;
        assert_eq!(MtcReader::new().push(&mtc_full_frame(dropped, df)), None);
        let cycle: Vec<_> = (0..8)
            .map(|piece| mtc_quarter_frame(dropped, df, piece))
            .collect();
        assert!(feed(&mut MtcReader::new(), cycle).is_empty());

        let sixty = Timecode {
            hours: 0,
            minutes: 0,
            seconds: 60,
            frames: 0,
        };
        let cycle: Vec<_> = (0..8)
            .map(|piece| mtc_quarter_frame(sixty, rate, piece))
            .collect();
        assert!(feed(&mut MtcReader::new(), cycle).is_empty());
    }

    #[test]
    fn other_midi_is_ignored() {
        let mut reader = MtcReader::new();
        for message in [
            &[0x90, 60, 100][..],
            &[0xF1][..],
            &[0xF1, 0x80][..],
            &[0xF0, 0x7F, 0x7F, 0x01, 0x02, 0, 0, 0, 0, 0xF7][..],
            &[0xF0, 0x7F, 0x7F, 0x01, 0x01, 0, 0, 0][..],
            &[][..],
        ] {
            assert_eq!(reader.push(message), None, "{message:?}");
        }
    }
}
