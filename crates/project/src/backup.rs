use std::fs;
use std::path::{Path, PathBuf};

use crate::io::save_compact;
use crate::names::{safe_file_stem, MAX_NAME_CHARS};
use crate::{Project, ProjectError};

const EXTENSION: &str = "cuebo";
const STAMP_LEN: usize = 19;

/// `YYYY-MM-DD HH.MM.SS`, each field in its range. A day that does not exist is accepted.
fn is_stamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != STAMP_LEN {
        return false;
    }
    let field = |from: usize, to: usize| -> Option<u32> {
        let digits = &bytes[from..to];
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| digits.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
    };
    let marks = [(4, b'-'), (7, b'-'), (10, b' '), (13, b'.'), (16, b'.')];
    marks.iter().all(|&(at, mark)| bytes[at] == mark)
        && field(0, 4).is_some()
        && matches!(field(5, 7), Some(1..=12))
        && matches!(field(8, 10), Some(1..=31))
        && matches!(field(11, 13), Some(0..=23))
        && matches!(field(14, 16), Some(0..=59))
        && matches!(field(17, 19), Some(0..=59))
}

/// The project name in a backup's file name without extension: `Tour` for
/// `Tour 2026-12-15 21.30.05`.
pub fn backup_origin(file_stem: &str) -> Option<&str> {
    let split = file_stem.len().checked_sub(STAMP_LEN + 1)?;
    let stamp = file_stem.get(split..)?.strip_prefix(' ')?;
    let origin = file_stem.get(..split)?;
    (is_stamp(stamp) && !origin.is_empty()).then(|| without_path_digits(origin))
}

const PATH_DIGITS: usize = 8;
const NAME_CHARS: usize = MAX_NAME_CHARS - PATH_DIGITS - 1;

/// FNV-1a 64: fixed, unlike the standard library's hasher, so a project keeps its backup name.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The name a project's backups go by: `name`, cut to leave room, and 8 hex digits of `path`,
/// so that projects of one file name in two folders do not delete each other's backups.
pub fn backup_name(name: &str, path: &str) -> String {
    let cut: String = name.chars().take(NAME_CHARS).collect();
    let cut = cut.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    format!("{cut} {:08x}", fnv1a(path.as_bytes()) as u32)
}

fn without_path_digits(origin: &str) -> &str {
    let Some(split) = origin.len().checked_sub(PATH_DIGITS + 1) else {
        return origin;
    };
    let digits = origin.get(split + 1..).unwrap_or_default();
    let named = origin.get(..split).unwrap_or_default();
    let hex = digits.len() == PATH_DIGITS
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if hex && !named.is_empty() && origin.as_bytes()[split] == b' ' {
        named
    } else {
        origin
    }
}

/// A backup is a file directly in `dir` that is named like one.
pub fn is_backup(dir: &Path, file: &Path) -> bool {
    let named_like_one = file.extension().is_some_and(|ext| ext == EXTENSION)
        && file
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(backup_origin)
            .is_some();
    if !named_like_one {
        return false;
    }
    let parent = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    match (fs::canonicalize(dir), fs::canonicalize(parent)) {
        (Ok(dir), Ok(parent)) => dir == parent,
        _ => dir == parent,
    }
}

/// Writes `<dir>/<name> <stamp>.cuebo`, then deletes the oldest backups of that same name
/// beyond `keep` (at least one). The file just written is always kept. Nothing else in `dir`
/// is touched.
pub fn write_backup(
    dir: &Path,
    name: &str,
    stamp: &str,
    project: &Project,
    keep: usize,
) -> Result<PathBuf, ProjectError> {
    let name = safe_file_stem(name)?;
    if !is_stamp(stamp) {
        return Err(ProjectError::InvalidName);
    }
    fs::create_dir_all(dir).map_err(|error| ProjectError::Io(error.to_string()))?;
    let written = dir.join(format!("{name} {stamp}.{EXTENSION}"));
    save_compact(&written, project)?;

    let mut older: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let path = entry.path();
            if path == written {
                return None;
            }
            let file_name = path.file_name()?.to_str()?;
            let stem = file_name.strip_suffix(&format!(".{EXTENSION}"))?;
            let stamp = stem.strip_prefix(name.as_str())?.strip_prefix(' ')?;
            let stamp = is_stamp(stamp).then(|| stamp.to_string())?;
            Some((stamp, path))
        })
        .collect();
    older.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in older.into_iter().skip(keep.max(1) - 1) {
        let _ = fs::remove_file(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Project {
        Project::default()
    }

    #[test]
    fn a_backup_with_an_older_stamp_than_the_rest_is_not_deleted_at_once() {
        let dir = tempfile::tempdir().unwrap();
        for stamp in ["2026-12-15 21.30.05", "2026-12-15 21.30.06"] {
            write_backup(dir.path(), "Tour", stamp, &empty(), 5).unwrap();
        }
        // The clock went back: the new file is older than both, and `keep` is 1.
        let written = write_backup(dir.path(), "Tour", "2026-12-15 20.00.00", &empty(), 1).unwrap();
        assert!(written.is_file());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn the_stamp_fields_are_checked_one_by_one() {
        assert!(is_stamp("2026-12-15 21.30.05"));
        assert!(!is_stamp("2026-12-15 21.30.05 "));
        assert!(!is_stamp("2026-1-15 21.30.05x"));
        assert!(!is_stamp("2026-12-15  1.30.05"));
    }
}
