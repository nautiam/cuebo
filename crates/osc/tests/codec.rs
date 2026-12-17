//! Packets as bytes worked out by hand from the OSC 1.0 rules (see `common`), and the limits that
//! keep a packet from the network from costing more than a packet's worth of work.

mod common;

use common::{hex_bytes, msg, packets, rejected};
use cuebo_osc::{
    decode, encode, Arg, DecodeError, EncodeError, Message, MAX_ADDRESS, MAX_ARGS, MAX_PACKET,
    MAX_STRING,
};
use std::path::PathBuf;

fn fixture() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/osc-vectors.json");
    std::fs::read_to_string(path).expect("fixtures/osc-vectors.json")
}

fn encoded(message: &Message) -> Vec<u8> {
    let mut out = Vec::new();
    encode(message, &mut out).expect("encodes");
    out
}

/// The packets this crate writes: one message, with a type tag string.
fn written(name: &str, hex: &str) -> bool {
    !hex.starts_with("2362756e646c65") && !name.starts_with("legacy")
}

#[test]
fn known_packets_are_read() {
    for packet in packets() {
        assert_eq!(
            decode(&hex_bytes(packet.hex)),
            Ok(packet.messages),
            "{}",
            packet.name
        );
    }
}

#[test]
fn known_packets_are_written_byte_for_byte() {
    for packet in packets().iter().filter(|p| written(p.name, p.hex)) {
        assert_eq!(
            encoded(&packet.messages[0]),
            hex_bytes(packet.hex),
            "{}",
            packet.name
        );
    }
}

#[test]
fn a_message_survives_writing_and_reading() {
    for packet in packets() {
        for message in &packet.messages {
            assert_eq!(
                decode(&encoded(message)),
                Ok(vec![message.clone()]),
                "{}",
                packet.name
            );
        }
    }
}

#[test]
fn strings_are_padded_to_a_multiple_of_four_with_at_least_one_zero() {
    for (len, packet_len) in [
        (0, 12),
        (1, 12),
        (3, 12),
        (4, 16),
        (5, 16),
        (7, 16),
        (8, 20),
    ] {
        let text = "x".repeat(len);
        let bytes = encoded(&msg("/s", vec![Arg::Str(text.clone())]));
        assert_eq!(bytes.len(), packet_len, "{len} bytes");
        assert_eq!(bytes.len() % 4, 0);
        assert_eq!(
            decode(&bytes),
            Ok(vec![msg("/s", vec![Arg::Str(text)])]),
            "{len} bytes"
        );
    }
}

#[test]
fn bad_packets_are_refused_with_the_reason() {
    for packet in rejected() {
        let result = decode(&hex_bytes(packet.hex));
        assert_eq!(
            result.as_ref().map_err(|error| format!("{error:?}")),
            Err(packet.error.to_string()),
            "{}",
            packet.name
        );
    }
}

#[test]
fn the_fixture_file_holds_every_vector_and_nothing_else() {
    let text = fixture();
    let mut count = 0;
    for packet in packets() {
        let wanted = format!("\"name\": \"{}\", \"hex\": \"{}\"", packet.name, packet.hex);
        assert!(text.lines().any(|line| line.contains(&wanted)), "{wanted}");
        count += 1;
    }
    for packet in rejected() {
        let wanted = format!(
            "\"name\": \"{}\", \"hex\": \"{}\", \"error\": \"{}\"",
            packet.name, packet.hex, packet.error
        );
        assert!(text.lines().any(|line| line.contains(&wanted)), "{wanted}");
        count += 1;
    }
    assert_eq!(
        text.lines().filter(|l| l.contains("\"hex\"")).count(),
        count
    );
}

#[test]
fn a_packet_cut_anywhere_does_not_panic_and_a_message_cut_is_not_read_as_whole() {
    for packet in packets() {
        let bytes = hex_bytes(packet.hex);
        for cut in 0..bytes.len() {
            let result = decode(&bytes[..cut]);
            if !written(packet.name, packet.hex) {
                continue;
            }
            // The one cut that is a message: the address alone, the way old senders write it.
            if let Ok(found) = result {
                assert_eq!(found.len(), 1, "{} cut at {cut}", packet.name);
                assert!(found[0].args.is_empty(), "{} cut at {cut}", packet.name);
                assert_eq!(found[0].address, packet.messages[0].address);
            }
        }
    }
}

#[test]
fn a_length_that_the_packet_only_claims_is_not_believed() {
    let header = {
        let mut bytes = b"#bundle\0".to_vec();
        bytes.extend_from_slice(&1u64.to_be_bytes());
        bytes
    };
    for size in [i32::MAX, i32::MIN, 1_000_000, 1020, -4, 0] {
        let mut bytes = header.clone();
        bytes.extend_from_slice(&size.to_be_bytes());
        bytes.extend_from_slice(&encoded(&msg("/a", vec![])));
        assert_eq!(decode(&bytes), Err(DecodeError::BadElementSize), "{size}");
    }
}

fn padded(text: &[u8]) -> Vec<u8> {
    let mut out = text.to_vec();
    out.resize((text.len() + 4) & !3, 0);
    out
}

#[test]
fn the_limits_are_where_the_plan_puts_them() {
    // Exactly at each limit.
    let longest = format!("/{}", "a".repeat(MAX_ADDRESS - 1));
    let many = vec![Arg::Int(7); MAX_ARGS];
    let text = Arg::Str("é".repeat(MAX_STRING / 2));
    for message in [
        msg(&longest, vec![]),
        msg("/n", many.clone()),
        msg("/s", vec![text]),
    ] {
        assert_eq!(decode(&encoded(&message)), Ok(vec![message.clone()]));
    }

    // One past each.
    let mut address = padded(format!("/{}", "a".repeat(MAX_ADDRESS)).as_bytes());
    address.extend_from_slice(&padded(b","));
    assert_eq!(decode(&address), Err(DecodeError::AddressTooLong));

    let mut string = padded(b"/s");
    string.extend_from_slice(&padded(b",s"));
    string.extend_from_slice(&padded("a".repeat(MAX_STRING + 1).as_bytes()));
    assert_eq!(decode(&string), Err(DecodeError::StringTooLong));

    assert_eq!(
        decode(&[b'/'; MAX_PACKET + 1]),
        Err(DecodeError::PacketTooLong)
    );
}

#[test]
fn writing_refuses_what_it_could_not_be_read_back() {
    let seed = vec![9, 9, 9];
    let cases: Vec<(Message, EncodeError)> = vec![
        (msg("foo", vec![]), EncodeError::BadAddress),
        (msg("", vec![]), EncodeError::BadAddress),
        (msg("/a\0b", vec![]), EncodeError::BadAddress),
        (
            msg(&format!("/{}", "a".repeat(MAX_ADDRESS)), vec![]),
            EncodeError::AddressTooLong,
        ),
        (
            msg("/n", vec![Arg::True; MAX_ARGS + 1]),
            EncodeError::TooManyArgs,
        ),
        (
            msg("/s", vec![Arg::Str("a\0b".into())]),
            EncodeError::NulInString,
        ),
        (
            msg("/s", vec![Arg::Str("a".repeat(MAX_STRING + 1))]),
            EncodeError::StringTooLong,
        ),
        // Each part is within its limit, the whole is not.
        (
            msg("/s", vec![Arg::Str("a".repeat(MAX_STRING)); 4]),
            EncodeError::PacketTooLong,
        ),
    ];
    for (message, error) in cases {
        let mut out = seed.clone();
        assert_eq!(encode(&message, &mut out), Err(error), "{message:?}");
        assert_eq!(out, seed, "{message:?}: out is left as it was");
    }
}

#[test]
fn writing_appends_to_what_is_there() {
    let mut out = vec![1, 2, 3, 4];
    encode(&msg("/a", vec![]), &mut out).unwrap();
    assert_eq!(&out[..4], &[1, 2, 3, 4]);
    assert_eq!(out.len(), 4 + 8);
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

// Whatever comes in, what comes out is within the limits.
fn within_limits(messages: &[Message]) {
    for message in messages {
        assert!(message.address.starts_with('/'));
        assert!(message.address.len() <= MAX_ADDRESS);
        assert!(message.args.len() <= MAX_ARGS);
        for arg in &message.args {
            if let Arg::Str(text) = arg {
                assert!(text.len() <= MAX_STRING);
            }
        }
    }
}

#[test]
fn a_hundred_thousand_random_packets_do_not_panic() {
    let mut random = Lcg(0x5eed_0511);
    for round in 0..100_000 {
        let len = (random.next() % 1100) as usize;
        let mut bytes: Vec<u8> = (0..len).map(|_| random.next() as u8).collect();
        // Plain noise rarely gets past the first byte, so a third start like real packets.
        match round % 3 {
            1 if !bytes.is_empty() => bytes[0] = b'/',
            2 if bytes.len() >= 8 => bytes[..8].copy_from_slice(b"#bundle\0"),
            _ => {}
        }
        if let Ok(found) = decode(&bytes) {
            within_limits(&found);
        }
    }
}

#[test]
fn known_packets_with_bytes_changed_do_not_panic() {
    let mut random = Lcg(0x0511_5eed);
    for packet in packets() {
        let original = hex_bytes(packet.hex);
        for _ in 0..2_000 {
            let mut bytes = original.clone();
            for _ in 0..1 + random.next() % 3 {
                let at = (random.next() as usize) % bytes.len();
                bytes[at] = random.next() as u8;
            }
            if let Ok(found) = decode(&bytes) {
                within_limits(&found);
            }
        }
    }
}
