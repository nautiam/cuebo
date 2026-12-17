use crate::{Arg, Message, MAX_ADDRESS, MAX_ARGS, MAX_BUNDLE_DEPTH, MAX_PACKET, MAX_STRING};

const BUNDLE: &[u8; 8] = b"#bundle\0";
/// The bundle's tag and its time tag, which is not used: a message is acted on at once.
const BUNDLE_HEADER: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    PacketTooLong,
    /// The packet ends before what it says it holds.
    Truncated,
    BadAddress,
    AddressTooLong,
    BadTypeTag,
    TooManyArgs,
    /// A type this crate does not read; the whole packet is dropped rather than guessed at.
    UnknownType(u8),
    StringTooLong,
    /// Not UTF-8.
    BadString,
    /// A string's padding holds something other than zero.
    BadPadding,
    TrailingBytes,
    BundleTooDeep,
    /// Not positive, not a multiple of four, or longer than what is left.
    BadElementSize,
}

/// The messages in a packet, in order; a bundle is flattened and its time tags are ignored.
/// Nothing is allocated for a length the packet merely claims.
pub fn decode(packet: &[u8]) -> Result<Vec<Message>, DecodeError> {
    if packet.is_empty() {
        return Err(DecodeError::Truncated);
    }
    if packet.len() > MAX_PACKET {
        return Err(DecodeError::PacketTooLong);
    }
    let mut out = Vec::new();
    packet_into(packet, 0, &mut out)?;
    Ok(out)
}

fn packet_into(data: &[u8], depth: usize, out: &mut Vec<Message>) -> Result<(), DecodeError> {
    if data.starts_with(BUNDLE) {
        bundle_into(data, depth + 1, out)
    } else {
        out.push(message(data)?);
        Ok(())
    }
}

fn bundle_into(data: &[u8], depth: usize, out: &mut Vec<Message>) -> Result<(), DecodeError> {
    if depth > MAX_BUNDLE_DEPTH {
        return Err(DecodeError::BundleTooDeep);
    }
    if data.len() < BUNDLE_HEADER {
        return Err(DecodeError::Truncated);
    }
    let mut at = BUNDLE_HEADER;
    while at < data.len() {
        let size = i32::from_be_bytes(take4(data, at)?);
        at += 4;
        // Checked against what is left before anything is cut.
        if size <= 0 || size & 3 != 0 || size as usize > data.len() - at {
            return Err(DecodeError::BadElementSize);
        }
        let size = size as usize;
        packet_into(&data[at..at + size], depth, out)?;
        at += size;
    }
    Ok(())
}

fn take4(data: &[u8], at: usize) -> Result<[u8; 4], DecodeError> {
    data.get(at..at + 4)
        .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
        .ok_or(DecodeError::Truncated)
}

/// Where a string of `len` bytes at `start` ends, with its zero byte and padding, after checking
/// that all of it is there and that the padding is zero.
fn after_string(data: &[u8], start: usize, len: usize) -> Result<usize, DecodeError> {
    let end = start + ((len + 4) & !3);
    if end > data.len() {
        return Err(DecodeError::Truncated);
    }
    if data[start + len + 1..end].iter().any(|&byte| byte != 0) {
        return Err(DecodeError::BadPadding);
    }
    Ok(end)
}

fn string(data: &[u8], at: usize) -> Result<(String, usize), DecodeError> {
    let window = &data[at..data.len().min(at + MAX_STRING + 1)];
    let Some(len) = window.iter().position(|&byte| byte == 0) else {
        // Either the packet ended, or the string is longer than any that is read.
        return Err(if at + window.len() == data.len() {
            DecodeError::Truncated
        } else {
            DecodeError::StringTooLong
        });
    };
    let text = std::str::from_utf8(&window[..len])
        .map_err(|_| DecodeError::BadString)?
        .to_owned();
    Ok((text, after_string(data, at, len)?))
}

fn message(data: &[u8]) -> Result<Message, DecodeError> {
    if data.first() != Some(&b'/') {
        return Err(DecodeError::BadAddress);
    }
    let window = &data[..data.len().min(MAX_ADDRESS + 1)];
    let Some(end) = window.iter().position(|&byte| byte == 0) else {
        return Err(if data.len() <= MAX_ADDRESS {
            DecodeError::Truncated
        } else {
            DecodeError::AddressTooLong
        });
    };
    let address = std::str::from_utf8(&data[..end])
        .map_err(|_| DecodeError::BadString)?
        .to_owned();
    let mut at = after_string(data, 0, end)?;
    // Old senders leave the type tag string out when there is nothing to say.
    if at == data.len() {
        return Ok(Message {
            address,
            args: Vec::new(),
        });
    }
    if data[at] != b',' {
        return Err(DecodeError::BadTypeTag);
    }
    // The comma, 16 tags and their zero byte.
    let window = &data[at..data.len().min(at + MAX_ARGS + 2)];
    let Some(tag_len) = window.iter().position(|&byte| byte == 0) else {
        return Err(if at + window.len() == data.len() {
            DecodeError::Truncated
        } else {
            DecodeError::TooManyArgs
        });
    };
    let tags = &data[at + 1..at + tag_len];
    let after_tags = after_string(data, at, tag_len)?;
    at = after_tags;
    let mut args = Vec::with_capacity(tags.len());
    for &tag in tags {
        match tag {
            b'i' => {
                args.push(Arg::Int(i32::from_be_bytes(take4(data, at)?)));
                at += 4;
            }
            b'f' => {
                args.push(Arg::Float(f32::from_be_bytes(take4(data, at)?)));
                at += 4;
            }
            b's' => {
                let (text, next) = string(data, at)?;
                args.push(Arg::Str(text));
                at = next;
            }
            b'T' => args.push(Arg::True),
            b'F' => args.push(Arg::False),
            other => return Err(DecodeError::UnknownType(other)),
        }
    }
    if at != data.len() {
        return Err(DecodeError::TrailingBytes);
    }
    Ok(Message { address, args })
}
