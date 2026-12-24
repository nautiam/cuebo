//! A drive that hangs, as one on the network can: the control thread goes on without its answer.

use std::sync::atomic::AtomicUsize;
use std::sync::Condvar;

use super::report_tests::{control_on_hand, Told};
use super::*;

#[derive(Default)]
struct Drive {
    hangs: Mutex<bool>,
    wakes: Condvar,
    asked: AtomicUsize,
}

impl Drive {
    fn hang(&self, hangs: bool) {
        *lock(&self.hangs) = hangs;
        self.wakes.notify_all();
    }

    fn look(&self, source: &Source, rate: u32) -> Option<CacheKey> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let hangs = lock(&self.hangs);
        drop(self.wakes.wait_while(hangs, |hangs| *hangs).unwrap());
        CacheKey::of(&source.path, &source.ltc, rate).ok()
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

const RATE: u32 = 48_000;

fn silence() -> Music {
    let channel = vec![0.0; RATE as usize].into_boxed_slice();
    Media {
        sample_rate: RATE,
        left: channel.clone(),
        right: channel,
    }
    .into()
}

/// A track that is loaded, its music kept, whose file on `drive` changed since it was read.
fn changed_on(drive: &Arc<Drive>, path: &Path) -> (Control, Renderer, TrackSpec) {
    std::fs::write(path, "old").unwrap();
    let spec = TrackSpec {
        id: "a".into(),
        media: Some(path.into()),
        sample_rate: RATE,
        frames: u64::from(RATE),
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    };
    let (mut control, renderer, _) = control_on_hand();
    let looked = drive.clone();
    control.disk = Disk::new(Box::new(move |source, rate| looked.look(source, rate)));
    control.cache = Some(Cached {
        source: spec.source().unwrap(),
        engine_rate: control.engine_rate,
        file: Arc::new(OnceLock::from(
            CacheKey::of(path, &[], control.engine_rate).ok(),
        )),
        file_rate: RATE,
        media: silence(),
    });
    std::fs::write(path, "changed").unwrap();
    (control, renderer, spec)
}

/// Runs `test` on a thread, as a control thread that waits for the drive never comes back.
fn comes_back(drive: &Drive, test: impl FnOnce() + Send + 'static) {
    let (done, came) = mpsc::channel();
    let thread = thread::spawn(move || {
        test();
        let _ = done.send(());
    });
    let came = came.recv_timeout(Duration::from_secs(20));
    drive.hang(false);
    let ended = thread.join();
    assert_ne!(came, Err(RecvTimeoutError::Timeout), "held by the drive");
    ended.unwrap();
}

#[test]
fn a_drive_that_hangs_holds_no_command() {
    let drive = Arc::new(Drive::default());
    let hung = drive.clone();
    comes_back(&drive, move || {
        let dir = tempfile::tempdir().unwrap();
        let (mut control, _renderer, spec) = changed_on(&hung, &dir.path().join("a"));
        hung.hang(true);
        for seq in 1..=20 {
            control.handle(Message::Load(seq, Some(spec.clone()), None));
            control.handle(Message::Play(100 + seq));
            assert!(control.cache.is_some(), "the music kept plays on");
        }
        control.handle(Message::Pause(200, Instant::now()));
        assert_eq!(control.sent_seq, 200);
        // Any that were left to it would be asked now.
        hung.hang(false);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(hung.asked(), 1, "a load asks no more while the drive hangs");
    });
}

#[test]
fn an_answer_that_comes_late_changes_nothing_and_the_next_load_asks_again() {
    let drive = Arc::new(Drive::default());
    let hung = drive.clone();
    comes_back(&drive, move || {
        let dir = tempfile::tempdir().unwrap();
        let (mut control, _renderer, spec) = changed_on(&hung, &dir.path().join("a"));
        hung.hang(true);
        control.handle(Message::Load(1, Some(spec.clone()), None));
        control.handle(Message::Play(2));
        hung.hang(false);
        thread::sleep(Duration::from_millis(50));
        control.tick();
        assert!(control.cache.is_some() && control.loading.is_none());
        let until = Instant::now() + Duration::from_secs(10);
        while control.cache.is_some() && Instant::now() < until {
            control.handle(Message::Load(3, Some(spec.clone()), None));
        }
        assert!(control.cache.is_none() && control.loading.is_some());
    });
}

/// Each question to a slow drive is answered this late: in time, were it the only one.
const SLOW: Duration = Duration::from_millis(150);

/// `id` with music and both slots, each a file of its own in `dir`.
fn full(id: &str, dir: &Path) -> TrackSpec {
    let file = |name: String| {
        let path = dir.join(name);
        if !path.exists() {
            std::fs::write(&path, "read").unwrap();
        }
        path
    };
    let slot = |n| {
        Some(AuxSpec {
            path: file(format!("{id}{n}")),
            mix: SlotMix::default(),
        })
    };
    TrackSpec {
        id: id.into(),
        media: Some(file(id.into())),
        sample_rate: RATE,
        frames: u64::from(RATE),
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [slot(2), slot(3)],
    }
}

/// `a` is loaded and `b` is next, all their files read, from a drive that is slow from now on;
/// and how many questions it was asked since.
fn on_a_slow_drive(dir: &Path) -> (Control, Renderer, Told, Arc<AtomicUsize>) {
    let (mut control, renderer, told) = control_on_hand();
    let (a, b) = (full("a", dir), full("b", dir));
    let read = |path: &Path| Arc::new(OnceLock::from(CacheKey::of(path, &[], RATE).ok()));
    let cached = |spec: &TrackSpec| Cached {
        source: spec.source().unwrap(),
        engine_rate: RATE,
        file: read(spec.media.as_deref().unwrap()),
        file_rate: RATE,
        media: silence(),
    };
    let slots = |spec: &TrackSpec| {
        spec.aux.each_ref().map(|aux| {
            let path = &aux.as_ref().unwrap().path;
            let mut aux = Aux::new(path.clone(), RATE);
            aux.file = read(path);
            aux.state = AuxState::Ready;
            aux.music = Some(silence());
            Some(aux)
        })
    };
    control.cache = Some(cached(&a));
    control.aux = slots(&a);
    control.handle(Message::Load(1, Some(a), None));
    control.spare = Some(cached(&b));
    control.spare_aux = slots(&b).into_iter().flatten().collect();
    control.handle(Message::Next(Some(b), EndAction::PlayNext));
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    control.disk = Disk::new(Box::new(move |source, rate| {
        count.fetch_add(1, Ordering::SeqCst);
        thread::sleep(SLOW);
        CacheKey::of(&source.path, &source.ltc, rate).ok()
    }));
    (control, renderer, told, asked)
}

#[test]
fn a_load_waits_for_a_slow_drive_once_not_for_each_file() {
    let dir = tempfile::tempdir().unwrap();
    for next in ["b", "a"] {
        let (mut control, _renderer, _, asked) = on_a_slow_drive(dir.path());
        let next = Box::new((full(next, dir.path()), EndAction::PlayNext));
        let from = Instant::now();
        control.handle(Message::Load(3, Some(full("a", dir.path())), Some(next)));
        let took = from.elapsed();
        // By the count, as a slow machine takes longer: one answered, one given up on.
        let first = asked.load(Ordering::SeqCst);
        assert!((1..=2).contains(&first), "{first} questions, {took:?}");
        // Any late answer is in by then.
        thread::sleep(SLOW * 2);
        control.handle(Message::Load(4, Some(full("a", dir.path())), None));
        assert!(asked.load(Ordering::SeqCst) > first, "the next asks again");
    }
}

/// How long a pause takes that is pressed just after another next track was chosen.
fn pause_after_another_next(dir: &Path) -> Duration {
    let (mut control, mut renderer, told, _) = on_a_slow_drive(dir);
    let messages = control.messages.clone();
    let next = Message::Next(Some(full("c", dir)), EndAction::PlayNext);
    let person = thread::spawn(move || {
        let mut heard = |seq, status| {
            let end = Instant::now() + Duration::from_secs(10);
            let mut out = vec![0.0; 2 * 48];
            while !(lock(&told).last()).is_some_and(|at| at.seq == seq && at.status == status)
                && Instant::now() < end
            {
                renderer.render(&mut out, 1_000_000_000);
                thread::sleep(Duration::from_millis(1));
            }
        };
        messages.send(Message::Play(2)).unwrap();
        heard(2, Status::Playing);
        let pressed = Instant::now();
        messages.send(next).unwrap();
        messages.send(Message::Pause(3, pressed)).unwrap();
        heard(3, Status::Paused);
        let took = pressed.elapsed();
        messages.send(Message::Shutdown).unwrap();
        took
    });
    control.run();
    person.join().unwrap()
}

#[test]
fn a_pause_just_after_another_next_track_waits_for_a_slow_drive_once() {
    // An answer for each of the three files `b` had takes three times `SLOW`.
    let most = SLOW * 5 / 2;
    let dir = tempfile::tempdir().unwrap();
    // A machine that holds one run back seldom holds three.
    let mut took = vec![];
    while took.len() < 3 && took.last().is_none_or(|last| *last >= most) {
        took.push(pause_after_another_next(dir.path()));
    }
    assert!(took.last().unwrap() < &most, "{took:?}");
}

#[test]
fn an_answer_that_comes_once_the_command_has_no_time_left_does_not_stop_the_next_from_asking() {
    let drive = Arc::new(Drive::default());
    let looked = drive.clone();
    let mut disk = Disk::new(Box::new(move |source, rate| looked.look(source, rate)));
    let file = tempfile::NamedTempFile::new().unwrap();
    let source = Source {
        path: file.path().into(),
        ltc: vec![],
    };
    drive.hang(true);
    assert!(disk.look(&source, RATE).is_none());
    drive.hang(false);
    thread::sleep(Duration::from_millis(50));
    assert!(disk.look(&source, RATE).is_none());
    thread::sleep(Duration::from_millis(50));
    assert_eq!(drive.asked(), 1, "no time is left to ask in");
    let until = Instant::now() + Duration::from_secs(10);
    let answered = std::iter::repeat_with(|| {
        disk.new_command();
        disk.look(&source, RATE)
    });
    assert!(answered
        .take_while(|_| Instant::now() < until)
        .any(|answer| answer.is_some()));
}

/// The files whose music is kept: of the track loaded, and the music of the next one.
fn kept(control: &Control) -> Vec<Held> {
    let next = control.next.as_ref().and_then(|next| next.cached.as_ref());
    let music = [&control.cache, &control.spare].into_iter().flatten();
    let slots = control.aux.iter().flatten().map(Aux::held);
    music.chain(next).map(Cached::held).chain(slots).collect()
}

/// How many loads of `a`, with `b` next if `with_next`, it takes to see that `changed` did, on
/// a drive that takes `takes` ms to tell of a file. None when it is never seen.
fn loads_to_see(changed: &str, with_next: bool, takes: fn(&str) -> u64) -> Option<u64> {
    let dir = tempfile::tempdir().unwrap();
    let (mut control, _renderer, _, _) = on_a_slow_drive(dir.path());
    if !with_next {
        control.disk = Disk::new(Box::new(|_, _| None));
        control.handle(Message::Next(None, EndAction::Stop));
        control.spare = None;
        control.spare_aux.clear();
    }
    control.disk = Disk::new(Box::new(move |source, rate| {
        let name = source.path.file_name().unwrap().to_string_lossy();
        thread::sleep(Duration::from_millis(takes(&name)));
        CacheKey::of(&source.path, &source.ltc, rate).ok()
    }));
    let path = dir.path().join(changed);
    let mut held = kept(&control).into_iter();
    let (_, _, read) = held.find(|(source, _, _)| source.path == path).unwrap();
    let mut load = |seq: u64| {
        let spec = full("a", dir.path());
        control.handle(Message::Load(seq, Some(spec), None));
        if with_next {
            let next = full("b", dir.path());
            control.handle(Message::Next(Some(next), EndAction::PlayNext));
            // Read again after each load, as its thread does.
            for aux in control
                .next
                .iter()
                .flat_map(|next| next.aux.iter().flatten())
            {
                let _ = aux.file.set(CacheKey::of(&aux.path, &[], RATE).ok());
            }
        }
        // The one given up on is answered before the next load.
        if std::mem::take(&mut control.disk.late) {
            let _ = control.disk.answers.recv();
        }
        (kept(&control).iter()).any(|(_, _, file)| Arc::ptr_eq(file, &read))
    };
    // Every file had its turn before.
    assert!((10..15).all(&mut load));
    std::fs::write(&path, "another").unwrap();
    (1..=20).find(|loads| !load(20 + loads))
}

#[test]
fn every_file_of_a_track_is_seen_to_have_changed_on_an_evenly_slow_drive() {
    for changed in ["a", "a2", "a3"] {
        let loads = loads_to_see(changed, false, |_| 150);
        assert!(loads.is_some(), "{changed} at 150 ms");
    }
    let loads = loads_to_see("a3", false, |_| 80);
    assert!(loads.is_some(), "a3 at 80 ms");
}

#[test]
fn a_slow_drive_tells_of_every_file_with_a_next_track_too() {
    for changed in ["a3", "b"] {
        let loads = loads_to_see(changed, true, |_| 110);
        assert!(loads.is_some(), "{changed}");
    }
}

#[test]
fn a_file_the_drive_never_tells_of_in_time_does_not_hide_the_others() {
    for changed in ["a", "a3"] {
        let loads = loads_to_see(changed, false, |name| if name == "a2" { 240 } else { 120 });
        assert!(loads.is_some(), "{changed}");
    }
}
