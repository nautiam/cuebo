//! Errors of the page, written to the log so that a report can carry them.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub(super) const LINE_BYTES: usize = 2048;
/// Read of each of the page's texts; far past the cut, so a path is never split before it.
const INPUT_BYTES: usize = 64 * 1024;
const FRAMES: usize = 3;
const PER_MINUTE: usize = 20;
const MINUTE: Duration = Duration::from_secs(60);

static LIMIT: Mutex<Option<Limit>> = Mutex::new(None);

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
    let (message, stack) = (head(message), stack.map(head));
    let mut body = message.to_string();
    // V8 starts the stack with the message; WebKit does not.
    let frames = stack.map(|stack| stack.strip_prefix(message).unwrap_or(stack));
    for frame in frames
        .into_iter()
        .flat_map(str::lines)
        .filter_map(frame)
        .take(FRAMES)
    {
        body.push_str(" | ");
        body.push_str(&frame);
    }
    let mut body: String = body
        .chars()
        .map(|c| {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    if let Some(home) = home {
        body = without_home(&body, home);
    }
    body = without_folders(&body);
    if let Some(home) = home {
        body = without_user(&body, home);
    }
    let text = match lost {
        0 => format!("Cuebo page error: {body}"),
        n => format!("Cuebo page error ({n} more not logged): {body}"),
    };
    capped(text)
}

fn head(text: &str) -> &str {
    let mut end = text.len().min(INPUT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn frame(line: &str) -> Option<String> {
    let line = line.trim();
    let v8 = line.strip_prefix("at ");
    if v8.is_none() && !line.contains('@') && line.contains(char::is_whitespace) {
        return None;
    }
    // The first split, not the last: a folder may hold " (" or "@", a name does not.
    let (name, place) = match v8 {
        Some(v8) => v8
            .strip_suffix(')')
            .and_then(|open| open.split_once(" ("))
            .unwrap_or(("", v8)),
        None => line.split_once('@').unwrap_or(("", line)),
    };
    let (rest, column) = place.rsplit_once(':')?;
    let (url, row) = rest.rsplit_once(':')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(row) || !digits(column) {
        return None;
    }
    let url = url.split(['?', '#']).next().unwrap_or(url);
    let file = url
        .rsplit(['/', '\\'])
        .next()
        .filter(|file| !file.is_empty())?;
    Some(match name.trim() {
        "" => format!("{file}:{row}:{column}"),
        name => format!("{name} ({file}:{row}:{column})"),
    })
}

fn home_text(home: &Path) -> String {
    home.to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string()
}

// As the OS gives it, with forward slashes as in a URL, and percent-encoded as in a file URL.
fn without_home(text: &str, home: &Path) -> String {
    let given = home_text(home);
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

// The name may come in a form no path match catches: encoded, in words, after a symlink.
fn without_user(text: &str, home: &Path) -> String {
    let given = home_text(home);
    let user = given.rsplit(['/', '\\']).next().unwrap_or_default();
    if user.len() < 3 {
        return text.to_string();
    }
    replace_ignoring_ascii_case(text, user, "~")
}

/// Every path, whoever's it is, loses its folders; a file name stays, for the report to be read.
fn without_folders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut from, mut at) = (0, 0);
    while at < text.len() {
        if starts_path(text, at) {
            let end = path_end(text, at);
            if let Some(separator) = text[at..end].rfind(['/', '\\']) {
                out.push_str(&text[from..at]);
                out.push('…');
                if let Some(file) = file_and_after(&text[at + separator + 1..end]) {
                    out.push('/');
                    out.push_str(file);
                }
                (from, at) = (end, end);
                continue;
            }
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[from..]);
    out
}

fn starts_path(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back();
    let after_gap = before.is_none_or(|c| !c.is_alphanumeric() && !"._-/\\".contains(c));
    let rest = &text[at..];
    if !after_gap || (before == Some('+') && rest.starts_with("/-")) {
        return false;
    }
    let separator = |byte: &u8| *byte == b'/' || *byte == b'\\';
    match rest.as_bytes() {
        [b'~', next, ..] => separator(next),
        [b'\\', b'\\', next, ..] => !next.is_ascii_whitespace(),
        [b'/', next, ..] => !next.is_ascii_whitespace(),
        [drive, b':', next, ..] if drive.is_ascii_alphabetic() && separator(next) => true,
        [first, ..] if first.is_ascii_alphabetic() => {
            let scheme = rest
                .bytes()
                .take_while(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(byte))
                .count();
            rest[scheme..].starts_with("://")
        }
        _ => false,
    }
}

// Folder names hold spaces, brackets and quotes: a path ends only with its clause.
fn path_end(text: &str, at: usize) -> usize {
    let mut chars = text[at..].char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        let spaced = chars.peek().is_some_and(|&(_, next)| next.is_whitespace());
        if c == '|' || (c == ':' && spaced) {
            return at + index;
        }
    }
    text.len()
}

// A folder's name may hold a dot too: only these are taken for a file.
const FILE_TYPES: &[&str] = &[
    "cuebo", "wav", "wave", "aif", "aiff", "flac", "mp3", "m4a", "aac", "ogg", "oga", "opus",
    "mp4", "m4v", "mov", "webm", "mkv", "pcm", "json", "csv", "tsv", "txt", "log", "js", "mjs",
    "css", "html", "png", "jpg", "jpeg", "svg",
];

/// From the first word that is a file name to the end; the words before it may name a folder.
fn file_and_after(segment: &str) -> Option<&str> {
    let mut offset = 0;
    for word in segment.split_inclusive(char::is_whitespace) {
        let bare = word
            .trim_end()
            .trim_end_matches(['.', ',', ';', '!', '?', ')', ']', '}', '>', '"', '\'', '`']);
        let typed = bare.rsplit_once('.').is_some_and(|(stem, kind)| {
            !stem.is_empty()
                && FILE_TYPES
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(kind))
        });
        if typed {
            return Some(&segment[offset..]);
        }
        offset += word.len();
    }
    None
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

// A minute at a time from its first line, so a page in a loop of errors writes 20 a minute.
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
    fn a_frame_keeps_its_name_and_the_file_name_only() {
        for (line, kept) in [
            (
                "at render (http://tauri.localhost/assets/index-Ab12.js:12:34)",
                Some("render (index-Ab12.js:12:34)"),
            ),
            ("at http://x/a.js:1:2", Some("a.js:1:2")),
            (
                "at async load (http://x/a.js?v=3:5:6)",
                Some("async load (a.js:5:6)"),
            ),
            (
                "at new Foo (http://x/a.js#/route:7:8)",
                Some("new Foo (a.js:7:8)"),
            ),
            ("at f (/home/a@b/x.js:1:2)", Some("f (x.js:1:2)")),
            ("at /home/a@b/x.js:1:2", Some("x.js:1:2")),
            (
                "at f (/Volumes/Show (2027)/app.js:1:2)",
                Some("f (app.js:1:2)"),
            ),
            (
                "render@tauri://localhost/x.js:1:2",
                Some("render (x.js:1:2)"),
            ),
            ("@tauri://localhost/assets/x.js:3:4", Some("x.js:3:4")),
            ("f@/Users/a@b/x.js:1:2", Some("f (x.js:1:2)")),
            ("at Array.map (<anonymous>)", None),
            ("at async Promise.all (index 0)", None),
            ("[native code]", None),
            ("TypeError: x is undefined", None),
        ] {
            assert_eq!(frame(line).as_deref(), kept, "{line}");
        }
        let eval = frame("at eval (eval at f (http://x/a.js:1:2), <anonymous>:1:1)").unwrap();
        assert!(!eval.contains("http") && !eval.contains("x/"), "{eval}");
    }

    #[test]
    fn the_users_folder_is_never_written() {
        let stack = "Error: gone\n    at load (file:///home/ana/shows/app.js:3:4)";
        assert_eq!(
            line(
                "could not read /home/ana/shows/Tour 2027.cuebo",
                Some(stack),
                Some("/home/ana"),
            ),
            "Cuebo page error: could not read …/2027.cuebo | load (app.js:3:4)"
        );
        // Windows: as given, with forward slashes in URLs, with %20, in another case.
        let windows = Some(r"C:\Users\Ana Lê");
        for message in [
            r"could not read C:\Users\Ana Lê\show.cuebo",
            "could not read C:/Users/Ana Lê/show.cuebo",
            "could not read file:///C:/Users/Ana%20L%C3%AA/show.cuebo",
            "could not read c:/users/ana lê/show.cuebo",
        ] {
            assert_eq!(
                line(message, None, windows),
                "Cuebo page error: could not read …/show.cuebo",
                "{message}"
            );
        }
        // The name alone, wherever it is, even inside a word or an encoded URL.
        assert_eq!(
            line(
                "user ana: no access to %2Fhome%2Fana",
                None,
                Some("/home/ana")
            ),
            "Cuebo page error: user ~: no access to %2Fhome%2F~"
        );
        // A home too short to be a name is left alone, not every slash or drive replaced.
        assert_eq!(line("a/b", None, Some("/")), "Cuebo page error: a/b");
        assert_eq!(
            line("disk C: is full", None, Some(r"C:\")),
            "Cuebo page error: disk C: is full"
        );
        // Not the words of the line itself, whatever the name.
        assert_eq!(line("x", None, Some("/home/page")), "Cuebo page error: x");
    }

    #[test]
    fn folders_are_left_out_wherever_they_are_and_whoever_owns_them() {
        for (message, told) in [
            (
                "could not open /Volumes/Acme Tour/Ana/show.cuebo",
                "could not open …/show.cuebo",
            ),
            (
                r"D:\Clients\Ana\x.cuebo: access denied",
                "…/x.cuebo: access denied",
            ),
            (r"open \\NAS\ana\x.cuebo", "open …/x.cuebo"),
            (
                "read /home/ana/a.cuebo because the disk is gone",
                "read …/a.cuebo because the disk is gone",
            ),
            ("(/run/media/ana/USB/a.wav)", "(…/a.wav)"),
            ("see http://tauri.localhost/assets/x.js", "see …/x.js"),
            // A folder's own name is a name: none of it is kept.
            ("no folder /Volumes/Ana", "no folder …"),
            ("no folder /Volumes/Ana is gone. Try again", "no folder …"),
            ("no folder /Volumes/ana.backup2027x", "no folder …"),
            // A dot does not make a file: only a kind of file Cuebo knows.
            ("open /Volumes/Ana.Lee", "open …"),
            ("/Volumes/Ana.Lee is gone", "…"),
            ("/Volumes/Acme v1.2 Tour", "…"),
            ("/Volumes/Ana is gone x.WAV.", "…/x.WAV."),
            // Brackets in a folder's name do not end the path.
            ("open /Volumes/Show (2027)/Ana/x.cuebo", "open …/x.cuebo"),
            ("/Users/Bob [old]/Ana/x", "…"),
            ("x;/Volumes/Ana/a.wav", "x;…/a.wav"),
            ("{/Users/Ana/a}", "{…"),
            ("open /Volumes/Show (2027) Ana/x.cuebo", "open …/x.cuebo"),
            ("/Users/Ana's Mac/x.wav", "…/x.wav"),
            (
                "\"/Volumes/Ana/x.wav\" is gone, retry",
                "\"…/x.wav\" is gone, retry",
            ),
            ("gain +/- 3 dB later", "gain +/- 3 dB later"),
            ("x+/Volumes/Ana/a.wav", "x+…/a.wav"),
            (
                "could not open /home/ana/x.cuebo: try a/b",
                "could not open …/x.cuebo: try a/b",
            ),
            (
                "half 1/2, and/or a / b, ../up/x",
                "half 1/2, and/or a / b, ../up/x",
            ),
        ] {
            assert_eq!(
                line(message, None, None),
                format!("Cuebo page error: {told}")
            );
        }
    }

    #[test]
    fn a_huge_text_is_read_only_so_far() {
        let huge = "é".repeat(INPUT_BYTES);
        let read = head(&huge);
        assert!(read.len() <= INPUT_BYTES && read.len() > INPUT_BYTES - 2);
        assert_eq!(head("short"), "short");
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
