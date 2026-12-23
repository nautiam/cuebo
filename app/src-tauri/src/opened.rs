use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::menu::MAIN_LABEL;

/// Tells the page that `project_open_requested` has paths for it.
pub const OPEN_EVENT: &str = "project://open-requested";

/// The `.cuebo` files the system asked Cuebo to open. `unreadable` are those whose path is not
/// UTF-8, which the page could not hand back, named with the bytes it cannot read replaced.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Asked {
    pub paths: Vec<String>,
    pub unreadable: Vec<String>,
}

impl Asked {
    fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.unreadable.is_empty()
    }

    fn push(&mut self, path: PathBuf) {
        match path.into_os_string().into_string() {
            Ok(path) => self.paths.push(path),
            Err(path) => self.unreadable.push(path.to_string_lossy().into_owned()),
        }
    }
}

/// Kept until the page takes them: the first ones come before the page listens.
#[derive(Default)]
pub struct Requested(Mutex<Asked>);

/// The existing `.cuebo` files among `paths`, or the first missing one when none exists: the
/// page then says that it cannot open it.
pub fn projects_in(paths: impl IntoIterator<Item = PathBuf>) -> Asked {
    let mut asked = Asked::default();
    let mut missing = None;
    for path in paths {
        let is_project = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cuebo"));
        if !is_project {
            continue;
        }
        if path.is_file() {
            asked.push(path);
        } else if missing.is_none() && !path.exists() {
            missing = Some(path);
        }
    }
    if let Some(path) = missing.filter(|_| asked.is_empty()) {
        asked.push(path);
    }
    asked
}

/// The `.cuebo` files among a start's arguments, the program first; relative ones from `cwd`.
pub fn projects_in_args<A: AsRef<OsStr>>(args: &[A], cwd: &Path) -> Asked {
    projects_in(
        args.iter()
            .skip(1)
            .map(AsRef::as_ref)
            .filter(|arg| !arg.as_encoded_bytes().starts_with(b"-"))
            .map(|arg| cwd.join(arg)),
    )
}

pub fn request(app: &AppHandle, asked: Asked) {
    if asked.is_empty() {
        return;
    }
    let requested = app.state::<Requested>();
    let mut kept = requested.0.lock().unwrap_or_else(PoisonError::into_inner);
    kept.paths.extend(asked.paths);
    kept.unreadable.extend(asked.unreadable);
    drop(kept);
    let _ = app.emit_to(MAIN_LABEL, OPEN_EVENT, ());
}

#[tauri::command]
pub fn project_open_requested(requested: State<Requested>) -> Asked {
    std::mem::take(&mut *requested.0.lock().unwrap_or_else(PoisonError::into_inner))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_existing_cuebo_files_are_taken_from_the_arguments() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["show.cuebo", "LOUD.CUEBO", "song.wav", "-flag.cuebo"] {
            std::fs::write(dir.path().join(name), "{}").unwrap();
        }
        std::fs::create_dir(dir.path().join("folder.cuebo")).unwrap();
        let show = dir.path().join("show.cuebo");
        let args = [
            dir.path().join("show.cuebo").to_str().unwrap().to_owned(),
            show.to_str().unwrap().to_owned(),
            "--flag".to_owned(),
            "-flag.cuebo".to_owned(),
            "song.wav".to_owned(),
            "missing.cuebo".to_owned(),
            "folder.cuebo".to_owned(),
            "LOUD.CUEBO".to_owned(),
        ];
        assert_eq!(
            projects_in_args(&args, dir.path()).paths,
            [
                show.to_str().unwrap().to_owned(),
                dir.path().join("LOUD.CUEBO").to_str().unwrap().to_owned(),
            ]
        );
    }

    #[test]
    fn a_missing_cuebo_file_is_passed_on_only_when_no_other_exists() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("show.cuebo"), "{}").unwrap();
        std::fs::create_dir(dir.path().join("folder.cuebo")).unwrap();
        let asked = |names: &[&str]| {
            let args: Vec<_> = ["cuebo"].iter().chain(names).collect();
            projects_in_args(&args, dir.path()).paths
        };
        let full = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
        assert_eq!(asked(&["missing.cuebo"]), [full("missing.cuebo")]);
        assert_eq!(
            asked(&["gone.cuebo", "missing.cuebo"]),
            [full("gone.cuebo")]
        );
        assert_eq!(
            asked(&["missing.cuebo", "show.cuebo"]),
            [full("show.cuebo")]
        );
        assert!(asked(&["folder.cuebo", "missing.wav"]).is_empty());
    }

    #[test]
    fn the_program_alone_asks_for_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("cuebo.cuebo");
        std::fs::write(&program, "{}").unwrap();
        assert!(projects_in_args(&[program.as_os_str()], dir.path()).is_empty());
        assert!(projects_in_args::<&str>(&[], dir.path()).is_empty());
    }

    #[test]
    fn a_path_with_spaces_and_vietnamese_letters_is_kept_whole() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Đêm nhạc");
        std::fs::create_dir(&folder).unwrap();
        let show = folder.join("mở màn 1.cuebo");
        std::fs::write(&show, "{}").unwrap();
        let relative = Path::new("Đêm nhạc").join("mở màn 1.cuebo");
        let args = [OsStr::new("cuebo"), relative.as_os_str()];
        assert_eq!(
            projects_in_args(&args, dir.path()).paths,
            [show.to_str().unwrap().to_owned()]
        );
    }

    // macOS (APFS) refuses a file name that is not UTF-8.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_path_that_is_not_utf8_is_named_as_unreadable() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let name = OsStr::from_bytes(b"show\xff.cuebo");
        std::fs::write(dir.path().join(name), "{}").unwrap();
        let asked = projects_in_args(&[OsStr::new("cuebo"), name], dir.path());
        assert!(asked.paths.is_empty());
        assert_eq!(asked.unreadable.len(), 1);
        assert!(asked.unreadable[0].ends_with("show\u{fffd}.cuebo"));
    }
}
