//! The `cuebo-media` protocol: the webview's `<video>` reads registered files through it.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::http::{header, Method, Request, Response, StatusCode};
use tauri::State;

use crate::commands::CommandError;

pub const SCHEME: &str = "cuebo-media";
/// Lower case; the same list as `VIDEO_EXTENSIONS` in `port.ts`.
pub const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "m4v", "webm", "mov"];
const MAX_ENTRIES: usize = 512;
const MAX_TRACK_ID_BYTES: usize = 256;
/// The most one response carries; the webview asks again for the rest.
const MAX_CHUNK: u64 = 4 * 1024 * 1024;

#[derive(Default)]
struct Inner {
    /// Keyed by the URL path, `/<encoded track id>/<slot>`, so a request is matched as sent.
    entries: HashMap<String, PathBuf>,
    version: u64,
}

#[derive(Default)]
pub struct VideoTable(Mutex<Inner>);

fn invalid(message: impl ToString) -> CommandError {
    CommandError::new("invalid", message)
}

fn is_video(path: &Path) -> bool {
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

fn url_of(key: &str, version: u64) -> String {
    if cfg!(windows) {
        format!("http://{SCHEME}.localhost{key}?v={version}")
    } else {
        format!("{SCHEME}://localhost{key}?v={version}")
    }
}

impl VideoTable {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn serve(&self, track_id: &str, slot: &str, path: &str) -> Result<String, CommandError> {
        let key = key_of(track_id, slot)?;
        let path = checked_file(path)?;
        let mut inner = self.lock();
        if !inner.entries.contains_key(&key) && inner.entries.len() >= MAX_ENTRIES {
            return Err(invalid(format!("at most {MAX_ENTRIES} videos can be open")));
        }
        inner.version += 1;
        let version = inner.version;
        inner.entries.insert(key.clone(), path);
        Ok(url_of(&key, version))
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

    fn path_of(&self, url_path: &str) -> Option<PathBuf> {
        self.lock().entries.get(url_path).cloned()
    }

    pub fn respond(&self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let head = request.method() == Method::HEAD;
        if request.method() != Method::GET && !head {
            return status(StatusCode::METHOD_NOT_ALLOWED);
        }
        let Some(path) = self.path_of(request.uri().path()) else {
            return status(StatusCode::NOT_FOUND);
        };
        let range = request
            .headers()
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok());
        serve_file(&path, range, head).unwrap_or_else(|| status(StatusCode::NOT_FOUND))
    }
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = code;
    response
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

fn serve_file(path: &Path, range: Option<&str>, head: bool) -> Option<Response<Vec<u8>>> {
    // The file may have been swapped since it was registered.
    let meta = fs::metadata(path).ok().filter(|meta| meta.is_file())?;
    let length = meta.len();
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, content_type(path))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    let (code, first, last) = match wanted(range, length) {
        Wanted::Unsatisfiable => {
            return builder
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{length}"))
                .body(Vec::new())
                .ok();
        }
        Wanted::Whole if length <= MAX_CHUNK => (StatusCode::OK, 0, length.checked_sub(1)),
        // Too big for one answer: the first part, which a media element takes as a range.
        Wanted::Whole => (StatusCode::PARTIAL_CONTENT, 0, Some(MAX_CHUNK - 1)),
        Wanted::Part(first, last) => (
            StatusCode::PARTIAL_CONTENT,
            first,
            Some(last.min(first + MAX_CHUNK - 1)),
        ),
    };
    let size = last.map_or(0, |last| last - first + 1);
    let mut builder = builder.status(code).header(header::CONTENT_LENGTH, size);
    if code == StatusCode::PARTIAL_CONTENT {
        let last = last.unwrap_or(first);
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {first}-{last}/{length}"),
        );
    }
    let mut body = Vec::new();
    if !head && size > 0 {
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start(first)).ok()?;
        file.take(size).read_to_end(&mut body).ok()?;
    }
    builder.body(body).ok()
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

#[tauri::command]
pub fn video_unserve(
    table: State<'_, VideoTable>,
    track_id: String,
    slot: String,
) -> Result<(), CommandError> {
    table.unserve(&track_id, &slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Show {
        dir: tempfile::TempDir,
        table: VideoTable,
    }

    impl Show {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
                table: VideoTable::default(),
            }
        }

        fn file(&self, name: &str, bytes: &[u8]) -> String {
            let path = self.dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            path.to_string_lossy().into_owned()
        }

        fn get(&self, url_path: &str, range: Option<&str>) -> Response<Vec<u8>> {
            let mut request = Request::builder().uri(format!("{SCHEME}://localhost{url_path}"));
            if let Some(range) = range {
                request = request.header(header::RANGE, range);
            }
            self.table.respond(&request.body(Vec::new()).unwrap())
        }
    }

    fn header_of(response: &Response<Vec<u8>>, name: header::HeaderName) -> &str {
        response.headers()[name].to_str().unwrap()
    }

    fn bytes(count: usize) -> Vec<u8> {
        (0..count).map(|n| (n % 251) as u8).collect()
    }

    #[test]
    fn an_unregistered_track_is_not_found() {
        let show = Show::new();
        let path = show.file("a.mp4", b"video");
        show.table.serve("track-1", "aux1", &path).unwrap();
        for url_path in ["/track-2/aux1", "/track-1/aux2", "/track-1/main", "/", ""] {
            assert_eq!(
                show.get(url_path, None).status(),
                StatusCode::NOT_FOUND,
                "{url_path}"
            );
        }
        assert_eq!(show.get("/track-1/aux1", None).status(), StatusCode::OK);
        show.table.unserve("track-1", "aux1").unwrap();
        assert_eq!(
            show.get("/track-1/aux1", None).status(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn a_path_in_the_url_is_never_read() {
        let show = Show::new();
        let video = show.file("a.mp4", b"video");
        let secret = show.file("secret.mp4", b"secret");
        show.table.serve("t", "aux1", &video).unwrap();
        let dir = show.dir.path().to_string_lossy().into_owned();
        for url_path in [
            "/t/aux1/..%2Fsecret.mp4".to_string(),
            "/t/..%2F..%2Fsecret.mp4".to_string(),
            "/%2e%2e/%2e%2e/secret.mp4".to_string(),
            "/t/aux1/../secret.mp4".to_string(),
            format!("/{}", secret.trim_start_matches('/')),
            format!("{dir}/secret.mp4"),
            "/t%2Faux1".to_string(),
            "/T/aux1".to_string(),
        ] {
            let response = show.get(&url_path, None);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{url_path}");
            assert!(response.body().is_empty(), "{url_path}");
        }
        // Ids are escaped in the URL, so one cannot climb out of its own segment.
        for track_id in ["a/b", "../t", "%2e%2e", "t.1", "Mở màn"] {
            let url = show.table.serve(track_id, "aux1", &video).unwrap();
            let path = url
                .split("localhost")
                .nth(1)
                .unwrap()
                .split('?')
                .next()
                .unwrap();
            assert_eq!(path.matches('/').count(), 2, "{url}");
            assert!(!path.contains("/.") && !path.contains("%2e"), "{url}");
            assert_eq!(show.get(path, None).body(), b"video", "{track_id}");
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
            let response = show.get("/t/aux2", Some(range));
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT, "{range}");
            assert_eq!(
                header_of(&response, header::CONTENT_RANGE),
                format!("bytes {first}-{last}/2000"),
                "{range}"
            );
            assert_eq!(
                response.body(),
                &content[first as usize..=last as usize],
                "{range}"
            );
            assert_eq!(
                header_of(&response, header::CONTENT_LENGTH),
                (last - first + 1).to_string()
            );
            assert_eq!(header_of(&response, header::CONTENT_TYPE), "video/webm");
        }
        for range in ["bytes=2000-", "bytes=5000-6000", "bytes=-0"] {
            let response = show.get("/t/aux2", Some(range));
            assert_eq!(
                response.status(),
                StatusCode::RANGE_NOT_SATISFIABLE,
                "{range}"
            );
            assert_eq!(header_of(&response, header::CONTENT_RANGE), "bytes */2000");
            assert!(response.body().is_empty());
        }
        // A header that does not read is ignored: the whole file.
        for range in ["bytes=9-3", "items=0-1", "bytes=0-1,5-9", "bytes=x-"] {
            let response = show.get("/t/aux2", Some(range));
            assert_eq!(response.status(), StatusCode::OK, "{range}");
            assert_eq!(response.body(), &content, "{range}");
        }
        let response = show.get("/t/aux2", None);
        assert_eq!(header_of(&response, header::ACCEPT_RANGES), "bytes");
    }

    #[test]
    fn a_big_file_is_sent_a_part_at_a_time() {
        let show = Show::new();
        let length = MAX_CHUNK as usize + 1000;
        let content = bytes(length);
        let path = show.file("big.mp4", &content);
        show.table.serve("t", "aux1", &path).unwrap();
        for range in [None, Some("bytes=0-")] {
            let response = show.get("/t/aux1", range);
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(response.body().len(), MAX_CHUNK as usize);
            assert_eq!(
                header_of(&response, header::CONTENT_RANGE),
                format!("bytes 0-{}/{length}", MAX_CHUNK - 1)
            );
        }
        let rest = show.get("/t/aux1", Some(&format!("bytes={MAX_CHUNK}-")));
        assert_eq!(rest.body(), &content[MAX_CHUNK as usize..]);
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
        assert_eq!(show.get("/t/aux1", None).body(), b"video");
        // A link swapped for a file of another kind after it was served is still the video.
        fs::remove_file(&good).unwrap();
        std::os::unix::fs::symlink(&secret, &good).unwrap();
        assert_eq!(show.get("/t/aux1", None).body(), b"video");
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

    #[test]
    fn serving_again_bumps_v() {
        let show = Show::new();
        let first = show.file("a.mp4", b"first");
        let second = show.file("b.mov", b"second");
        let one = show.table.serve("track-1", "aux1", &first).unwrap();
        let two = show.table.serve("track-1", "aux1", &second).unwrap();
        let other = show.table.serve("track-2", "aux2", &first).unwrap();
        let prefix = if cfg!(windows) {
            "http://cuebo-media.localhost"
        } else {
            "cuebo-media://localhost"
        };
        assert_eq!(one, format!("{prefix}/track-1/aux1?v=1"));
        assert_eq!(two, format!("{prefix}/track-1/aux1?v=2"));
        assert_eq!(other, format!("{prefix}/track-2/aux2?v=3"));
        let response = show.get("/track-1/aux1", None);
        assert_eq!(response.body(), b"second");
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "video/quicktime"
        );
        show.table.clear();
        assert_eq!(
            show.get("/track-1/aux1", None).status(),
            StatusCode::NOT_FOUND
        );
        let again = show.table.serve("track-1", "aux1", &first).unwrap();
        assert_eq!(again, format!("{prefix}/track-1/aux1?v=4"));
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
    fn only_reading_methods_are_answered() {
        let show = Show::new();
        let path = show.file("a.mp4", b"video");
        show.table.serve("t", "aux1", &path).unwrap();
        let request = |method: Method| {
            Request::builder()
                .method(method)
                .uri(format!("{SCHEME}://localhost/t/aux1"))
                .body(Vec::new())
                .unwrap()
        };
        let head = show.table.respond(&request(Method::HEAD));
        assert_eq!(head.status(), StatusCode::OK);
        assert_eq!(header_of(&head, header::CONTENT_LENGTH), "5");
        assert!(head.body().is_empty());
        let post = show.table.respond(&request(Method::POST));
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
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
