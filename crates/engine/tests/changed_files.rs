//! A music file that changes on disk: heard once its track is loaded again, never before.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cuebo_engine::{
    AuxSpec, AuxState, EndAction, Engine, FileStamp, Loader, Media, MediaError, MediaInfo, Resume,
    SlotMix, Status, TrackSpec,
};
use timecode::FrameRate;

const SR: u32 = 48_000;
const SECONDS: f64 = 20.0;

#[derive(Default)]
struct Reads {
    /// What was in each file as it was read.
    done: Mutex<Vec<String>>,
    held: Mutex<HashSet<String>>,
}

struct Rig {
    engine: Engine,
    reads: Arc<Reads>,
    dir: tempfile::TempDir,
}

fn rig(files: &[&str]) -> Rig {
    let reads: Arc<Reads> = Arc::default();
    let seen = reads.clone();
    let loader: Loader = Arc::new(
        move |path: &Path, _: &[u16], rate: u32, cancel: &AtomicBool| {
            let text = std::fs::read_to_string(path).map_err(|e| MediaError::Io(e.to_string()))?;
            seen.done.lock().unwrap().push(text.clone());
            while seen.held.lock().unwrap().contains(&text) {
                if cancel.load(Ordering::SeqCst) {
                    return Err(MediaError::Cancelled);
                }
                sleep(Duration::from_millis(1));
            }
            let silence = vec![0.0; (SECONDS * f64::from(rate)) as usize].into_boxed_slice();
            let media = Media {
                sample_rate: rate,
                left: silence.clone(),
                right: silence,
            };
            let info = MediaInfo {
                sample_rate: SR,
                channels: 2,
                frames: (SECONDS * f64::from(SR)) as u64,
            };
            Ok((media, info))
        },
    );
    let rig = Rig {
        engine: Engine::start_with(loader, |_| {}),
        reads,
        dir: tempfile::tempdir().unwrap(),
    };
    for file in files {
        rig.write(file, file);
    }
    rig
}

impl Rig {
    fn path(&self, file: &str) -> PathBuf {
        self.dir.path().join(file)
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.path(file), text).unwrap();
    }

    /// Of another size, so that a clock too coarse for two writes in a row does not matter.
    fn change(&self, file: &str) {
        self.write(file, &format!("new {file}"));
    }

    /// Sorted: a slot may be read before or after the music of the next track.
    fn reads(&self) -> Vec<String> {
        let mut reads = self.reads.done.lock().unwrap().clone();
        reads.sort();
        reads
    }

    fn wait_reads(&self, wanted: &[&str]) {
        wait_for(&format!("{wanted:?}"), || self.reads() == wanted);
    }

    fn track(&self, id: &str, aux: Option<&str>) -> TrackSpec {
        let aux = aux.map(|file| AuxSpec {
            path: self.path(file),
            mix: SlotMix::default(),
        });
        TrackSpec {
            id: id.into(),
            media: Some(self.path(id)),
            sample_rate: SR,
            frames: (SECONDS * f64::from(SR)) as u64,
            pre_roll_samples: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            ltc_channels: vec![],
            main_gain_db: 0.0,
            aux: [aux, None],
        }
    }

    fn play(&self, seq: u64, id: &str) {
        self.engine.play(seq);
        self.plays(seq, id);
    }

    fn plays(&self, seq: u64, id: &str) {
        wait_for("playing", || {
            let state = self.engine.state();
            state.seq == seq
                && state.status == Status::Playing
                && state.track_id.as_deref() == Some(id)
        });
    }

    fn slot_ready(&self) {
        wait_for("the slot ready", || {
            self.engine.status().aux[0] == AuxState::Ready
        });
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "waited too long: {what}");
        sleep(Duration::from_millis(2));
    }
}

/// Long enough for a read that should not come to have come.
fn settle() {
    sleep(Duration::from_millis(100));
}

#[test]
fn a_changed_file_is_read_again_when_its_track_is_loaded_again() {
    let rig = rig(&["a"]);
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.play(2, "a");
    rig.change("a");
    rig.engine.load(3, Some(rig.track("a", None)));
    rig.play(4, "a");
    assert_eq!(rig.reads(), ["a", "new a"]);
}

#[test]
fn a_changed_file_is_read_again_after_no_track_was_loaded() {
    let rig = rig(&["a"]);
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.play(2, "a");
    rig.engine.load(3, None);
    rig.change("a");
    rig.engine.load(4, Some(rig.track("a", None)));
    rig.play(5, "a");
    assert_eq!(rig.reads(), ["a", "new a"]);
}

#[test]
fn a_file_that_did_not_change_is_not_read_again() {
    let rig = rig(&["a", "v"]);
    rig.engine.load(1, Some(rig.track("a", Some("v"))));
    rig.slot_ready();
    rig.engine.load(2, Some(rig.track("a", Some("v"))));
    rig.play(3, "a");
    rig.engine.load(4, None);
    rig.engine.load(5, Some(rig.track("a", None)));
    rig.play(6, "a");
    settle();
    assert_eq!(rig.reads(), ["a", "v"]);
}

#[test]
fn a_file_that_is_gone_is_played_from_the_music_kept() {
    let rig = rig(&["a"]);
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.play(2, "a");
    std::fs::remove_file(rig.path("a")).unwrap();
    rig.engine.load(3, Some(rig.track("a", None)));
    rig.play(4, "a");
    assert_eq!(rig.engine.status().problem, None);
}

#[test]
fn edits_of_the_playing_track_do_not_read_its_changed_files() {
    let rig = rig(&["a", "b", "v"]);
    let next = || Some((rig.track("b", None), EndAction::PlayNext));
    rig.engine
        .load_with_next(1, Some(rig.track("a", Some("v"))), next());
    rig.play(2, "a");
    rig.wait_reads(&["a", "b", "v"]);
    settle();
    for file in ["a", "b", "v"] {
        rig.change(file);
    }
    let resume = |position_samples| {
        Some(Resume {
            position_samples,
            play: true,
        })
    };
    let retimed = TrackSpec {
        offset_frames: 30,
        ..rig.track("a", Some("v"))
    };
    rig.engine.edit(3, retimed.clone(), next(), resume(4_800));
    rig.plays(3, "a");
    let longer_pre_roll = TrackSpec {
        pre_roll_samples: 4_800,
        ..retimed.clone()
    };
    rig.engine
        .edit(5, longer_pre_roll.clone(), next(), resume(9_600));
    rig.plays(5, "a");
    let without_slot = TrackSpec {
        aux: [None, None],
        ..longer_pre_roll
    };
    rig.engine.edit(7, without_slot, next(), resume(9_600));
    rig.plays(7, "a");
    rig.engine.set_slot_mix("a", [SlotMix::default(); 3]);
    let next_retimed = TrackSpec {
        offset_frames: 30,
        ..rig.track("b", None)
    };
    rig.engine.set_next(Some(next_retimed), EndAction::PlayNext);
    settle();
    assert_eq!(rig.reads(), ["a", "b", "v"]);
    assert_eq!(rig.engine.state().status, Status::Playing);
    // On to the next track with the music read ahead.
    rig.engine.seek(8, (SECONDS * f64::from(SR)) as i64 - 4_800);
    wait_for("the switch", || {
        let state = rig.engine.state();
        state.track_id.as_deref() == Some("b") && state.status == Status::Playing
    });
    settle();
    assert_eq!(rig.reads(), ["a", "b", "v"]);
}

/// The playing track gets the slot that the next one has read ahead; `held` is read no further.
fn slot_of_the_next_added_to_the_playing_track(change: bool, held: &str) -> Rig {
    let rig = rig(&["a", "b", "w"]);
    let next = || Some((rig.track("b", Some("w")), EndAction::PlayNext));
    rig.engine
        .load_with_next(1, Some(rig.track("a", None)), next());
    rig.play(2, "a");
    rig.wait_reads(&["a", "b", "w"]);
    settle();
    if change {
        rig.change("w");
    }
    rig.reads.held.lock().unwrap().insert(held.into());
    let resume = Resume {
        position_samples: 4_800,
        play: true,
    };
    rig.engine
        .edit(3, rig.track("a", Some("w")), next(), Some(resume));
    rig.plays(3, "a");
    settle();
    rig
}

#[test]
fn a_changed_file_added_to_a_slot_is_not_taken_from_the_next_track() {
    let rig = slot_of_the_next_added_to_the_playing_track(true, "new w");
    assert_ne!(rig.engine.status().aux[0], AuxState::Ready);
    rig.reads.held.lock().unwrap().clear();
    rig.slot_ready();
}

#[test]
fn a_file_added_to_a_slot_is_taken_from_the_next_track() {
    let rig = slot_of_the_next_added_to_the_playing_track(false, "w");
    assert_eq!(rig.engine.status().aux[0], AuxState::Ready);
}

#[test]
fn a_read_of_the_old_file_is_given_up_when_the_track_is_loaded_again() {
    let rig = rig(&["a"]);
    rig.reads.held.lock().unwrap().insert("a".into());
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.wait_reads(&["a"]);
    rig.change("a");
    rig.engine.load(2, Some(rig.track("a", None)));
    rig.play(3, "a");
    assert_eq!(rig.reads(), ["a", "new a"]);
}

#[test]
fn a_changed_file_read_ahead_is_read_again_when_its_track_is_loaded() {
    let rig = rig(&["a", "b", "w"]);
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.engine
        .set_next(Some(rig.track("b", Some("w"))), EndAction::PlayNext);
    rig.wait_reads(&["a", "b", "w"]);
    settle();
    rig.change("b");
    rig.change("w");
    rig.engine.load(2, Some(rig.track("b", Some("w"))));
    rig.play(3, "b");
    rig.slot_ready();
    assert_eq!(rig.reads(), ["a", "b", "new b", "new w", "w"]);
}

#[test]
fn a_read_ahead_of_the_old_file_is_given_up_when_its_track_is_loaded() {
    let rig = rig(&["a", "b"]);
    rig.reads.held.lock().unwrap().insert("b".into());
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.engine
        .set_next(Some(rig.track("b", None)), EndAction::PlayNext);
    rig.wait_reads(&["a", "b"]);
    rig.change("b");
    rig.engine.load(2, Some(rig.track("b", None)));
    rig.play(3, "b");
    assert_eq!(rig.reads(), ["a", "b", "new b"]);
}

#[test]
fn a_next_track_on_the_changed_file_of_the_current_one_reads_it() {
    let rig = rig(&["a"]);
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.play(2, "a");
    rig.change("a");
    let again = TrackSpec {
        id: "again".into(),
        ..rig.track("a", None)
    };
    rig.engine.set_next(Some(again), EndAction::PlayNext);
    rig.wait_reads(&["a", "new a"]);
    assert_eq!(rig.engine.state().status, Status::Playing);
}

#[test]
fn a_changed_file_is_read_again_when_its_track_is_next_again() {
    let rig = rig(&["a", "b", "w"]);
    let b = || Some(rig.track("b", Some("w")));
    rig.engine.load(1, Some(rig.track("a", None)));
    rig.engine.set_next(b(), EndAction::PlayNext);
    rig.play(2, "a");
    rig.wait_reads(&["a", "b", "w"]);
    settle();
    rig.engine.set_next(b(), EndAction::Stop);
    rig.change("b");
    rig.change("w");
    rig.engine.set_next(b(), EndAction::PlayNext);
    wait_for("the next track read again", || rig.reads().len() == 5);
    assert_eq!(rig.reads(), ["a", "b", "new b", "new w", "w"]);
    assert_eq!(rig.engine.state().status, Status::Playing);
}

#[test]
fn a_changed_file_in_slot_2_is_read_again_when_its_track_is_loaded_again() {
    let rig = rig(&["a", "v"]);
    rig.engine.load(1, Some(rig.track("a", Some("v"))));
    rig.slot_ready();
    rig.change("v");
    rig.engine.load(2, Some(rig.track("a", Some("v"))));
    rig.wait_reads(&["a", "new v", "v"]);
}

/// The app edits the track to have no music while it reads the files again.
#[test]
fn a_project_opened_again_reads_each_changed_file_once() {
    let rig = rig(&["a", "v"]);
    rig.engine.load(1, Some(rig.track("a", Some("v"))));
    rig.slot_ready();
    rig.change("a");
    rig.change("v");
    let unread = TrackSpec {
        media: None,
        frames: 0,
        ..rig.track("a", Some("v"))
    };
    rig.engine.edit(2, unread, None, None);
    rig.engine.edit(3, rig.track("a", Some("v")), None, None);
    rig.play(4, "a");
    wait_for("the slot read again", || rig.reads().len() == 4);
    settle();
    assert_eq!(rig.reads(), ["a", "new a", "new v", "v"]);
}

#[test]
fn a_slot_whose_file_was_missing_is_read_when_its_track_is_loaded_again() {
    let rig = rig(&["a"]);
    rig.engine.load(1, Some(rig.track("a", Some("v"))));
    wait_for("the slot failed", || {
        matches!(rig.engine.status().aux[0], AuxState::Failed(_))
    });
    rig.write("v", "v");
    rig.engine.load(2, Some(rig.track("a", Some("v"))));
    rig.slot_ready();
}

/// What `media_analyze` gives for the file now.
fn stamp(rig: &Rig, file: &str) -> (PathBuf, FileStamp) {
    let path = rig.path(file);
    let stamp = FileStamp::of(&path).unwrap();
    (path, stamp)
}

fn files(rig: &Rig) -> Vec<Option<(PathBuf, FileStamp)>> {
    let status = rig.engine.status();
    let [music, two, _] = status.files;
    [music, two, status.next_file]
        .map(|file| file.map(|file| (file.path, file.stamp)))
        .into()
}

#[test]
fn the_status_says_which_version_of_each_file_is_played() {
    let rig = rig(&["a", "v", "b"]);
    rig.engine.load(1, Some(rig.track("a", Some("v"))));
    rig.engine
        .set_next(Some(rig.track("b", None)), EndAction::PlayNext);
    let old = ["a", "v", "b"].map(|file| Some(stamp(&rig, file)));
    wait_for("the files read", || files(&rig) == old);
    for file in ["a", "v", "b"] {
        rig.change(file);
    }
    settle();
    assert_eq!(files(&rig), old, "nothing was read again yet");
    rig.engine.load(2, Some(rig.track("a", Some("v"))));
    rig.engine
        .set_next(Some(rig.track("b", None)), EndAction::PlayNext);
    let new = ["a", "v", "b"].map(|file| Some(stamp(&rig, file)));
    wait_for("the new files read", || files(&rig) == new);
    rig.engine.load(3, None);
    wait_for("nothing loaded", || files(&rig) == [None, None, None]);
}

#[test]
fn a_file_that_is_gone_keeps_the_stamp_of_the_music_kept() {
    let rig = rig(&["a"]);
    rig.engine.load(1, Some(rig.track("a", None)));
    let read = Some(stamp(&rig, "a"));
    wait_for("the file read", || files(&rig)[0] == read);
    std::fs::remove_file(rig.path("a")).unwrap();
    rig.engine.load(2, Some(rig.track("a", None)));
    rig.play(3, "a");
    assert_eq!(files(&rig)[0], read);
}
