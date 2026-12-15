//! Art-Net timecode (ArtTimeCode) packets.
//!
//! One 19-byte UDP packet per frame, sent to port 6454:
//! `"Art-Net\0"`, OpCode 0x9700 (low byte first), protocol version 14, a filler byte,
//! the stream id, then frames, seconds, minutes, hours and the rate type.

use crate::{FrameRate, Timecode};

pub const ARTNET_PORT: u16 = 6454;
pub const ARTNET_TIMECODE_LEN: usize = 19;

const ARTNET_ID: &[u8; 8] = b"Art-Net\0";
const OP_TIME_CODE: u16 = 0x9700;
const PROTOCOL_VERSION: u16 = 14;

/// The `Type` byte of an ArtTimeCode packet.
pub fn artnet_rate_type(rate: FrameRate) -> u8 {
    match rate {
        FrameRate::F24 => 0,
        FrameRate::F25 => 1,
        FrameRate::F2997Df => 2,
        FrameRate::F30 => 3,
    }
}

/// Builds the ArtTimeCode packet for `tc`. `stream_id` 0 is the master stream.
pub fn artnet_timecode_packet(
    tc: Timecode,
    rate: FrameRate,
    stream_id: u8,
) -> [u8; ARTNET_TIMECODE_LEN] {
    let mut packet = [0u8; ARTNET_TIMECODE_LEN];
    packet[..8].copy_from_slice(ARTNET_ID);
    packet[8..10].copy_from_slice(&OP_TIME_CODE.to_le_bytes());
    packet[10..12].copy_from_slice(&PROTOCOL_VERSION.to_be_bytes());
    // packet[12] is a filler byte and stays zero.
    packet[13] = stream_id;
    packet[14] = tc.frames;
    packet[15] = tc.seconds;
    packet[16] = tc.minutes;
    packet[17] = tc.hours;
    packet[18] = artnet_rate_type(rate);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FrameRate, Timecode};

    fn tc(h: u8, m: u8, s: u8, f: u8) -> Timecode {
        Timecode {
            hours: h,
            minutes: m,
            seconds: s,
            frames: f,
        }
    }

    #[test]
    fn packet_bytes() {
        assert_eq!(
            artnet_timecode_packet(tc(1, 2, 3, 4), FrameRate::F30, 0),
            [
                0x41, 0x72, 0x74, 0x2D, 0x4E, 0x65, 0x74, 0x00, 0x00, 0x97, 0x00, 0x0E, 0x00, 0x00,
                0x04, 0x03, 0x02, 0x01, 0x03
            ]
        );
    }

    #[test]
    fn stream_id_and_types() {
        assert_eq!(
            artnet_timecode_packet(tc(0, 0, 0, 0), FrameRate::F24, 7)[13],
            7
        );
        let types: Vec<u8> = FrameRate::ALL
            .iter()
            .map(|r| artnet_timecode_packet(tc(0, 0, 0, 0), *r, 0)[18])
            .collect();
        assert_eq!(types, [0, 1, 2, 3]);
        assert_eq!(ARTNET_PORT, 6454);
    }
}
