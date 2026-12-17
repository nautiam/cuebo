//! Reading ArtTimeCode packets.

use crate::artnet::{ARTNET_ID, ARTNET_TIMECODE_LEN, OP_TIME_CODE, PROTOCOL_VERSION};
use crate::{FrameRate, Timecode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtnetTimecode {
    pub timecode: Timecode,
    pub rate: FrameRate,
    pub stream_id: u8,
}

/// `None` for anything but a well-formed ArtTimeCode carrying a real timecode.
pub fn parse_artnet_timecode(packet: &[u8]) -> Option<ArtnetTimecode> {
    // Later revisions may append fields, so a longer packet is still read.
    if packet.len() < ARTNET_TIMECODE_LEN
        || packet[..8] != ARTNET_ID[..]
        || u16::from_le_bytes([packet[8], packet[9]]) != OP_TIME_CODE
        || u16::from_be_bytes([packet[10], packet[11]]) < PROTOCOL_VERSION
    {
        return None;
    }
    let rate = match packet[18] {
        0 => FrameRate::F24,
        1 => FrameRate::F25,
        2 => FrameRate::F2997Df,
        3 => FrameRate::F30,
        _ => return None,
    };
    let timecode = Timecode {
        frames: packet[14],
        seconds: packet[15],
        minutes: packet[16],
        hours: packet[17],
    };
    timecode.to_frame_number(rate).ok()?;
    Some(ArtnetTimecode {
        timecode,
        rate,
        stream_id: packet[13],
    })
}

/// Like `parse_artnet_timecode`, keeping only packets of one stream.
pub fn parse_artnet_timecode_from(packet: &[u8], stream_id: u8) -> Option<ArtnetTimecode> {
    parse_artnet_timecode(packet).filter(|read| read.stream_id == stream_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artnet::artnet_timecode_packet;

    fn tc(hours: u8, minutes: u8, seconds: u8, frames: u8) -> Timecode {
        Timecode {
            hours,
            minutes,
            seconds,
            frames,
        }
    }

    #[test]
    fn every_rate_and_stream_round_trips() {
        for rate in FrameRate::ALL {
            for timecode in [tc(0, 0, 0, 0), tc(1, 2, 3, 4), tc(23, 59, 59, 23)] {
                for stream_id in [0, 1, 255] {
                    let packet = artnet_timecode_packet(timecode, rate, stream_id);
                    assert_eq!(
                        parse_artnet_timecode(&packet),
                        Some(ArtnetTimecode {
                            timecode,
                            rate,
                            stream_id
                        }),
                        "{rate:?} {timecode} {stream_id}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_longer_packet_or_a_newer_protocol_is_still_read() {
        let packet = artnet_timecode_packet(tc(1, 0, 0, 0), FrameRate::F25, 0);
        let mut longer = packet.to_vec();
        longer.extend([0, 0, 0]);
        assert!(parse_artnet_timecode(&longer).is_some());
        let mut newer = packet;
        newer[11] = 15;
        assert!(parse_artnet_timecode(&newer).is_some());
    }

    #[test]
    fn broken_packets_are_dropped() {
        let good = artnet_timecode_packet(tc(1, 0, 0, 0), FrameRate::F25, 0);
        let mut broken = vec![good[..ARTNET_TIMECODE_LEN - 1].to_vec()];
        for (index, value) in [
            (0, b'X'),
            (7, b'x'),
            (8, 0x01),
            (9, 0x50),
            (11, 13),
            (18, 4),
        ] {
            let mut packet = good;
            packet[index] = value;
            broken.push(packet.to_vec());
        }
        let impossible = [
            (tc(24, 0, 0, 0), FrameRate::F25),
            (tc(1, 60, 0, 0), FrameRate::F25),
            (tc(1, 0, 60, 0), FrameRate::F25),
            (tc(1, 0, 0, 25), FrameRate::F25),
            (tc(1, 0, 0, 24), FrameRate::F24),
            (tc(0, 1, 0, 0), FrameRate::F2997Df),
        ];
        for (timecode, rate) in impossible {
            broken.push(artnet_timecode_packet(timecode, rate, 0).to_vec());
        }
        broken.push(Vec::new());
        for packet in broken {
            assert_eq!(parse_artnet_timecode(&packet), None, "{packet:?}");
        }
    }

    #[test]
    fn only_the_chosen_stream_is_kept() {
        let at = tc(2, 0, 0, 0);
        let master = artnet_timecode_packet(at, FrameRate::F30, 0);
        let other = artnet_timecode_packet(at, FrameRate::F30, 7);
        assert!(parse_artnet_timecode_from(&master, 0).is_some());
        assert!(parse_artnet_timecode_from(&other, 0).is_none());
        assert_eq!(
            parse_artnet_timecode_from(&other, 7).map(|read| read.stream_id),
            Some(7)
        );
    }
}
