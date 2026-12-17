use crate::{Arg, Message, MAX_ADDRESS, MAX_ARGS, MAX_PACKET, MAX_STRING};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// Empty, not starting with `/`, or holding a zero byte.
    BadAddress,
    AddressTooLong,
    TooManyArgs,
    StringTooLong,
    /// A zero byte would end the string early.
    NulInString,
    PacketTooLong,
}

/// Text, then zero bytes up to a multiple of four with at least one.
fn push_padded(out: &mut Vec<u8>, text: &[u8]) {
    out.extend_from_slice(text);
    let padded = (text.len() + 4) & !3;
    out.resize(out.len() + padded - text.len(), 0);
}

fn check(message: &Message) -> Result<(), EncodeError> {
    let address = message.address.as_bytes();
    if address.first() != Some(&b'/') || address.contains(&0) {
        return Err(EncodeError::BadAddress);
    }
    if address.len() > MAX_ADDRESS {
        return Err(EncodeError::AddressTooLong);
    }
    if message.args.len() > MAX_ARGS {
        return Err(EncodeError::TooManyArgs);
    }
    for arg in &message.args {
        if let Arg::Str(text) = arg {
            if text.as_bytes().contains(&0) {
                return Err(EncodeError::NulInString);
            }
            if text.len() > MAX_STRING {
                return Err(EncodeError::StringTooLong);
            }
        }
    }
    Ok(())
}

/// Appends the packet for `message` to `out`. On an error `out` is left as it was.
pub fn encode(message: &Message, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    check(message)?;
    let start = out.len();
    push_padded(out, message.address.as_bytes());
    let mut tags = Vec::with_capacity(message.args.len() + 1);
    tags.push(b',');
    for arg in &message.args {
        tags.push(match arg {
            Arg::Int(_) => b'i',
            Arg::Float(_) => b'f',
            Arg::Str(_) => b's',
            Arg::True => b'T',
            Arg::False => b'F',
        });
    }
    push_padded(out, &tags);
    for arg in &message.args {
        match arg {
            Arg::Int(value) => out.extend_from_slice(&value.to_be_bytes()),
            Arg::Float(value) => out.extend_from_slice(&value.to_be_bytes()),
            Arg::Str(text) => push_padded(out, text.as_bytes()),
            Arg::True | Arg::False => {}
        }
    }
    if out.len() - start > MAX_PACKET {
        out.truncate(start);
        return Err(EncodeError::PacketTooLong);
    }
    Ok(())
}
