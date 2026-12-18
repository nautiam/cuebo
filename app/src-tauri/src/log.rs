//! Cuebo's log: each line goes to stderr and, once the folder is known, to `cuebo.log` in it.
//! A release build on Windows has no console, so the file is what a user can send with a report.

use std::backtrace::Backtrace;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use crate::commands::CommandError;

mod page;

const NAME: &str = "cuebo";
const CAP: u64 = 1 << 20;
/// Old files kept beside `cuebo.log`: `cuebo.1.log` the newest.
const KEPT: usize = 3;
/// Lines told before the folder is known, as the video server's: kept for the file.
const EARLY: usize = 64;
/// Tries, 5 ms apart, a panic gives a line another thread is writing.
const PANIC_TRIES: usize = 20;

static LOG: Log = Log::new(CAP);

/// One line, to stderr and to the file.
pub fn line(text: fmt::Arguments) {
    LOG.line(&text.to_string(), true);
}

/// Opens the file in the system's log folder; with none, the log stays on stderr.
pub fn open(app: &AppHandle) {
    match app.path().app_log_dir() {
        Ok(dir) => LOG.open(&dir, &header()),
        Err(error) => {
            LOG.close();
            line(format_args!("Cuebo has no folder for its log: {error}"));
        }
    }
}

/// A panic is written to the file with where it happened, then told as Rust tells it.
pub fn on_panic() {
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        LOG.panicked(&format!("{info}\n{}", Backtrace::force_capture()));
        told(info);
    }));
}

// Nothing that names the user or the machine: the file is meant to be sent.
fn header() -> String {
    format!(
        "Cuebo {} on {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Fire and forget: a page in a loop of errors cannot fill the log, nor name the user in it.
#[tauri::command]
pub fn log_page_error(app: AppHandle, message: String, stack: Option<String>) {
    let home = app.path().home_dir().ok();
    if let Some(text) = page::told(&message, stack.as_deref(), home.as_deref()) {
        line(format_args!("{text}"));
    }
}

#[tauri::command]
pub fn open_log_folder(app: AppHandle) -> Result<(), CommandError> {
    let dir = app
        .path()
        .app_log_dir()
        .map_err(|error| CommandError::new("io", error))?;
    // Made first, so the file manager has a folder to show before any line is written.
    fs::create_dir_all(&dir).map_err(|error| CommandError::new("io", error))?;
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program)
        .arg(&dir)
        .spawn()
        .map_err(|error| CommandError::new("io", format!("{program}: {error}")))?;
    // Explorer exits with 1 when it worked, so only the wait matters, not the status.
    std::thread::spawn(move || child.wait());
    Ok(())
}

enum Sink {
    Early(Vec<String>),
    File(Open),
    Closed,
}

struct Open {
    file: File,
    dir: PathBuf,
    size: u64,
    /// The size at which the file is moved aside; later after a move that failed.
    next: u64,
    header: String,
}

type Rename = fn(&Path, &Path) -> std::io::Result<()>;

fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::rename(from, to)
}

struct Log {
    sink: Mutex<Sink>,
    cap: u64,
    rename: Rename,
}

impl Log {
    const fn new(cap: u64) -> Log {
        Log {
            sink: Mutex::new(Sink::Early(Vec::new())),
            cap,
            rename,
        }
    }

    fn open(&self, dir: &Path, header: &str) {
        let mut sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        let early = match std::mem::replace(&mut *sink, Sink::Closed) {
            Sink::Early(lines) => lines,
            _ => Vec::new(),
        };
        let Ok(file) = fs::create_dir_all(dir).and_then(|()| create(dir)) else {
            drop(sink);
            eprintln!("Cuebo could not write its log in {}", dir.display());
            return;
        };
        let mut open = Open {
            size: file.metadata().map_or(0, |meta| meta.len()),
            file,
            dir: dir.to_path_buf(),
            next: self.cap,
            header: header.to_owned(),
        };
        let started = if open.size < self.cap {
            open.write_header()
        } else {
            match self.turn(&mut open) {
                Turn::New => true,
                Turn::Later => open.write_header(),
                Turn::Failed => false,
            }
        };
        if !started {
            drop(sink);
            eprintln!("Cuebo could not write its log in {}", dir.display());
            return;
        }
        *sink = Sink::File(open);
        for text in early {
            self.write(&mut sink, &text);
        }
    }

    fn close(&self) {
        *self.sink.lock().unwrap_or_else(PoisonError::into_inner) = Sink::Closed;
    }

    fn line(&self, text: &str, stderr: bool) {
        let text = format!("{} {text}", stamp(SystemTime::now()));
        if stderr {
            eprintln!("{text}");
        }
        let mut sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        self.write(&mut sink, &text);
    }

    // The lock may be this thread's own, taken by the line it panicked in: so a short wait.
    fn panicked(&self, text: &str) {
        let text = format!("{} panic: {text}", stamp(SystemTime::now()));
        for _ in 0..PANIC_TRIES {
            match self.sink.try_lock() {
                Ok(mut sink) => return self.write(&mut sink, &text),
                Err(TryLockError::Poisoned(poisoned)) => {
                    return self.write(&mut poisoned.into_inner(), &text);
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn write(&self, sink: &mut Sink, text: &str) {
        match sink {
            Sink::Early(lines) if lines.len() < EARLY => lines.push(text.to_owned()),
            Sink::Early(_) | Sink::Closed => {}
            Sink::File(open) => {
                let length = text.len() as u64 + 1;
                let room = open.size + length <= open.next || self.turn(open) != Turn::Failed;
                if !room || !open.write(text) {
                    *sink = Sink::Closed;
                }
            }
        }
    }

    /// Moves the full file aside and starts a new one, headed; or leaves it for a later try.
    fn turn(&self, open: &mut Open) -> Turn {
        let file = if rotate(&open.dir, self.rename) {
            create(&open.dir)
        } else if open.size + self.cap / 4 <= 2 * self.cap {
            open.next = open.size + self.cap / 4;
            return Turn::Later;
        } else {
            // Held for good: losing this session's older lines beats a file without end.
            OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(path(&open.dir, 0))
                .and_then(|_| create(&open.dir))
        };
        let Ok(file) = file else {
            return Turn::Failed;
        };
        open.size = file.metadata().map_or(0, |meta| meta.len());
        open.file = file;
        open.next = self.cap;
        if open.write_header() {
            Turn::New
        } else {
            Turn::Failed
        }
    }
}

#[derive(PartialEq)]
enum Turn {
    New,
    Later,
    Failed,
}

impl Open {
    fn write_header(&mut self) -> bool {
        let header = format!("{} {}", stamp(SystemTime::now()), self.header);
        self.write(&header)
    }

    // Unbuffered: a line written is on disk even if Cuebo dies right after.
    fn write(&mut self, text: &str) -> bool {
        let written = writeln!(self.file, "{text}").is_ok();
        if written {
            self.size += text.len() as u64 + 1;
        }
        written
    }
}

fn path(dir: &Path, index: usize) -> PathBuf {
    match index {
        0 => dir.join(format!("{NAME}.log")),
        _ => dir.join(format!("{NAME}.{index}.log")),
    }
}

fn create(dir: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path(dir, 0))
}

// The full file moves first: when it cannot, the older ones are left as they are.
fn rotate(dir: &Path, rename: Rename) -> bool {
    let moving = dir.join(format!("{NAME}.moving.log"));
    if rename(&path(dir, 0), &moving).is_err() {
        return false;
    }
    let _ = fs::remove_file(path(dir, KEPT));
    for index in (1..KEPT).rev() {
        let _ = rename(&path(dir, index), &path(dir, index + 1));
    }
    let _ = rename(&moving, &path(dir, 1));
    true
}

/// `2026-12-18T10:23:45.123Z`, in UTC.
fn stamp(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let (days, day) = (seconds / 86_400, seconds % 86_400);
    // Days to a civil date, after Howard Hinnant's `civil_from_days`.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        day / 3_600,
        day % 3_600 / 60,
        day % 60,
        since.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn read(dir: &Path, index: usize) -> String {
        fs::read_to_string(path(dir, index)).unwrap_or_default()
    }

    #[test]
    fn stamps_are_utc_to_the_millisecond() {
        let at = |seconds: u64, millis: u64| {
            stamp(UNIX_EPOCH + Duration::from_secs(seconds) + Duration::from_millis(millis))
        };
        assert_eq!(at(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(at(951_782_400, 5), "2000-02-29T00:00:00.005Z");
        assert_eq!(at(1_797_589_425, 123), "2026-12-18T10:23:45.123Z");
        assert_eq!(at(4_107_542_399, 999), "2100-02-28T23:59:59.999Z");
    }

    #[test]
    fn lines_before_the_folder_is_known_follow_the_header() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::new(CAP);
        log.line("early", false);
        log.open(dir.path(), "Cuebo 1.0 on linux x86_64");
        log.line("later", false);
        let lines: Vec<String> = read(dir.path(), 0)
            .lines()
            .map(|line| line.split_once(' ').unwrap().1.to_owned())
            .collect();
        assert_eq!(lines, ["Cuebo 1.0 on linux x86_64", "early", "later"]);
    }

    #[test]
    fn the_header_names_no_user_and_no_machine() {
        let header = header();
        assert!(header.starts_with(&format!("Cuebo {} on ", env!("CARGO_PKG_VERSION"))));
        for name in ["USER", "USERNAME", "HOME", "HOSTNAME", "COMPUTERNAME"] {
            if let Some(value) = std::env::var_os(name).filter(|value| value.len() > 1) {
                assert!(!header.contains(&*value.to_string_lossy()), "{name}");
            }
        }
    }

    #[test]
    fn a_full_file_moves_aside_and_three_old_ones_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::new(100);
        log.open(dir.path(), "header");
        for index in 0..30 {
            log.line(&format!("line {index:02} {}", "x".repeat(10)), false);
        }
        for index in 0..=KEPT {
            let text = read(dir.path(), index);
            assert!(text.len() <= 100, "{index}: {text:?}");
            let first = text.lines().next().unwrap_or_default();
            assert!(first.ends_with(" header"), "{index}: {text:?}");
        }
        assert!(!path(dir.path(), KEPT + 1).exists());
        assert!(read(dir.path(), 0).contains("line 29"));
        assert!(read(dir.path(), KEPT).contains("line 26"));
    }

    #[test]
    fn a_file_already_full_at_the_start_is_moved_aside_first() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(path(dir.path(), 0), "x".repeat(200)).unwrap();
        fs::write(path(dir.path(), 1), "older").unwrap();
        Log::new(100).open(dir.path(), "header");
        assert!(read(dir.path(), 0).ends_with(" header\n"));
        assert_eq!(read(dir.path(), 1), "x".repeat(200));
        assert_eq!(read(dir.path(), 2), "older");
    }

    static STUCK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    // As when another program holds cuebo.log open without letting it move.
    fn stuck(from: &Path, to: &Path) -> std::io::Result<()> {
        if from.file_name() == Some(std::ffi::OsStr::new("cuebo.log")) {
            STUCK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Err(std::io::Error::other("held"));
        }
        fs::rename(from, to)
    }

    #[test]
    fn a_file_that_will_not_move_keeps_the_old_ones_and_stays_bounded() {
        let dir = tempfile::tempdir().unwrap();
        for index in 1..=KEPT {
            fs::write(path(dir.path(), index), format!("old {index}")).unwrap();
        }
        let log = Log {
            rename: stuck,
            ..Log::new(400)
        };
        log.open(dir.path(), "header");
        let lines = 60;
        for index in 0..lines {
            log.line(&format!("line {index:02}"), false);
        }
        for index in 1..=KEPT {
            assert_eq!(read(dir.path(), index), format!("old {index}"));
        }
        let tries = STUCK.load(std::sync::atomic::Ordering::Relaxed);
        assert!(tries > 0 && tries < lines / 4, "{tries}");
        let size = fs::metadata(path(dir.path(), 0)).unwrap().len();
        assert!(size <= 2 * 400, "{size}");
        assert!(read(dir.path(), 0).contains(&format!("line {:02}", lines - 1)));
    }

    #[test]
    fn a_full_file_that_will_not_move_still_gets_the_header() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(path(dir.path(), 0), "x".repeat(450)).unwrap();
        let log = Log {
            rename: stuck,
            ..Log::new(400)
        };
        log.open(dir.path(), "header");
        assert!(read(dir.path(), 0).ends_with(" header\n"));
    }

    #[test]
    fn a_panic_waits_a_little_for_a_line_being_written() {
        let dir = tempfile::tempdir().unwrap();
        let log = std::sync::Arc::new(Log::new(CAP));
        log.open(dir.path(), "header");
        let (held, release) = std::sync::mpsc::channel();
        let writer = {
            let log = log.clone();
            std::thread::spawn(move || {
                let _sink = log.sink.lock().unwrap();
                held.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(20));
            })
        };
        release.recv().unwrap();
        log.panicked("while a line was written");
        writer.join().unwrap();
        assert!(read(dir.path(), 0).contains("panic: while a line was written"));
    }

    #[cfg(unix)]
    #[test]
    fn a_rename_that_failed_is_tried_again_at_the_next_line() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mode = |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode));
        let log = Log::new(100);
        log.open(dir.path(), "header");
        log.line("one", false);
        log.line("two", false);
        mode(0o555).unwrap();
        if fs::rename(path(dir.path(), 0), path(dir.path(), 1)).is_ok() {
            mode(0o755).unwrap();
            eprintln!("skipped: run as root, the folder could not be locked");
            return;
        }
        log.line("three, written where it was", false);
        mode(0o755).unwrap();
        log.line("four", false);
        assert!(read(dir.path(), 1).contains("three"));
        assert!(read(dir.path(), 0).contains("four"));
    }

    #[test]
    fn a_folder_that_cannot_be_made_leaves_the_log_on_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        fs::write(&file, "").unwrap();
        let log = Log::new(CAP);
        log.open(&file.join("logs"), "header");
        log.line("still told", false);
        log.panicked("and no panic");
    }
}
