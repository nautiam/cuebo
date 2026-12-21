//! SLIP framing (RFC 1055, double END) for OSC 1.1 over a stream, as Eos reads on TCP 3037.

use crate::MAX_PACKET;

const END: u8 = 0xC0;
const ESC: u8 = 0xDB;
const ESC_END: u8 = 0xDC;
const ESC_ESC: u8 = 0xDD;

pub fn slip_encode(packet: &[u8], out: &mut Vec<u8>) {
    out.push(END);
    for &byte in packet {
        match byte {
            END => out.extend_from_slice(&[ESC, ESC_END]),
            ESC => out.extend_from_slice(&[ESC, ESC_ESC]),
            _ => out.push(byte),
        }
    }
    out.push(END);
}

/// Packets out of a byte stream, across reads.
#[derive(Debug, Default)]
pub struct SlipDecoder {
    frame: Vec<u8>,
    escaped: bool,
    /// The frame grew past `MAX_PACKET` or broke the escape rule; it is dropped at its END.
    bad: bool,
}

impl SlipDecoder {
    /// The whole packets these bytes end; empty frames are skipped.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        for &byte in bytes {
            if byte == END {
                if !self.frame.is_empty() && !self.bad {
                    packets.push(std::mem::take(&mut self.frame));
                }
                self.frame.clear();
                self.escaped = false;
                self.bad = false;
                continue;
            }
            let data = if self.escaped {
                self.escaped = false;
                match byte {
                    ESC_END => END,
                    ESC_ESC => ESC,
                    _ => {
                        self.bad = true;
                        continue;
                    }
                }
            } else if byte == ESC {
                self.escaped = true;
                continue;
            } else {
                byte
            };
            if self.frame.len() < MAX_PACKET {
                self.frame.push(data);
            } else {
                self.bad = true;
            }
        }
        packets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_end_and_esc_and_round_trips() {
        let packet = [1, END, 2, ESC, 3];
        let mut framed = Vec::new();
        slip_encode(&packet, &mut framed);
        assert_eq!(framed, [END, 1, ESC, ESC_END, 2, ESC, ESC_ESC, 3, END]);
        assert_eq!(SlipDecoder::default().push(&framed), vec![packet.to_vec()]);
    }

    #[test]
    fn joins_a_packet_split_across_pushes() {
        let mut framed = Vec::new();
        slip_encode(&[9, END, 8], &mut framed);
        let mut decoder = SlipDecoder::default();
        assert!(decoder.push(&framed[..3]).is_empty());
        assert_eq!(decoder.push(&framed[3..]), vec![vec![9, END, 8]]);
    }

    #[test]
    fn yields_two_packets_from_one_push_and_skips_empty_frames() {
        let mut framed = Vec::new();
        slip_encode(b"ab", &mut framed);
        slip_encode(b"cd", &mut framed);
        assert_eq!(
            SlipDecoder::default().push(&framed),
            vec![b"ab".to_vec(), b"cd".to_vec()]
        );
    }

    #[test]
    fn drops_an_oversized_or_badly_escaped_frame_and_keeps_the_next() {
        let mut framed = vec![END];
        framed.resize(MAX_PACKET + 2, 7);
        framed.extend_from_slice(&[END, 1, ESC, 2, END]);
        slip_encode(b"ok", &mut framed);
        assert_eq!(SlipDecoder::default().push(&framed), vec![b"ok".to_vec()]);
    }
}
