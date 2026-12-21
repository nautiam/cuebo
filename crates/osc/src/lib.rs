//! OSC 1.0 messages: writing one into a packet, and reading packets that come from the network.
//!
//! This crate is pure: it performs no I/O and has no dependencies. Packets from the network are
//! not trusted, so reading is bounded by the limits below, whatever length a packet claims.

mod decode;
mod encode;
mod slip;
mod syntax;

pub use decode::{decode, DecodeError};
pub use encode::{encode, EncodeError};
pub use slip::{slip_encode, SlipDecoder};
pub use syntax::{parse_cell, CellError, CellErrorKind, MAX_CELL_CHARS};

/// The longest packet, written or read.
pub const MAX_PACKET: usize = 1024;
pub const MAX_ARGS: usize = 16;
/// Bytes of text, without the end byte, for a string argument.
pub const MAX_STRING: usize = 256;
pub const MAX_ADDRESS: usize = 256;
/// A bundle in a bundle in a bundle in a bundle is the deepest read.
pub const MAX_BUNDLE_DEPTH: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Int(i32),
    Float(f32),
    Str(String),
    True,
    False,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// Starts with `/`.
    pub address: String,
    pub args: Vec<Arg>,
}
