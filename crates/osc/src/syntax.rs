use crate::{encode, Arg, EncodeError, Message, MAX_ADDRESS, MAX_ARGS, MAX_STRING};

/// The longest cell, in characters.
pub const MAX_CELL_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellError {
    /// Where, in characters from the start of the text, not bytes.
    pub at: usize,
    pub kind: CellErrorKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellErrorKind {
    TooLong,
    Empty,
    UnclosedName,
    EmptyName,
    /// Nothing after the `[name]`.
    MissingAddress,
    BadAddress,
    AddressTooLong,
    TooManyArgs,
    UnclosedString,
    /// A backslash followed by something other than `"` or `\`.
    BadEscape,
    TextAfterString,
    /// A quote in the middle of a word.
    StrayQuote,
    StringTooLong,
    NulChar,
    /// Looks like a number and is not one: `1,5`, `12abc`, `1.2.3`.
    BadNumber,
    NumberOutOfRange,
    /// Each part fits, but the packet would not.
    PacketTooLong,
}

fn err(at: usize, kind: CellErrorKind) -> CellError {
    CellError { at, kind }
}

fn skip_space(chars: &[char], mut at: usize) -> usize {
    while chars.get(at).is_some_and(|c| c.is_whitespace()) {
        at += 1;
    }
    at
}

fn word_end(chars: &[char], mut at: usize) -> usize {
    while chars.get(at).is_some_and(|c| !c.is_whitespace()) {
        at += 1;
    }
    at
}

/// Reads the text of an OSC cell: an optional `[destination]`, an address, and arguments
/// separated by spaces. Never panics, whatever the text.
pub fn parse_cell(text: &str) -> Result<(Option<String>, Message), CellError> {
    if text.chars().nth(MAX_CELL_CHARS).is_some() {
        return Err(err(MAX_CELL_CHARS, CellErrorKind::TooLong));
    }
    let chars: Vec<char> = text.chars().collect();
    let mut at = skip_space(&chars, 0);
    if at == chars.len() {
        return Err(err(0, CellErrorKind::Empty));
    }
    let mut name = None;
    if chars[at] == '[' {
        let open = at;
        let Some(close) = chars[open + 1..].iter().position(|&c| c == ']') else {
            return Err(err(open, CellErrorKind::UnclosedName));
        };
        let close = open + 1 + close;
        let inner: String = chars[open + 1..close].iter().collect();
        let inner = inner.trim();
        if inner.is_empty() {
            return Err(err(open, CellErrorKind::EmptyName));
        }
        name = Some(inner.to_owned());
        at = skip_space(&chars, close + 1);
        if at == chars.len() {
            return Err(err(chars.len(), CellErrorKind::MissingAddress));
        }
    }
    let end = word_end(&chars, at);
    let address = address(&chars[at..end], at)?;
    let mut args = Vec::new();
    at = end;
    loop {
        at = skip_space(&chars, at);
        if at == chars.len() {
            break;
        }
        if args.len() == MAX_ARGS {
            return Err(err(at, CellErrorKind::TooManyArgs));
        }
        if chars[at] == '"' {
            let (text, next) = quoted(&chars, at)?;
            args.push(Arg::Str(text));
            at = next;
        } else {
            let end = word_end(&chars, at);
            args.push(word(&chars[at..end], at)?);
            at = end;
        }
    }
    let message = Message { address, args };
    match encode(&message, &mut Vec::new()) {
        Ok(()) => Ok((name, message)),
        Err(EncodeError::PacketTooLong) => Err(err(0, CellErrorKind::PacketTooLong)),
        // The other limits were checked above.
        Err(_) => Err(err(0, CellErrorKind::BadAddress)),
    }
}

fn address(word: &[char], start: usize) -> Result<String, CellError> {
    if word.first() != Some(&'/') {
        return Err(err(start, CellErrorKind::BadAddress));
    }
    if let Some(nul) = word.iter().position(|&c| c == '\0') {
        return Err(err(start + nul, CellErrorKind::NulChar));
    }
    let address: String = word.iter().collect();
    if address.len() > MAX_ADDRESS {
        return Err(err(start, CellErrorKind::AddressTooLong));
    }
    Ok(address)
}

/// A string in quotes from `open`, and where the text goes on after it.
fn quoted(chars: &[char], open: usize) -> Result<(String, usize), CellError> {
    let mut out = String::new();
    let mut at = open + 1;
    loop {
        let Some(&c) = chars.get(at) else {
            return Err(err(open, CellErrorKind::UnclosedString));
        };
        match c {
            '"' => {
                let next = at + 1;
                // A quote ends the string only at the end of a word.
                if chars.get(next).is_some_and(|c| !c.is_whitespace()) {
                    return Err(err(next, CellErrorKind::TextAfterString));
                }
                if out.len() > MAX_STRING {
                    return Err(err(open, CellErrorKind::StringTooLong));
                }
                return Ok((out, next));
            }
            '\\' => match chars.get(at + 1) {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                _ => return Err(err(at, CellErrorKind::BadEscape)),
            },
            '\0' => return Err(err(at, CellErrorKind::NulChar)),
            other => out.push(other),
        }
        at += if c == '\\' { 2 } else { 1 };
    }
}

fn word(token: &[char], start: usize) -> Result<Arg, CellError> {
    if let Some(nul) = token.iter().position(|&c| c == '\0') {
        return Err(err(start + nul, CellErrorKind::NulChar));
    }
    if let Some(quote) = token.iter().position(|&c| c == '"') {
        return Err(err(start + quote, CellErrorKind::StrayQuote));
    }
    let text: String = token.iter().collect();
    match text.as_str() {
        "true" => return Ok(Arg::True),
        "false" => return Ok(Arg::False),
        _ => {}
    }
    if numeric_looking(token) {
        return number(&text, start);
    }
    if text.len() > MAX_STRING {
        return Err(err(start, CellErrorKind::StringTooLong));
    }
    Ok(Arg::Str(text))
}

/// A word that starts like a number must be one: a typo in a number is not sent as a string.
fn numeric_looking(token: &[char]) -> bool {
    let rest = match token.first() {
        Some('+' | '-') => &token[1..],
        _ => token,
    };
    match rest {
        [digit, ..] if digit.is_ascii_digit() => true,
        ['.', digit, ..] if digit.is_ascii_digit() => true,
        _ => false,
    }
}

fn number(text: &str, start: usize) -> Result<Arg, CellError> {
    let body = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = match body.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (body, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || fraction.is_some_and(|part| !digits(part)) {
        return Err(err(start, CellErrorKind::BadNumber));
    }
    if fraction.is_none() {
        return text
            .parse::<i32>()
            .map(Arg::Int)
            .map_err(|_| err(start, CellErrorKind::NumberOutOfRange));
    }
    match text.parse::<f32>() {
        Ok(value) if value.is_finite() => Ok(Arg::Float(value)),
        Ok(_) => Err(err(start, CellErrorKind::NumberOutOfRange)),
        Err(_) => Err(err(start, CellErrorKind::BadNumber)),
    }
}
