//! Errors of the page, written to the log so that a report can carry them.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub(super) const LINE_BYTES: usize = 2048;
const FRAMES: usize = 3;
const PER_MINUTE: usize = 20;
const MINUTE: Duration = Duration::from_secs(60);

static LIMIT: Mutex<Option<Limit>> = Mutex::new(None);

/// The line to write, or none while the page is over its limit.
pub(super) fn told(message: &str, stack: Option<&str>, home: Option<&Path>) -> Option<String> {
    let now = Instant::now();
    let lost = LIMIT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(|| Limit::new(now))
        .admit(now)?;
    Some(page_line(message, stack, home, lost))
}

pub(super) fn page_line(
    message: &str,
    stack: Option<&str>,
    home: Option<&Path>,
    lost: usize,
) -> String {
    let mut text = match lost {
        0 => "Cuebo page error: ".to_string(),
        n => format!("Cuebo page error ({n} more not logged): "),
    };
    text.push_str(message);
    // V8 starts the stack with the message; WebKit does not.
    let frames = stack.map(|stack| stack.strip_prefix(message).unwrap_or(stack));
    for frame in frames
        .into_iter()
        .flat_map(str::lines)
        .filter_map(frame)
        .take(FRAMES)
    {
        text.push_str(" | ");
        text.push_str(&frame);
    }
    if let Some(home) = home {
        text = without_home(&text, home);
    }
    let text: String = text
        .chars()
        .map(|c| {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    capped(text)
}

/// `name (file:line:column)`, without the folders or the origin of the file.
fn frame(line: &str) -> Option<String> {
    let line = line.trim();
    let v8 = line.strip_prefix("at ");
    if v8.is_none() && !line.contains('@') && line.contains(char::is_whitespace) {
        return None;
    }
    let line = v8.unwrap_or(line);
    let (name, place) = match (line.strip_suffix(')'), line.rfind('@')) {
        (Some(open), _) if open.contains(" (") => open.rsplit_once(" (")?,
        (_, Some(at)) => (&line[..at], &line[at + 1..]),
        _ => ("", line),
    };
    let file = place.rsplit(['/', '\\']).next()?;
    let (rest, column) = file.rsplit_once(':')?;
    let (_, row) = rest.rsplit_once(':')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(row) || !digits(column) {
        return None;
    }
    Some(match name.trim() {
        "" => file.to_string(),
        name => format!("{name} ({file})"),
    })
}

// As the OS gives it, with forward slashes as in a URL, and percent-encoded as in a file URL.
fn without_home(text: &str, home: &Path) -> String {
    let given = home
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string();
    let slashed = given.replace('\\', "/");
    let encoded: String = slashed
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect();
    let mut text = text.to_string();
    for home in [given, slashed, encoded] {
        // Shorter is not a name: "/" would take every slash.
        if home.len() >= 3 {
            text = replace_ignoring_ascii_case(&text, &home, "~");
        }
    }
    text
}

fn replace_ignoring_ascii_case(text: &str, needle: &str, with: &str) -> String {
    let (lower, needle) = (text.to_ascii_lowercase(), needle.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    while let Some(found) = lower[from..].find(&needle) {
        out.push_str(&text[from..from + found]);
        out.push_str(with);
        from += found + needle.len();
    }
    out.push_str(&text[from..]);
    out
}

fn capped(mut text: String) -> String {
    if text.len() <= LINE_BYTES {
        return text;
    }
    let mut end = LINE_BYTES - '…'.len_utf8();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push('…');
    text
}

/// A minute at a time from its first line; a line told after a full minute says how many were lost.
pub(super) struct Limit {
    since: Instant,
    written: usize,
    lost: usize,
}

impl Limit {
    pub(super) fn new(now: Instant) -> Limit {
        Limit {
            since: now,
            written: 0,
            lost: 0,
        }
    }

    /// `Some(lost)` when this line is written, with the count lost since the last one.
    pub(super) fn admit(&mut self, now: Instant) -> Option<usize> {
        if now.duration_since(self.since) >= MINUTE {
            self.since = now;
            self.written = 0;
        }
        if self.written == PER_MINUTE {
            self.lost += 1;
            return None;
        }
        self.written += 1;
        Some(std::mem::take(&mut self.lost))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn line(message: &str, stack: Option<&str>, home: Option<&str>) -> String {
        page_line(message, stack, home.map(Path::new), 0)
    }

    #[test]
    fn a_page_error_is_its_message_and_its_first_frames_by_file_name() {
        let stack = "TypeError: x is undefined\n    at render (http://tauri.localhost/assets/index-Ab12.js:12:34)\n    at http://tauri.localhost/assets/vendor-9f.js:1:200\n    at commit (http://tauri.localhost/assets/vendor-9f.js:3:4)\n    at four (http://tauri.localhost/assets/vendor-9f.js:5:6)";
        assert_eq!(
            line("TypeError: x is undefined", Some(stack), None),
            "Cuebo page error: TypeError: x is undefined | render (index-Ab12.js:12:34) \
             | vendor-9f.js:1:200 | commit (vendor-9f.js:3:4)"
        );
        // WebKit, on macOS and Linux: `name@place`, and no line repeating the message.
        let webkit = "render@tauri://localhost/assets/index-Ab12.js:12:34\nglobal code@tauri://localhost/assets/index-Ab12.js:1:1";
        assert_eq!(
            line("x is undefined", Some(webkit), None),
            "Cuebo page error: x is undefined | render (index-Ab12.js:12:34) \
             | global code (index-Ab12.js:1:1)"
        );
        assert_eq!(line("no stack", None, None), "Cuebo page error: no stack");
        // The message's own line is not a frame, even when it ends like one.
        assert_eq!(
            line(
                "failed at a.js:1:2",
                Some("Error: failed at a.js:1:2\n    at f (b.js:3:4)"),
                None
            ),
            "Cuebo page error: failed at a.js:1:2 | f (b.js:3:4)"
        );
    }

    #[test]
    fn the_users_folder_is_never_written() {
        let stack = "Error: gone\n    at load (file:///home/ana/shows/app.js:3:4)";
        let told = line(
            "could not read /home/ana/shows/Tour 2027.cuebo",
            Some(stack),
            Some("/home/ana"),
        );
        assert_eq!(
            told,
            "Cuebo page error: could not read ~/shows/Tour 2027.cuebo | load (app.js:3:4)"
        );
        // Windows: as given, with forward slashes in URLs, with %20, in another case.
        let windows = Some(r"C:\Users\Ana Lê");
        for message in [
            r"could not read C:\Users\Ana Lê\show.cuebo",
            "could not read C:/Users/Ana Lê/show.cuebo",
            "could not read file:///C:/Users/Ana%20L%C3%AA/show.cuebo",
            "could not read c:/users/ana lê/show.cuebo",
        ] {
            let told = line(message, None, windows);
            assert!(!told.to_lowercase().contains("ana"), "{told}");
            assert!(told.contains('~'), "{told}");
        }
        // A home too short to be a name is left alone, not every slash replaced.
        assert_eq!(line("a/b", None, Some("/")), "Cuebo page error: a/b");
        assert_eq!(
            line("C:/show.cuebo", None, Some(r"C:\")),
            "Cuebo page error: C:/show.cuebo"
        );
    }

    #[test]
    fn a_line_is_one_line_and_at_most_2_kb() {
        assert_eq!(
            line("one\ntwo\r\nthree\tfour\u{2028}five", None, None),
            "Cuebo page error: one two  three four five"
        );
        let long = "é".repeat(5_000);
        let told = line(&long, Some(&"    at f (a.js:1:1)\n".repeat(50)), None);
        assert!(told.len() <= LINE_BYTES, "{}", told.len());
        assert!(told.ends_with('…'), "{told}");
        assert!(!told.contains('\n'));
    }

    #[test]
    fn errors_lost_to_the_limit_are_counted_on_the_next_line() {
        assert_eq!(
            page_line("again", None, None, 12),
            "Cuebo page error (12 more not logged): again"
        );
    }

    #[test]
    fn at_most_20_page_errors_a_minute_are_written() {
        let start = Instant::now();
        let mut limit = Limit::new(start);
        let written: Vec<Option<usize>> = (0..25).map(|_| limit.admit(start)).collect();
        assert_eq!(written[..20], [Some(0); 20]);
        assert_eq!(written[20..], [None; 5]);
        assert_eq!(limit.admit(start + Duration::from_secs(59)), None);
        // The next minute: the first line tells how many were lost.
        let later = start + Duration::from_secs(60);
        assert_eq!(limit.admit(later), Some(6));
        assert_eq!(limit.admit(later), Some(0));
        let written = (0..19).filter(|_| limit.admit(later).is_some()).count();
        assert_eq!(written, 18);
    }
}
