use crate::ProjectError;

pub(crate) const MAX_NAME_CHARS: usize = 80;
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

fn is_windows_device(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_bytes(),
        b"CON"
            | b"PRN"
            | b"AUX"
            | b"NUL"
            | [b'C', b'O', b'M', b'1'..=b'9']
            | [b'L', b'P', b'T', b'1'..=b'9']
    )
}

/// `name` as typed, when it can be a file name on every system Cuebo runs on; never repaired.
pub fn safe_file_stem(name: &str) -> Result<String, ProjectError> {
    let edge = |c: char| c.is_whitespace() || c == '.';
    let bad = name.trim().is_empty()
        || name.starts_with(edge)
        || name.ends_with(edge)
        || name
            .chars()
            .any(|c| FORBIDDEN.contains(&c) || c.is_control())
        || name.chars().count() > MAX_NAME_CHARS
        // Windows treats `CON.txt` like `CON`.
        || is_windows_device(name.split('.').next().unwrap_or(name));
    if bad {
        Err(ProjectError::InvalidName)
    } else {
        Ok(name.to_string())
    }
}
