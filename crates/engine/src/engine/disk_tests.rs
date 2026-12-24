//! A drive that hangs, as one on the network can: the control thread goes on without its answer.

use std::sync::atomic::AtomicUsize;
use std::sync::Condvar;

use super::report_tests::control_on_hand;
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
