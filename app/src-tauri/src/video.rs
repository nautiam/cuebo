//! The videos the window's `<video>` may play, served by `server` on 127.0.0.1 only.
//!
//! A custom URI scheme cannot carry video: WebKitGTK hands media URLs to GStreamer, which has no
//! handler for one. A loopback server works on all three systems.

pub mod server;
pub mod window;

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::State;

use crate::commands::CommandError;

/// Lower case; the same list as `VIDEO_EXTENSIONS` in `port.ts`.
pub const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "m4v", "webm", "mov"];
const MAX_ENTRIES: usize = 512;
const MAX_TRACK_ID_BYTES: usize = 256;

#[derive(Default)]
struct Inner {
    /// Keyed by `/<encoded track id>/<slot>`, so a request is matched as sent, never decoded.
    entries: HashMap<String, PathBuf>,
    version: u64,
    /// `http://127.0.0.1:<port>` and `/<token>`, once the server listens.
    origin: Option<(String, String)>,
}

#[derive(Clone, Default)]
pub struct VideoTable(Arc<Mutex<Inner>>);

fn invalid(message: impl ToString) -> CommandError {
    CommandError::new("invalid", message)
}

pub(crate) fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            VIDEO_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("m4v") => "video/x-m4v",
        _ => "video/mp4",
    }
}

/// Everything but the unreserved characters is escaped, `/` and `%` among them.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' || byte == b'~' {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn key_of(track_id: &str, slot: &str) -> Result<String, CommandError> {
    if slot != "aux1" && slot != "aux2" {
        return Err(invalid(format!("{slot} is not a video slot")));
    }
    // A webview reads even an escaped `%2E%2E` as `..`, so such an id could never be reached.
    if track_id.len() > MAX_TRACK_ID_BYTES || track_id.bytes().all(|byte| byte == b'.') {
        return Err(invalid("the track id is empty, only dots or too long"));
    }
    Ok(format!("/{}/{slot}", encode(track_id)))
}

/// The file a slot may serve: a regular video file, the link resolved and checked as well.
fn checked_file(path: &str) -> Result<PathBuf, CommandError> {
    let given = Path::new(path);
    if !given.is_absolute() || !is_video(given) {
        return Err(invalid(format!("{path} is not a video file")));
    }
    let target = fs::canonicalize(given).map_err(|error| invalid(format!("{path}: {error}")))?;
    // Checked before opening: a FIFO named like a video would block the open.
    let regular = fs::metadata(&target).is_ok_and(|meta| meta.is_file());
    if !regular || !is_video(&target) {
        return Err(invalid(format!("{path} is not a video file")));
    }
    File::open(&target).map_err(|error| invalid(format!("{path}: {error}")))?;
    Ok(target)
}

/// What to answer: the status, the headers and, for a body, the part of the file to send.
pub(crate) struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Part>,
}

pub(crate) struct Part {
    pub file: File,
    pub first: u64,
    pub length: u64,
}

impl Reply {
    fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: None,
        }
    }
}

impl VideoTable {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn listen_at(&self, port: u16, token: &str) {
        self.lock().origin = Some((format!("http://127.0.0.1:{port}"), format!("/{token}")));
    }

    pub fn serve(&self, track_id: &str, slot: &str, path: &str) -> Result<String, CommandError> {
        let key = key_of(track_id, slot)?;
        let path = checked_file(path)?;
        let mut inner = self.lock();
        let Some((origin, prefix)) = inner.origin.clone() else {
            return Err(CommandError::new("io", "the video server is not running"));
        };
        if !inner.entries.contains_key(&key) && inner.entries.len() >= MAX_ENTRIES {
            return Err(invalid(format!("at most {MAX_ENTRIES} videos can be open")));
        }
        inner.version += 1;
        let version = inner.version;
        inner.entries.insert(key.clone(), path);
        Ok(format!("{origin}{prefix}{key}?v={version}"))
    }

    pub fn unserve(&self, track_id: &str, slot: &str) -> Result<(), CommandError> {
        let key = key_of(track_id, slot)?;
        self.lock().entries.remove(&key);
        Ok(())
    }

    /// Another project's ids may name other files.
    pub fn clear(&self) {
        self.lock().entries.clear();
    }

    /// An address `serve` gave, for a slot still served.
    pub fn is_served_url(&self, url: &str) -> bool {
        let inner = self.lock();
        let Some((origin, prefix)) = &inner.origin else {
            return false;
        };
        let path = url
            .strip_prefix(origin.as_str())
            .and_then(|rest| rest.split('?').next())
            .and_then(|path| path.strip_prefix(prefix.as_str()));
        path.is_some_and(|key| inner.entries.contains_key(key))
    }

    fn path_of(&self, url_path: &str) -> Option<PathBuf> {
        let inner = self.lock();
        let (_, prefix) = inner.origin.as_ref()?;
        let key = url_path.strip_prefix(prefix.as_str())?;
        inner.entries.get(key).cloned()
    }

    /// `url_path` is the request target without its query, as it came.
    pub(crate) fn reply(&self, head: bool, url_path: &str, range: Option<&str>) -> Reply {
        let Some(path) = self.path_of(url_path) else {
            return Reply::empty(404);
        };
        file_reply(&path, range, head).unwrap_or_else(|| Reply::empty(404))
    }
}

enum Wanted {
    Whole,
    /// First and last byte, both inside the file.
    Part(u64, u64),
    Unsatisfiable,
}

/// One `bytes=` range. A header that does not read, or asks for several ranges, is ignored, as
/// RFC 9110 allows.
fn wanted(range: Option<&str>, length: u64) -> Wanted {
    let Some(spec) = range.and_then(|range| range.trim().strip_prefix("bytes=")) else {
        return Wanted::Whole;
    };
    let Some((first, last)) = spec.trim().split_once('-') else {
        return Wanted::Whole;
    };
    let number = |text: &str| -> Option<Option<u64>> {
        let text = text.trim();
        if text.is_empty() {
            Some(None)
        } else if text.bytes().all(|byte| byte.is_ascii_digit()) {
            text.parse().ok().map(Some)
        } else {
            None
        }
    };
    let (Some(first), Some(last)) = (number(first), number(last)) else {
        return Wanted::Whole;
    };
    match (first, last) {
        (Some(first), last) => {
            if last.is_some_and(|last| last < first) {
                Wanted::Whole
            } else if first >= length {
                Wanted::Unsatisfiable
            } else {
                Wanted::Part(first, last.map_or(length - 1, |last| last.min(length - 1)))
            }
        }
        (None, Some(suffix)) if suffix > 0 && length > 0 => {
            Wanted::Part(length.saturating_sub(suffix), length - 1)
        }
        (None, Some(_)) => Wanted::Unsatisfiable,
        (None, None) => Wanted::Whole,
    }
}

/// The registered file, still itself: a path that now leads elsewhere, through a link put in
/// its place or in a folder above it, is refused.
fn open_registered(path: &Path) -> Option<File> {
    if fs::canonicalize(path).ok()? != path || !is_video(path) {
        return None;
    }
    // Checked before opening: a FIFO would block the open.
    let before = fs::symlink_metadata(path)
        .ok()
        .filter(|meta| meta.is_file())?;
    let file = File::open(path).ok()?;
    let after = file.metadata().ok().filter(|meta| meta.is_file())?;
    same_file(&before, &after).then_some(file)
}

/// A link swapped in between the check and the open would give another file.
#[cfg(unix)]
fn same_file(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    before.dev() == after.dev() && before.ino() == after.ino()
}

#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    true
}

fn file_reply(path: &Path, range: Option<&str>, head: bool) -> Option<Reply> {
    let file = open_registered(path)?;
    let length = file.metadata().ok()?.len();
    let mut headers = vec![
        ("Content-Type", content_type(path).to_string()),
        ("Accept-Ranges", "bytes".to_string()),
        ("X-Content-Type-Options", "nosniff".to_string()),
    ];
    let (status, first, size) = match wanted(range, length) {
        Wanted::Unsatisfiable => {
            headers.push(("Content-Range", format!("bytes */{length}")));
            return Some(Reply {
                status: 416,
                headers,
                body: None,
            });
        }
        Wanted::Whole => (200, 0, length),
        Wanted::Part(first, last) => {
            headers.push(("Content-Range", format!("bytes {first}-{last}/{length}")));
            (206, first, last - first + 1)
        }
    };
    headers.push(("Content-Length", size.to_string()));
    let body = (!head && size > 0).then_some(Part {
        file,
        first,
        length: size,
    });
    Some(Reply {
        status,
        headers,
        body,
    })
}

/// The policy with the video server added to `media-src`, so it names the one port in use.
pub fn allow_media_from(policy: &str, origin: &str) -> String {
    let mut found = false;
    let mut parts: Vec<String> = policy
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.split_whitespace().next() == Some("media-src") {
                found = true;
                format!("{part} {origin}")
            } else {
                part.to_string()
            }
        })
        .collect();
    if !found {
        parts.push(format!("media-src 'self' {origin}"));
    }
    parts.join("; ")
}

#[tauri::command(async)]
pub fn video_serve(
    table: State<'_, VideoTable>,
    track_id: String,
    slot: String,
    path: String,
) -> Result<String, CommandError> {
    table.serve(&track_id, &slot, &path)
}

/// When the page leaves a project without opening another: closing it, or a new one.
#[tauri::command]
pub fn video_clear(table: State<'_, VideoTable>) {
    table.clear();
}

#[tauri::command]
pub fn video_unserve(
    table: State<'_, VideoTable>,
    track_id: String,
    slot: String,
) -> Result<(), CommandError> {
    table.unserve(&track_id, &slot)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Read, Seek, SeekFrom};

    use super::*;

    pub(crate) const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    pub(crate) struct Show {
        pub dir: tempfile::TempDir,
        pub table: VideoTable,
    }

    pub(crate) struct Got {
        pub status: u16,
        pub headers: Vec<(&'static str, String)>,
        pub body: Vec<u8>,
    }

    impl Got {
        pub fn header(&self, name: &str) -> &str {
            self.headers
                .iter()
                .find(|(own, _)| own.eq_ignore_ascii_case(name))
                .map_or("", |(_, value)| value.as_str())
        }
    }

    impl Show {
        pub fn new() -> Self {
            let table = VideoTable::default();
            table.listen_at(8123, TOKEN);
            Self {
                dir: tempfile::tempdir().unwrap(),
                table,
            }
        }

        pub fn file(&self, name: &str, bytes: &[u8]) -> String {
            let path = self.dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            path.to_string_lossy().into_owned()
        }

        /// `key` is the part after the token, such as `/t/aux1`.
        fn get(&self, key: &str, range: Option<&str>) -> Got {
            self.get_raw(&format!("/{TOKEN}{key}"), range)
        }

        fn get_raw(&self, url_path: &str, range: Option<&str>) -> Got {
            let reply = self.table.reply(false, url_path, range);
            let mut body = Vec::new();
            if let Some(mut part) = reply.body {
                part.file.seek(SeekFrom::Start(part.first)).unwrap();
                part.file.take(part.length).read_to_end(&mut body).unwrap();
            }
            Got {
                status: reply.status,
                headers: reply.headers,
                body,
            }
        }
    }

    pub(crate) fn bytes(count: usize) -> Vec<u8> {
        (0..count).map(|n| (n % 251) as u8).collect()
    }

    #[test]
    fn an_unregistered_track_is_not_found() {
        let show = Show::new();
        let path = show.file("a.mp4", b"video");
        show.table.serve("track-1", "aux1", &path).unwrap();
        for key in ["/track-2/aux1", "/track-1/aux2", "/track-1/main", "/", ""] {
            assert_eq!(show.get(key, None).status, 404, "{key}");
        }
        assert_eq!(show.get("/track-1/aux1", None).status, 200);
        show.table.unserve("track-1", "aux1").unwrap();
        assert_eq!(show.get("/track-1/aux1", None).status, 404);
    }

    #[test]
    fn a_wrong_token_is_not_found() {
        let show = Show::new();
        let path = show.file("a.mp4", b"video");
        show.table.serve("t", "aux1", &path).unwrap();
        for url_path in [
            "/t/aux1".to_string(),
            format!("/{}/t/aux1", &TOKEN[1..]),
            format!("/{TOKEN}0/t/aux1"),
            format!("/{}/t/aux1", TOKEN.to_uppercase()),
            format!("//{TOKEN}/t/aux1"),
            format!("/x/{TOKEN}/t/aux1"),
        ] {
            let got = show.get_raw(&url_path, None);
            assert_eq!(got.status, 404, "{url_path}");
            assert!(got.body.is_empty(), "{url_path}");
        }
    }

    #[test]
    fn a_path_in_the_url_is_never_read() {
        let show = Show::new();
        let video = show.file("a.mp4", b"video");
        let secret = show.file("secret.mp4", b"secret");
        show.table.serve("t", "aux1", &video).unwrap();
        let dir = show.dir.path().to_string_lossy().into_owned();
        for key in [
            "/t/aux1/..%2Fsecret.mp4".to_string(),
            "/t/..%2F..%2Fsecret.mp4".to_string(),
            "/%2e%2e/%2e%2e/secret.mp4".to_string(),
            "/t/aux1/../secret.mp4".to_string(),
            format!("/{}", secret.trim_start_matches('/')),
            format!("{dir}/secret.mp4"),
            "/t%2Faux1".to_string(),
            "/T/aux1".to_string(),
        ] {
            let got = show.get(&key, None);
            assert_eq!(got.status, 404, "{key}");
            assert!(got.body.is_empty(), "{key}");
        }
        // Ids are escaped in the URL, so one cannot climb out of its own segment.
        for track_id in ["a/b", "../t", "%2e%2e", "t.1", "Mở màn"] {
            let url = show.table.serve(track_id, "aux1", &video).unwrap();
            let rest = url.split(TOKEN).nth(1).unwrap().split('?').next().unwrap();
            assert_eq!(rest.matches('/').count(), 2, "{url}");
            assert!(!rest.contains("/.") && !rest.contains("%2e"), "{url}");
            assert_eq!(show.get(rest, None).body, b"video", "{track_id}");
        }
        for track_id in ["..", ".", "...", ""] {
            let error = show.table.serve(track_id, "aux1", &video).unwrap_err();
            assert_eq!(error.code, "invalid", "{track_id}");
        }
    }

    #[test]
    fn a_range_request_gets_206_with_the_right_bytes() {
        let show = Show::new();
        let content = bytes(2000);
        let path = show.file("a.webm", &content);
        show.table.serve("t", "aux2", &path).unwrap();
        let cases: [(&str, u64, u64); 5] = [
            ("bytes=0-", 0, 1999),
            ("bytes=100-199", 100, 199),
            ("bytes=-500", 1500, 1999),
            ("bytes=1990-5000", 1990, 1999),
            ("bytes=-5000", 0, 1999),
        ];
        for (range, first, last) in cases {
            let got = show.get("/t/aux2", Some(range));
            assert_eq!(got.status, 206, "{range}");
            assert_eq!(
                got.header("Content-Range"),
                format!("bytes {first}-{last}/2000"),
                "{range}"
            );
            assert_eq!(
                got.body,
                &content[first as usize..=last as usize],
                "{range}"
            );
            assert_eq!(got.header("Content-Length"), (last - first + 1).to_string());
            assert_eq!(got.header("Content-Type"), "video/webm");
        }
        for range in ["bytes=2000-", "bytes=5000-6000", "bytes=-0"] {
            let got = show.get("/t/aux2", Some(range));
            assert_eq!(got.status, 416, "{range}");
            assert_eq!(got.header("Content-Range"), "bytes */2000");
            assert!(got.body.is_empty());
        }
        // A header that does not read is ignored: the whole file.
        for range in ["bytes=9-3", "items=0-1", "bytes=0-1,5-9", "bytes=x-"] {
            let got = show.get("/t/aux2", Some(range));
            assert_eq!(got.status, 200, "{range}");
            assert_eq!(got.body, content, "{range}");
        }
        assert_eq!(show.get("/t/aux2", None).header("Accept-Ranges"), "bytes");
    }

    #[test]
    fn without_a_range_the_whole_file_comes_at_once() {
        // A webview asks for the whole file first and stops if it gets less.
        let show = Show::new();
        let content = bytes(5 * 1024 * 1024 + 1000);
        let path = show.file("big.mp4", &content);
        show.table.serve("t", "aux1", &path).unwrap();
        let got = show.get("/t/aux1", None);
        assert_eq!(got.status, 200);
        assert_eq!(got.header("Content-Length"), content.len().to_string());
        assert_eq!(got.body, content);
        let rest = show.get("/t/aux1", Some("bytes=4194304-"));
        assert_eq!(rest.status, 206);
        assert_eq!(rest.body, &content[4_194_304..]);
    }

    #[test]
    fn a_text_file_is_refused() {
        let show = Show::new();
        let refused = |path: &str| {
            let error = show.table.serve("t", "aux1", path).unwrap_err();
            assert_eq!(error.code, "invalid", "{path}");
        };
        refused(&show.file("notes.txt", b"text"));
        refused(&show.file("noextension", b"text"));
        refused(&show.dir.path().join("missing.mp4").to_string_lossy());
        refused("relative/a.mp4");
        let folder = show.dir.path().join("folder.mp4");
        fs::create_dir(&folder).unwrap();
        refused(&folder.to_string_lossy());
        let video = show.file("UPPER.MP4", b"video");
        assert!(show.table.serve("t", "aux1", &video).is_ok());
        for slot in ["main", "aux3", ""] {
            assert_eq!(
                show.table.serve("t", slot, &video).unwrap_err().code,
                "invalid"
            );
        }
        assert_eq!(
            show.table.serve("", "aux1", &video).unwrap_err().code,
            "invalid"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_only_to_a_video_file() {
        let show = Show::new();
        let secret = show.file("secret.txt", b"secret");
        let link = show.dir.path().join("link.mp4");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let error = show
            .table
            .serve("t", "aux1", &link.to_string_lossy())
            .unwrap_err();
        assert_eq!(error.code, "invalid");

        let video = show.file("real.webm", b"video");
        let good = show.dir.path().join("good.mp4");
        std::os::unix::fs::symlink(&video, &good).unwrap();
        show.table
            .serve("t", "aux1", &good.to_string_lossy())
            .unwrap();
        assert_eq!(show.get("/t/aux1", None).body, b"video");
        // A link swapped for a file of another kind after it was served is still the video.
        fs::remove_file(&good).unwrap();
        std::os::unix::fs::symlink(&secret, &good).unwrap();
        assert_eq!(show.get("/t/aux1", None).body, b"video");
        // A FIFO is not a regular file and is never opened.
        let fifo = show.dir.path().join("pipe.mp4");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        let error = show
            .table
            .serve("t", "aux2", &fifo.to_string_lossy())
            .unwrap_err();
        assert_eq!(error.code, "invalid");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_swapped_for_a_link_after_it_was_served_is_not_found() {
        let show = Show::new();
        let secret = show.file("secret.txt", b"secret");
        let other = show.file("other.mp4", b"other");
        let video = show.file("a.mp4", b"video");
        show.table.serve("t", "aux1", &video).unwrap();
        assert_eq!(show.get("/t/aux1", None).body, b"video");
        for target in [&secret, &other] {
            fs::remove_file(&video).unwrap();
            std::os::unix::fs::symlink(target, &video).unwrap();
            let got = show.get("/t/aux1", None);
            assert_eq!(got.status, 404, "{target}");
            assert!(got.body.is_empty(), "{target}");
        }
        // The same through a folder above it.
        let folder = show.dir.path().join("show");
        fs::create_dir(&folder).unwrap();
        let inside = folder.join("b.webm");
        fs::write(&inside, b"inside").unwrap();
        show.table
            .serve("t", "aux2", &inside.to_string_lossy())
            .unwrap();
        let elsewhere = show.dir.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("b.webm"), b"elsewhere").unwrap();
        fs::rename(&folder, show.dir.path().join("moved")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &folder).unwrap();
        assert_eq!(show.get("/t/aux2", None).status, 404);
    }

    #[test]
    fn serving_again_bumps_v() {
        let show = Show::new();
        let first = show.file("a.mp4", b"first");
        let second = show.file("b.mov", b"second");
        let one = show.table.serve("track-1", "aux1", &first).unwrap();
        let two = show.table.serve("track-1", "aux1", &second).unwrap();
        let other = show.table.serve("track-2", "aux2", &first).unwrap();
        let prefix = format!("http://127.0.0.1:8123/{TOKEN}");
        assert_eq!(one, format!("{prefix}/track-1/aux1?v=1"));
        assert_eq!(two, format!("{prefix}/track-1/aux1?v=2"));
        assert_eq!(other, format!("{prefix}/track-2/aux2?v=3"));
        let got = show.get("/track-1/aux1", None);
        assert_eq!(got.body, b"second");
        assert_eq!(got.header("Content-Type"), "video/quicktime");
        show.table.clear();
        assert_eq!(show.get("/track-1/aux1", None).status, 404);
        let again = show.table.serve("track-1", "aux1", &first).unwrap();
        assert_eq!(again, format!("{prefix}/track-1/aux1?v=4"));
    }

    #[test]
    fn nothing_is_served_before_the_server_listens() {
        let show = Show::new();
        let path = show.file("a.mp4", b"video");
        let table = VideoTable::default();
        assert_eq!(table.serve("t", "aux1", &path).unwrap_err().code, "io");
        assert_eq!(table.reply(false, "/t/aux1", None).status, 404);
    }

    #[test]
    fn the_table_holds_at_most_512() {
        let show = Show::new();
        let video = show.file("a.mp4", b"video");
        for n in 0..256 {
            for slot in ["aux1", "aux2"] {
                show.table.serve(&format!("t{n}"), slot, &video).unwrap();
            }
        }
        let error = show.table.serve("t256", "aux1", &video).unwrap_err();
        assert_eq!(error.code, "invalid");
        // A slot already in the table can still change its file.
        assert!(show.table.serve("t0", "aux1", &video).is_ok());
        show.table.unserve("t0", "aux2").unwrap();
        assert!(show.table.serve("t256", "aux1", &video).is_ok());
    }

    #[test]
    fn a_head_request_has_no_body() {
        let show = Show::new();
        let path = show.file("a.mp4", b"video");
        show.table.serve("t", "aux1", &path).unwrap();
        let reply = show.table.reply(true, &format!("/{TOKEN}/t/aux1"), None);
        assert_eq!(reply.status, 200);
        assert!(reply.body.is_none());
        assert!(reply.headers.contains(&("Content-Length", "5".to_string())));
    }

    #[test]
    fn the_server_is_added_to_media_src_alone() {
        let policy = "default-src 'self'; media-src 'self'; img-src 'self' data:";
        assert_eq!(
            allow_media_from(policy, "http://127.0.0.1:4100"),
            "default-src 'self'; media-src 'self' http://127.0.0.1:4100; img-src 'self' data:"
        );
        assert_eq!(
            allow_media_from("default-src 'self';", "http://127.0.0.1:4100"),
            "default-src 'self'; media-src 'self' http://127.0.0.1:4100"
        );
    }

    #[test]
    fn the_extensions_are_those_of_the_interface() {
        let port = include_str!("../../src/backend/port.ts");
        let list = VIDEO_EXTENSIONS
            .map(|extension| format!("\"{extension}\""))
            .join(", ");
        assert!(
            port.contains(&format!(
                "export const VIDEO_EXTENSIONS = [{list}] as const;"
            )),
            "{list}"
        );
    }
}
