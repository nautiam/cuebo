//! The vectors of `fixtures/osc-vectors.json`, as the tests see them. A test checks that every
//! one is also in the file, so the two cannot drift apart.

use cuebo_osc::{Arg, Message};

pub struct Packet {
    pub name: &'static str,
    pub hex: &'static str,
    pub messages: Vec<Message>,
}

pub struct Rejected {
    pub name: &'static str,
    pub hex: &'static str,
    pub error: &'static str,
}

pub fn msg(address: &str, args: Vec<Arg>) -> Message {
    Message {
        address: address.into(),
        args,
    }
}

pub fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2)
        .map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap())
        .collect()
}

pub fn packets() -> Vec<Packet> {
    let table: Vec<(&'static str, &'static str, Vec<Message>)> = vec![
        ("no arguments", "2f666f6f000000002c000000", vec![msg("/foo", vec![])]),
        ("one int", "2f6100002c69000000000005", vec![msg("/a", vec![Arg::Int(5)])]),
        ("a negative int", "2f6100002c690000ffffffff", vec![msg("/a", vec![Arg::Int(-1)])]),
        ("one float", "2f6100002c6600003fc00000", vec![msg("/a", vec![Arg::Float(1.5)])]),
        ("a negative float", "2f6100002c660000be800000", vec![msg("/a", vec![Arg::Float(-0.25)])]),
        ("empty string", "2f7300002c73000000000000", vec![msg("/s", vec![Arg::Str("".into())])]),
        ("string of 1 byte", "2f7300002c73000061000000", vec![msg("/s", vec![Arg::Str("a".into())])]),
        ("string of 3 bytes", "2f7300002c73000061626300", vec![msg("/s", vec![Arg::Str("abc".into())])]),
        ("string of 4 bytes", "2f7300002c7300006162636400000000", vec![msg("/s", vec![Arg::Str("abcd".into())])]),
        ("string of 2 bytes in 1 character", "2f7300002c730000c3a90000", vec![msg("/s", vec![Arg::Str("é".into())])]),
        ("true", "2f7400002c540000", vec![msg("/t", vec![Arg::True])]),
        ("false", "2f7400002c460000", vec![msg("/t", vec![Arg::False])]),
        ("several arguments", "2f6d6978000000002c696673544600000000000c3f00000068690000", vec![msg("/mix", vec![Arg::Int(12), Arg::Float(0.5), Arg::Str("hi".into()), Arg::True, Arg::False])]),
        ("address of one slash", "2f0000002c000000", vec![msg("/", vec![])]),
        ("address of 4 bytes", "2f616263000000002c69000000000001", vec![msg("/abc", vec![Arg::Int(1)])]),
        ("a long address", "2f6375652f31322f73746172742f6e6f770000002c69000000000001", vec![msg("/cue/12/start/now", vec![Arg::Int(1)])]),
        ("legacy message without a type tag string", "2f666f6f00000000", vec![msg("/foo", vec![])]),
        ("bundle of two messages", "2362756e646c650000000000000000010000000c2f6100002c690000000000010000000c2f6200002c73000078000000", vec![msg("/a", vec![Arg::Int(1)]), msg("/b", vec![Arg::Str("x".into())])]),
        ("empty bundle", "2362756e646c65000000000000000001", vec![]),
        ("bundle in a bundle", "2362756e646c65000000000000000000000000202362756e646c650000000000000000010000000c2f6100002c69000000000001", vec![msg("/a", vec![Arg::Int(1)])]),
        ("bundles nested 4 deep", "2362756e646c65000000000000000001000000482362756e646c65000000000000000001000000342362756e646c65000000000000000001000000202362756e646c650000000000000000010000000c2f6100002c69000000000001", vec![msg("/a", vec![Arg::Int(1)])]),
        ("bundle with a message and a bundle", "2362756e646c650000000000000000010000000c2f6100002c69000000000001000000202362756e646c650000000000000000010000000c2f6200002c73000078000000", vec![msg("/a", vec![Arg::Int(1)]), msg("/b", vec![Arg::Str("x".into())])]),
    ];
    table
        .into_iter()
        .map(|(name, hex, messages)| Packet {
            name,
            hex,
            messages,
        })
        .collect()
}

pub fn rejected() -> Vec<Rejected> {
    vec![
        Rejected { name: "empty packet", hex: "", error: "Truncated" },
        Rejected { name: "address without a slash", hex: "666f6f002c000000", error: "BadAddress" },
        Rejected { name: "address cut short", hex: "2f666f", error: "Truncated" },
        Rejected { name: "address without its end", hex: "2f666f6f", error: "Truncated" },
        Rejected { name: "message cut after the address", hex: "2f666f6f0000", error: "Truncated" },
        Rejected { name: "type tag string without a comma", hex: "2f6100006900000000000001", error: "BadTypeTag" },
        Rejected { name: "unknown type", hex: "2f6100002c780000", error: "UnknownType(120)" },
        Rejected { name: "blob type", hex: "2f6100002c62000000000000", error: "UnknownType(98)" },
        Rejected { name: "int cut short", hex: "2f6100002c6900000000", error: "Truncated" },
        Rejected { name: "float cut short", hex: "2f6100002c660000000000", error: "Truncated" },
        Rejected { name: "string without its end", hex: "2f6100002c73000061626364", error: "Truncated" },
        Rejected { name: "string cut inside its padding", hex: "2f6100002c730000616200", error: "Truncated" },
        Rejected { name: "string padding that is not zero", hex: "2f6100002c73000061620078", error: "BadPadding" },
        Rejected { name: "string that is not UTF-8", hex: "2f6100002c730000fffe0000", error: "BadString" },
        Rejected { name: "address padding that is not zero", hex: "2f6100782c000000", error: "BadPadding" },
        Rejected { name: "type tags padding that is not zero", hex: "2f6100002c69007800000001", error: "BadPadding" },
        Rejected { name: "17 arguments", hex: "2f6100002c54545454545454545454545454545454540000", error: "TooManyArgs" },
        Rejected { name: "bytes after the arguments", hex: "2f6100002c6900000000000100000000", error: "TrailingBytes" },
        Rejected { name: "bundle header cut short", hex: "2362756e646c6500000000", error: "Truncated" },
        Rejected { name: "bundle element longer than the rest", hex: "2362756e646c65000000000000000001000000402f6100002c000000", error: "BadElementSize" },
        Rejected { name: "bundle element of negative size", hex: "2362756e646c65000000000000000001fffffffc2f6100002c000000", error: "BadElementSize" },
        Rejected { name: "bundle element of size 0", hex: "2362756e646c6500000000000000000100000000", error: "BadElementSize" },
        Rejected { name: "bundle element size not a multiple of 4", hex: "2362756e646c65000000000000000001000000062f6100002c0000000000", error: "BadElementSize" },
        Rejected { name: "bundle element size cut short", hex: "2362756e646c650000000000000000010000", error: "Truncated" },
        Rejected { name: "bundles nested 5 deep", hex: "2362756e646c650000000000000000010000005c2362756e646c65000000000000000001000000482362756e646c65000000000000000001000000342362756e646c65000000000000000001000000202362756e646c650000000000000000010000000c2f6100002c69000000000001", error: "BundleTooDeep" },
        Rejected { name: "bundle holding a bad message", hex: "2362756e646c6500000000000000000100000008666f6f002c000000", error: "BadAddress" },
        Rejected { name: "only an address of 3 bytes", hex: "616263", error: "BadAddress" },
    ]
}
