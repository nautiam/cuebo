use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cuebo_engine::export::{export_audio, ExportError, ExportJob, ExportLayout};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::State;

use crate::audio::{track_spec, EngineTrack};
use crate::commands::CommandError;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum AudioExportLayout {
    #[serde(rename = "ltcOnly")]
    Only,
    #[serde(rename = "ltcLeft")]
    Left,
    #[serde(rename = "ltcRight")]
    Right,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportRequest {
    pub track: EngineTrack,
    pub layout: AudioExportLayout,
    pub ltc_level_dbfs: f32,
    pub out_path: String,
    /// False when the interface added the ending itself, so the system dialog never asked about
    /// that name: a file already there must then be left alone.
    pub overwrite: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportDone {
    pub out_path: String,
    pub sample_rate: u32,
    pub samples: u64,
}

impl From<ExportError> for CommandError {
    fn from(error: ExportError) -> Self {
        match error {
            ExportError::Cancelled => CommandError::new("cancelled", error),
            ExportError::NotFound => CommandError::new("notFound", error),
            ExportError::Io(_) => CommandError::new("io", error),
            ExportError::TooLarge => CommandError::new("tooLarge", error),
            ExportError::Media(media) => media.into(),
        }
    }
}

fn exists() -> CommandError {
    CommandError::new("exists", "a file with this name is already there")
}

/// The one export that may run, by its cancel flag.
#[derive(Default)]
pub struct AudioExports {
    running: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

/// Holds the export slot until dropped.
pub struct Running {
    slot: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl AudioExports {
    pub fn begin(&self) -> Result<Running, CommandError> {
        let mut slot = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err(CommandError::new("busy", "another export is running"));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *slot = Some(cancel.clone());
        Ok(Running {
            slot: self.running.clone(),
            cancel,
        })
    }

    pub fn cancel(&self) {
        if let Some(cancel) = &*self.running.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Running {
    pub fn run(
        &self,
        request: AudioExportRequest,
        on_progress: &mut dyn FnMut(f64),
    ) -> Result<AudioExportDone, CommandError> {
        let spec = track_spec(request.track)
            .ok_or_else(|| CommandError::new("invalid", "unknown frame rate"))?;
        let media = spec
            .media
            .ok_or_else(|| CommandError::new("notFound", "the track has no media file"))?;
        let out_path = PathBuf::from(&request.out_path);
        // Without permission to replace, the engine writes to a file of its own in the same folder
        // and that file is then linked to the name only if nothing is there: no check can be
        // beaten by a file that appears meanwhile.
        let mut held = None;
        if !request.overwrite {
            if out_path.exists() {
                return Err(exists());
            }
            let folder = match out_path.parent() {
                Some(folder) if !folder.as_os_str().is_empty() => folder,
                _ => Path::new("."),
            };
            held = Some(hold_name(folder).map_err(|error| CommandError::new("io", error))?);
        }
        let job = ExportJob {
            media_path: media,
            frames: spec.frames,
            pre_roll_samples: spec.pre_roll_samples,
            frame_rate: spec.rate,
            offset_frames: spec.offset_frames,
            ltc_channels: spec.ltc_channels,
            layout: match request.layout {
                AudioExportLayout::Only => ExportLayout::LtcOnly,
                AudioExportLayout::Left => ExportLayout::LtcLeft,
                AudioExportLayout::Right => ExportLayout::LtcRight,
            },
            ltc_level_dbfs: request.ltc_level_dbfs,
            out_path: held.as_deref().map_or(out_path.clone(), Path::to_path_buf),
        };
        let mut throttle = Throttle::default();
        let done = export_audio(&job, &self.cancel, &mut |fraction| {
            if throttle.lets_through(fraction, Instant::now()) {
                on_progress(fraction);
            }
        })?;
        if let Some(temp) = held {
            temp.persist_noclobber(&out_path).map_err(|error| {
                if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                    exists()
                } else {
                    CommandError::new("io", error.error)
                }
            })?;
        }
        Ok(AudioExportDone {
            out_path: request.out_path,
            sample_rate: done.sample_rate,
            samples: done.samples,
        })
    }
}

fn hold_name(folder: &Path) -> std::io::Result<tempfile::TempPath> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".cuebo-export-").suffix(".wav");
    // tempfile makes 0600 files; the umask applies here as to any other new file.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let temp = builder.tempfile_in(folder)?;
    Ok(temp.into_temp_path())
}

/// At most one report per interval, but always the final 1.
#[derive(Default)]
struct Throttle {
    last: Option<Instant>,
}

impl Throttle {
    fn lets_through(&mut self, fraction: f64, now: Instant) -> bool {
        let due = self
            .last
            .is_none_or(|last| now.duration_since(last) >= PROGRESS_INTERVAL);
        if due || fraction >= 1.0 {
            self.last = Some(now);
        }
        due || fraction >= 1.0
    }
}

#[tauri::command]
pub async fn audio_export(
    exports: State<'_, AudioExports>,
    request: AudioExportRequest,
    on_progress: Channel<f64>,
) -> Result<AudioExportDone, CommandError> {
    let running = exports.begin()?;
    tauri::async_runtime::spawn_blocking(move || {
        running.run(request, &mut |fraction| {
            let _ = on_progress.send(fraction);
        })
    })
    .await
    .map_err(|error| CommandError::new("io", error))?
}

#[tauri::command]
pub fn audio_export_cancel(exports: State<'_, AudioExports>) {
    exports.cancel();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::mpsc;

    fn request(out: &Path) -> AudioExportRequest {
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/audio/tone.wav");
        AudioExportRequest {
            track: EngineTrack {
                id: "t1".into(),
                media_path: Some(media.to_string_lossy().into_owned()),
                sample_rate: 48_000,
                frames: 48_000,
                pre_roll_samples: 48_000,
                frame_rate: "25".into(),
                offset_frames: 90_000,
                ltc_channels: vec![],
                main_gain_db: 0.0,
                aux: [None, None],
            },
            layout: AudioExportLayout::Left,
            ltc_level_dbfs: -18.0,
            out_path: out.to_string_lossy().into_owned(),
            overwrite: true,
        }
    }

    #[test]
    fn the_request_reads_the_contract_json() {
        let request: AudioExportRequest = serde_json::from_value(serde_json::json!({
            "track": {
                "id": "t1", "mediaPath": "/m.wav", "sampleRate": 48000, "frames": 10,
                "preRollSamples": 0, "frameRate": "30", "offsetFrames": 0
            },
            "layout": "ltcRight",
            "ltcLevelDbfs": -18,
            "outPath": "/out.wav",
            "overwrite": false
        }))
        .unwrap();
        assert_eq!(request.layout, AudioExportLayout::Right);
        assert!(!request.overwrite);
        let done = serde_json::to_value(AudioExportDone {
            out_path: "/out.wav".into(),
            sample_rate: 48_000,
            samples: 10,
        })
        .unwrap();
        assert_eq!(
            done,
            serde_json::json!({ "outPath": "/out.wav", "sampleRate": 48000, "samples": 10 })
        );
    }

    #[test]
    fn a_second_export_is_busy() {
        let exports = AudioExports::default();
        let first = exports.begin().unwrap();
        let second = exports.begin().err().map(|error| error.code);
        assert_eq!(second.as_deref(), Some("busy"));
        drop(first);
        assert!(exports.begin().is_ok());
    }

    #[test]
    fn an_export_writes_the_file_and_ends_progress_at_one() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.wav");
        let exports = AudioExports::default();
        let mut reports = Vec::new();
        let done = exports
            .begin()
            .unwrap()
            .run(request(&out), &mut |fraction| reports.push(fraction))
            .unwrap();
        assert_eq!(
            done,
            AudioExportDone {
                out_path: out.to_string_lossy().into_owned(),
                sample_rate: 48_000,
                samples: 96_000,
            }
        );
        assert!(out.is_file());
        assert_eq!(reports.iter().filter(|&&f| f == 1.0).count(), 1);
        assert_eq!(reports.last(), Some(&1.0));
    }

    #[cfg(unix)]
    #[test]
    fn exported_and_held_files_get_the_mode_of_any_new_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain");
        std::fs::File::create(&plain).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let held = hold_name(dir.path()).unwrap();
        assert_eq!(mode(&held), mode(&plain));
        drop(held);
        let out = dir.path().join("new.wav");
        let mut asked = request(&out);
        asked.overwrite = false;
        AudioExports::default()
            .begin()
            .unwrap()
            .run(asked, &mut |_| {})
            .unwrap();
        assert_eq!(mode(&out), mode(&plain));
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn without_overwrite_a_file_already_there_is_exists_and_stays() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.wav");
        std::fs::write(&out, b"old").unwrap();
        let exports = AudioExports::default();
        let mut asked = request(&out);
        asked.overwrite = false;
        let error = exports
            .begin()
            .unwrap()
            .run(asked, &mut |_| {})
            .err()
            .map(|error| error.code);
        assert_eq!(error.as_deref(), Some("exists"));
        assert_eq!(std::fs::read(&out).unwrap(), b"old");
        // No temporary file is left either.
        assert_eq!(names_in(dir.path()), ["out.wav"]);
    }

    #[test]
    fn without_overwrite_a_new_name_is_written_and_nothing_else_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("new.wav");
        let exports = AudioExports::default();
        let mut asked = request(&out);
        asked.overwrite = false;
        exports.begin().unwrap().run(asked, &mut |_| {}).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 44);
        assert_eq!(names_in(dir.path()), ["new.wav"]);
    }

    #[test]
    fn with_overwrite_a_file_already_there_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.wav");
        std::fs::write(&out, b"old").unwrap();
        let exports = AudioExports::default();
        exports
            .begin()
            .unwrap()
            .run(request(&out), &mut |_| {})
            .unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 44);
        assert_eq!(names_in(dir.path()), ["out.wav"]);
    }

    #[test]
    fn cancel_reaches_the_running_export() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.wav");
        let exports = Arc::new(AudioExports::default());
        let (started, wait_started) = mpsc::channel();
        let (resume, wait_resume) = mpsc::channel::<()>();
        let worker = {
            let exports = exports.clone();
            let out = out.clone();
            std::thread::spawn(move || {
                let running = exports.begin().unwrap();
                running.run(request(&out), &mut |_| {
                    let _ = started.send(());
                    let _ = wait_resume.recv();
                })
            })
        };
        wait_started.recv().unwrap();
        exports.cancel();
        drop(resume);
        let result = worker.join().unwrap();
        assert_eq!(
            result.err().map(|error| error.code).as_deref(),
            Some("cancelled")
        );
        assert!(!out.exists());
        assert!(exports.begin().is_ok(), "the slot is free again");
    }

    #[test]
    fn a_missing_media_file_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let mut request = request(&dir.path().join("out.wav"));
        request.track.media_path = Some(dir.path().join("gone.wav").to_string_lossy().into());
        let result = AudioExports::default()
            .begin()
            .unwrap()
            .run(request, &mut |_| {});
        assert_eq!(
            result.err().map(|error| error.code).as_deref(),
            Some("notFound")
        );
    }

    #[test]
    fn progress_is_throttled_but_keeps_the_end() {
        let mut sent = Vec::new();
        let start = Instant::now();
        let mut throttle = Throttle::default();
        for (i, at) in [0, 10, 20, 60, 70, 130].into_iter().enumerate() {
            let now = start + Duration::from_millis(at);
            if throttle.lets_through(i as f64 / 10.0, now) {
                sent.push(at);
            }
        }
        assert!(throttle.lets_through(1.0, start + Duration::from_millis(131)));
        assert_eq!(sent, vec![0, 60, 130]);
    }
}
