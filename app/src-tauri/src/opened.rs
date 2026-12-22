use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::menu::MAIN_LABEL;

/// Tells the page that `project_open_requested` has paths for it.
pub const OPEN_EVENT: &str = "project://open-requested";

/// Paths the system asked Cuebo to open, kept until the page takes them: the first ones come
/// before the page listens.
#[derive(Default)]
pub struct Requested(Mutex<Vec<String>>);

/// The existing `.cuebo` files among `paths`.
pub fn projects_in(paths: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cuebo"))
                && path.is_file()
        })
        .filter_map(|path| path.into_os_string().into_string().ok())
        .collect()
}

/// The `.cuebo` files among a start's arguments, the program first; relative ones from `cwd`.
pub fn projects_in_args<A: AsRef<OsStr>>(args: &[A], cwd: &Path) -> Vec<String> {
    projects_in(
        args.iter()
            .skip(1)
            .map(AsRef::as_ref)
            .filter(|arg| !arg.as_encoded_bytes().starts_with(b"-"))
            .map(|arg| cwd.join(arg)),
    )
}

pub fn request(app: &AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    let requested = app.state::<Requested>();
    requested
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(paths);
    let _ = app.emit_to(MAIN_LABEL, OPEN_EVENT, ());
}

#[tauri::command]
pub fn project_open_requested(requested: State<Requested>) -> Vec<String> {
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
            projects_in_args(&args, dir.path()),
            [
                show.to_str().unwrap().to_owned(),
                dir.path().join("LOUD.CUEBO").to_str().unwrap().to_owned(),
            ]
        );
    }

    #[test]
    fn the_program_alone_asks_for_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("cuebo.cuebo");
        std::fs::write(&program, "{}").unwrap();
        assert!(projects_in_args(&[program.as_os_str()], dir.path()).is_empty());
        assert!(projects_in_args::<&str>(&[], dir.path()).is_empty());
    }
}
