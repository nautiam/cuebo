//! Reads and writes the CSV and TAB tables that cues move through when they are imported or
//! exported. Pure: no knowledge of cues, only of text, delimiters and files.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MAX_TABLE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TABLE_ROWS: usize = 50_000;

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
const SNIFF_LINES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delimiter {
    Comma,
    Semicolon,
    Tab,
}

impl Delimiter {
    fn byte(self) -> u8 {
        match self {
            Delimiter::Comma => b',',
            Delimiter::Semicolon => b';',
            Delimiter::Tab => b'\t',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub delimiter: Delimiter,
    pub rows: Vec<Vec<String>>,
    /// True when the file was neither UTF-8 nor UTF-16 and was read as Latin-1, so accented
    /// letters may be wrong. A table sent for writing does not need it.
    #[serde(default, rename = "legacyEncoding")]
    pub legacy_encoding: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExchangeError {
    Io(String),
    TooLarge,
    NotText,
    Exists,
}

impl fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExchangeError::Io(reason) => f.write_str(reason),
            ExchangeError::TooLarge => f.write_str("the table is too large"),
            ExchangeError::NotText => f.write_str("the file is not text"),
            ExchangeError::Exists => f.write_str("a file with this name already exists"),
        }
    }
}

impl std::error::Error for ExchangeError {}

fn io_error(error: impl ToString) -> ExchangeError {
    ExchangeError::Io(error.to_string())
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, ExchangeError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(ExchangeError::NotText);
    }
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|pair| unit([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).map_err(|_| ExchangeError::NotText)
}

/// Text from the bytes of a file: UTF-8 or UTF-16 with a byte-order mark, UTF-8 without one,
/// and otherwise Latin-1, which maps every byte to a character. The flag says it was Latin-1.
pub fn decode_text(bytes: &[u8]) -> Result<(String, bool), ExchangeError> {
    let mut legacy = false;
    let text = if let Some(rest) = bytes.strip_prefix(&UTF8_BOM) {
        String::from_utf8(rest.to_vec()).map_err(|_| ExchangeError::NotText)?
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        utf16(rest, u16::from_le_bytes)?
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        utf16(rest, u16::from_be_bytes)?
    } else {
        match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => {
                legacy = true;
                bytes.iter().map(|&byte| char::from(byte)).collect()
            }
        }
    };
    if text.contains('\0') {
        return Err(ExchangeError::NotText);
    }
    Ok((text, legacy))
}

/// The delimiter that most of the first lines have, counting only outside quotes. A title line, a
/// short line or a note does not rule it out. Where two are on as many lines, the one with more
/// on its thinnest line wins, then Tab, then Semicolon, then Comma; with none the answer is Comma.
pub fn sniff_delimiter(text: &str) -> Delimiter {
    const ORDER: [Delimiter; 3] = [Delimiter::Tab, Delimiter::Semicolon, Delimiter::Comma];
    let mut lines: Vec<[usize; 3]> = Vec::new();
    let mut counts = [0usize; 3];
    let mut empty = true;
    let mut quoted = false;
    for ch in text.chars() {
        if !quoted && ch == '\n' {
            if !empty {
                lines.push(counts);
            }
            counts = [0; 3];
            empty = true;
            if lines.len() == SNIFF_LINES {
                break;
            }
            continue;
        }
        if ch == '\r' {
            continue;
        }
        empty = false;
        match ch {
            '"' => quoted = !quoted,
            '\t' if !quoted => counts[0] += 1,
            ';' if !quoted => counts[1] += 1,
            ',' if !quoted => counts[2] += 1,
            _ => {}
        }
    }
    if !empty && lines.len() < SNIFF_LINES {
        lines.push(counts);
    }

    // (lines that have it, the fewest it has on one of them): the larger pair wins, and an
    // equal one leaves the earlier delimiter in place.
    let mut best = (Delimiter::Comma, (0usize, 0usize));
    for (index, delimiter) in ORDER.into_iter().enumerate() {
        let on: Vec<usize> = lines
            .iter()
            .map(|line| line[index])
            .filter(|&count| count > 0)
            .collect();
        let score = (on.len(), on.iter().copied().min().unwrap_or(0));
        if score > best.1 {
            best = (delimiter, score);
        }
    }
    best.0
}

pub fn read_table(path: &Path) -> Result<Table, ExchangeError> {
    // Looked at before opening: opening a pipe or a device could wait for ever.
    let metadata = fs::metadata(path).map_err(io_error)?;
    if !metadata.is_file() {
        return Err(ExchangeError::Io(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    if metadata.len() > MAX_TABLE_BYTES {
        return Err(ExchangeError::TooLarge);
    }
    // The file may have grown since: never take more than the limit and one byte.
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_TABLE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_TABLE_BYTES {
        return Err(ExchangeError::TooLarge);
    }

    let (text, legacy_encoding) = decode_text(&bytes)?;
    let delimiter = sniff_delimiter(&text);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter.byte())
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(io_error)?;
        if record.iter().all(str::is_empty) {
            continue;
        }
        if rows.len() == MAX_TABLE_ROWS {
            return Err(ExchangeError::TooLarge);
        }
        rows.push(record.iter().map(str::to_string).collect());
    }
    Ok(Table {
        delimiter,
        rows,
        legacy_encoding,
    })
}

fn comma_text(rows: &[Vec<String>]) -> Result<Vec<u8>, ExchangeError> {
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .flexible(true)
        .from_writer(Vec::new());
    for row in rows {
        writer.write_record(row).map_err(io_error)?;
    }
    writer.into_inner().map_err(io_error)
}

fn tab_text(rows: &[Vec<String>]) -> Vec<u8> {
    let mut text = String::new();
    for row in rows {
        let cells: Vec<String> = row.iter().map(|cell| tab_cell(cell)).collect();
        text.push_str(&cells.join("\t"));
        text.push('\n');
    }
    text.into_bytes()
}

// A line break of any kind, CR LF included, becomes one space. A cell with a quote is wrapped
// in quotes with each quote doubled, because the reader takes a quote as the start of one.
fn tab_cell(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut chars = cell.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            '\t' | '\n' => out.push(' '),
            other => out.push(other),
        }
    }
    if out.contains('"') {
        format!("\"{}\"", out.replace('"', "\"\""))
    } else {
        out
    }
}

// Temp files are created private (0600); an exported table should be as readable as any document.
#[cfg(unix)]
fn keep_mode(temp: &Path, target: &Path) -> Result<(), ExchangeError> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = match fs::metadata(target) {
        Ok(metadata) if metadata.is_file() => metadata.permissions(),
        _ => fs::Permissions::from_mode(0o644),
    };
    fs::set_permissions(temp, permissions).map_err(io_error)
}

#[cfg(not(unix))]
fn keep_mode(_temp: &Path, _target: &Path) -> Result<(), ExchangeError> {
    Ok(())
}

/// Writes the table as CSV (comma, CRLF) or TAB (LF). With `create_new` a file already at
/// `path` is left alone and the call fails with `Exists`.
pub fn write_table(
    path: &Path,
    table: &Table,
    bom: bool,
    create_new: bool,
) -> Result<(), ExchangeError> {
    let body = match table.delimiter {
        Delimiter::Semicolon => return Err(ExchangeError::Io("semicolon is not written".into())),
        Delimiter::Comma => comma_text(&table.rows)?,
        Delimiter::Tab => tab_text(&table.rows),
    };

    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    // Written beside the target and renamed, so a failed write never damages an old file.
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(io_error)?;
    if bom {
        temp.write_all(&UTF8_BOM).map_err(io_error)?;
    }
    temp.write_all(&body).map_err(io_error)?;
    temp.as_file().sync_all().map_err(io_error)?;
    keep_mode(temp.path(), path)?;
    if create_new {
        temp.persist_noclobber(path).map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                ExchangeError::Exists
            } else {
                io_error(error.error)
            }
        })?;
    } else {
        temp.persist(path).map_err(|error| io_error(error.error))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_bom_is_dropped_and_the_rest_must_be_utf8() {
        assert_eq!(
            decode_text(b"\xEF\xBB\xBFabc").unwrap(),
            ("abc".into(), false)
        );
        assert_eq!(
            decode_text(b"\xEF\xBB\xBFab\xE9"),
            Err(ExchangeError::NotText)
        );
    }

    #[test]
    fn utf16_in_both_byte_orders() {
        assert_eq!(
            decode_text(b"\xFF\xFEa\0\xE9\0").unwrap(),
            ("aé".into(), false)
        );
        assert_eq!(
            decode_text(b"\xFE\xFF\0a\0\xE9").unwrap(),
            ("aé".into(), false)
        );
        assert_eq!(decode_text(b"\xFF\xFEa\0\xE9"), Err(ExchangeError::NotText));
        assert_eq!(
            decode_text(b"\xFF\xFE\x00\xD8"),
            Err(ExchangeError::NotText)
        );
    }

    #[test]
    fn utf16_with_a_nul_character_is_not_text() {
        assert_eq!(
            decode_text(b"\xFF\xFEa\0\0\0b\0"),
            Err(ExchangeError::NotText)
        );
    }

    #[test]
    fn a_nul_byte_outside_utf16_is_not_text() {
        assert_eq!(decode_text(b"ab\0cd"), Err(ExchangeError::NotText));
        assert_eq!(decode_text(b"ab\0\xE9"), Err(ExchangeError::NotText));
        assert_eq!(decode_text(b"").unwrap(), (String::new(), false));
    }

    #[test]
    fn only_bytes_that_are_not_utf8_fall_back_to_latin1_and_say_so() {
        assert_eq!(decode_text(b"caf\xE9").unwrap(), ("café".into(), true));
        assert_eq!(decode_text(b"plain").unwrap(), ("plain".into(), false));
        assert_eq!(
            decode_text("café".as_bytes()).unwrap(),
            ("café".into(), false)
        );
    }

    #[test]
    fn a_semicolon_table_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let table = Table {
            delimiter: Delimiter::Semicolon,
            rows: vec![vec!["a".into()]],
            legacy_encoding: false,
        };
        let path = dir.path().join("out.csv");
        assert_eq!(
            write_table(&path, &table, false, false),
            Err(ExchangeError::Io("semicolon is not written".into()))
        );
        assert!(!path.exists());
    }

    #[test]
    fn quotes_hide_a_newline_from_the_sniffer() {
        assert_eq!(sniff_delimiter("a,\"x;y\nz;w\",b\n1,2,3"), Delimiter::Comma);
    }

    #[test]
    fn errors_have_messages() {
        assert_eq!(
            ExchangeError::Exists.to_string(),
            "a file with this name already exists"
        );
        assert_eq!(ExchangeError::Io("gone".into()).to_string(), "gone");
    }
}
