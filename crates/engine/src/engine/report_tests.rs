//! What the control thread reports while the audio side is half way through a render.

use super::*;

struct NoOutputs;

impl Devices for NoOutputs {
    fn list(&self) -> Vec<DeviceInfo> {
        Vec::new()
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        _: Instant,
        _: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        Err(Problem::NoDevice)
    }
}

pub(super) type Told = Arc<Mutex<Vec<TransportState>>>;

/// A control thread's state, not running, on a link whose renderer the test drives.
pub(super) fn control_on_hand() -> (Control, Renderer, Told) {
    let (messages, inbox) = mpsc::channel();
    let public = Arc::new(Public::new(u64::MAX));
    let status = lock(&public.status).clone();
    let told: Told = Arc::default();
    let sink = told.clone();
    let mut control = Control::new(Parts {
        loader: Arc::new(load_media),
        stream: StreamConfig::in_memory_only(),
        events: Box::new(move |event| {
            if let EngineEvent::Transport(state) = event {
                sink.lock().unwrap().push(state);
            }
        }),
        messages,
        inbox,
        public,
        devices: Arc::new(NoOutputs),
        status,
    });
    let (link, renderer) = Link::new(48_000, 2, 0);
    control.link = link;
    (control, renderer, told)
}

fn told_seqs(told: &Told) -> Vec<u64> {
    told.lock().unwrap().iter().map(|state| state.seq).collect()
}

/// Mid-render the changes are queued before the snapshot is: an older one is never told after
/// them, and the newest is told once the render ends.
#[test]
fn a_snapshot_older_than_the_changes_told_is_not_reported() {
    let (mut control, mut renderer, told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    control.send(Command::ReturnToStart {
        seq: 1,
        enabled: false,
    });
    renderer.render(&mut out, 1_000_000_000);
    control.report();
    let before = control.link.shared.read();
    control.send(Command::ReturnToStart {
        seq: 2,
        enabled: false,
    });
    renderer.render(&mut out, 1_010_000_000);
    let after = control.link.shared.read();
    // As read before this render published.
    renderer.shared.publish(before);
    let heard = Some(Instant::now());
    control.reported_heard = heard;
    control.report();
    assert_eq!(control.reported_heard, heard);
    // A later round that takes no change reads the same old snapshot.
    control.report();
    assert_eq!(told_seqs(&told), [1, 2]);
    assert_eq!(lock(&control.public.state).seq, 1);
    // The render ends, and the audio side renders no more.
    renderer.shared.publish(after);
    control.report();
    assert_eq!(told_seqs(&told), [1, 2]);
    assert_eq!(lock(&control.public.state).seq, 2);
}

/// The end of the track applies no command: its change still outdates the snapshot before it.
#[test]
fn a_snapshot_from_before_the_end_of_the_track_is_not_reported() {
    let (mut control, mut renderer, told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let track = Arc::new(LoadedTrack {
        id: "t".into(),
        media: Some(
            Media {
                sample_rate: 48_000,
                left: vec![0.0; 960].into_boxed_slice(),
                right: vec![0.0; 960].into_boxed_slice(),
            }
            .into(),
        ),
        frames: 960,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [SlotMix::default(); 3],
    });
    control.send(Command::Load {
        seq: 1,
        track: Some(track),
    });
    control.send(Command::Play { seq: 2 });
    let mut before = control.link.shared.read();
    for block in 0..10u64 {
        renderer.render(&mut out, 1_000_000_000 + block * 10_000_000);
        let after = control.link.shared.read();
        if after.snapshot.status == Status::Stopped {
            renderer.shared.publish(before);
            control.report();
            control.report();
            let last = told.lock().unwrap().last().map(|state| state.status);
            assert_eq!(last, Some(Status::Stopped), "{:?}", told.lock().unwrap());
            renderer.shared.publish(after);
            control.report();
            assert_eq!(lock(&control.public.state).status, Status::Stopped);
            return;
        }
        control.report();
        before = after;
    }
    panic!("never reached the end: {:?}", told.lock().unwrap());
}

/// Held at the floor a late reattach left, a chase seeks back a little: told at the seek, not
/// held on the line told before it, as a seek asked for is.
#[test]
fn a_chase_seek_back_right_after_a_reattach_is_told_where_it_went() {
    let (mut control, mut renderer, _) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let frames = 48_000 * 5;
    let track = Arc::new(LoadedTrack {
        id: "t".into(),
        media: Some(
            Media {
                sample_rate: 48_000,
                left: vec![0.0; frames].into_boxed_slice(),
                right: vec![0.0; frames].into_boxed_slice(),
            }
            .into(),
        ),
        frames: frames as _,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [SlotMix::default(); 3],
    });
    control.send(Command::Load {
        seq: 1,
        track: Some(track),
    });
    control.send(Command::Play { seq: 2 });
    let epoch = control.epoch;
    // A block of 10 ms every 10 ms: the playhead runs as the clock does.
    let mut render = |renderer: &mut Renderer, control: &mut Control| {
        thread::sleep(Duration::from_millis(10));
        renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
        control.report();
        lock(&control.public.state).clone()
    };
    let mut state = render(&mut renderer, &mut control);
    for _ in 0..20 {
        state = render(&mut renderer, &mut control);
    }
    assert_eq!(state.status, Status::Playing);
    // Ahead of the playhead, as a reattach whose new core renders late leaves it; far from the
    // 50 ms the floor holds within, so a late sleep here still finds it held.
    let floor = state.position_samples + 1_800;
    control.attach_floor = Some((state.track_id.clone(), floor));
    let held = render(&mut renderer, &mut control);
    assert_eq!(held.position_samples, floor, "the floor does not hold");
    let target = held.position_samples - 1_200;
    control.chase_seek(target, Instant::now(), 0.0);
    // Rendered at once: the seek lands by when it is heard, so a late render carries it on.
    renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
    control.report();
    let after = lock(&control.public.state).clone();
    assert!(
        after.position_samples < floor,
        "held at {floor} after a seek to {target}: {}",
        after.position_samples
    );
}

/// Loaded again once its music came, the track is queued in changes of both loads: a Pause read
/// on the newer one before the queue is told leaves the older its track.
#[test]
fn a_change_queued_before_the_track_was_loaded_again_is_told_with_its_track() {
    let (mut control, mut renderer, told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let track = Arc::new(LoadedTrack {
        id: "t".into(),
        media: None,
        frames: 960,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [SlotMix::default(); 3],
    });
    let view = || {
        Some(Arc::new(View {
            id: "t".into(),
            rate: 48_000,
            pre_roll: (0, 0),
            frames: (960, 960),
        }))
    };
    control.views.push_back((1, view()));
    control.send(Command::Load {
        seq: 1,
        track: Some(track.clone()),
    });
    renderer.render(&mut out, 1_000_000_000);
    control.report();
    control.send(Command::Play { seq: 2 });
    control.send(Command::Pause { seq: 3 });
    control.views.push_back((2, view()));
    control.send(Command::Load {
        seq: 3,
        track: Some(track),
    });
    renderer.render(&mut out, 1_010_000_000);
    // As a Seek or a Pause reads where the newest track is heard, before the next report.
    let newest = control.link.shared.read().loads;
    assert!(control.view_of(newest).is_some());
    control.report();
    let told = told.lock().unwrap();
    assert!(
        told.iter().all(|state| state.track_id.is_some()),
        "{told:?}"
    );
}

/// Not told again, a change the line told already: the snapshot before it is not told either, as
/// the core has not taken what the line told.
#[test]
fn a_change_told_already_still_outdates_the_snapshot_before_it() {
    let (mut control, mut renderer, told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    control.send(Command::ReturnToStart {
        seq: 1,
        enabled: false,
    });
    renderer.render(&mut out, 1_000_000_000);
    control.report();
    let before = control.link.shared.read();
    // As the line tells a command the standing core has not applied yet.
    control.told_on_line = 3;
    control.send(Command::ReturnToStart {
        seq: 2,
        enabled: false,
    });
    renderer.render(&mut out, 1_010_000_000);
    renderer.shared.publish(before);
    control.report();
    assert_eq!(told_seqs(&told), [1]);
}

/// A page made again counts its seqs from the start: its first change, queued mid-render, is
/// told though an older page was told higher seqs.
#[test]
fn the_first_change_of_a_page_that_counts_its_seqs_again_is_told() {
    let (mut control, mut renderer, told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let mut old_page = lock(&control.public.state).clone();
    old_page.seq = 50;
    control.reported = Some(old_page);
    let before = control.link.shared.read();
    control.send(Command::ReturnToStart {
        seq: 1,
        enabled: true,
    });
    renderer.render(&mut out, 1_000_000_000);
    renderer.shared.publish(before);
    control.report();
    assert_eq!(told_seqs(&told), [1]);
}

/// A Play while the new core a line runs on is not heard yet: the line stands until it is
/// heard, so it is told with when that is, not when it is told.
#[test]
fn a_play_on_a_line_run_on_before_its_core_is_heard_is_told_with_when_it_is_heard() {
    let (mut control, mut renderer, _) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let frames = 48_000 * 5;
    let spec = TrackSpec {
        id: "t".into(),
        media: None,
        sample_rate: 48_000,
        frames: frames as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    };
    let view = control.view_for(&spec);
    control.spec = Some(spec);
    let media = Media {
        sample_rate: 48_000,
        left: vec![0.0; frames].into_boxed_slice(),
        right: vec![0.0; frames].into_boxed_slice(),
    };
    control.view = Some(view.clone());
    control.send_load(Some(view), Some(media.into()), true);
    control.send(Command::Play { seq: 2 });
    let epoch = control.epoch;
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(10));
        renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
        control.report();
    }
    let state = lock(&control.public.state).clone();
    assert_eq!(
        (state.status, state.track_id.as_deref()),
        (Status::Playing, Some("t"))
    );
    let now = Instant::now();
    let position = state.position_samples;
    // Run on from the old core, as an install that runs leaves it.
    control.unheard = Some(Unheard {
        loads: control.current,
        at: now,
        position,
        moving: true,
        lead: Duration::from_millis(100),
        ran: Some((now, position)),
        first: now,
        came: position,
    });
    // The new core has not taken its install: it is not heard.
    control.settled_at = u64::MAX;
    control.turn_unheard_at(None, Some(true), None);
    let heard = control.unheard.unwrap().at;
    control.report();
    let told = lock(&control.public.state).clone();
    let told_at = told.heard_at_unix_ms.unwrap();
    let nanos = heard.duration_since(epoch).as_nanos() as f64;
    let meant = unix_ms_at(nanos, epoch.elapsed(), SystemTime::now()).unwrap();
    assert!(
        (told_at - meant).abs() < 5.0,
        "told heard at {told_at} ms, heard at {meant} ms"
    );
}

/// Played after it was told paused, the state not told again yet: a reopen then does not stand
/// the new core paused, as it does for a transport told paused.
#[test]
fn a_play_applied_before_its_report_is_not_held_as_paused() {
    assert!(held_as_paused(false), "paused, not played again");
    assert!(!held_as_paused(true), "played again");
}

/// Held once it was told paused, played again first or not.
fn held_as_paused(played: bool) -> bool {
    let (mut control, mut renderer, _) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let frames = 48_000;
    let track = Arc::new(LoadedTrack {
        id: "t".into(),
        media: Some(
            Media {
                sample_rate: 48_000,
                left: vec![0.0; frames].into_boxed_slice(),
                right: vec![0.0; frames].into_boxed_slice(),
            }
            .into(),
        ),
        frames: frames as i64,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [SlotMix::default(); 3],
    });
    control.spec = Some(TrackSpec {
        id: "t".into(),
        media: None,
        sample_rate: 48_000,
        frames: frames as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    });
    let view = View {
        id: "t".into(),
        rate: 48_000,
        pre_roll: (0, 0),
        frames: (frames as i64, frames as i64),
    };
    control.views.push_back((1, Some(Arc::new(view))));
    control.send(Command::Load {
        seq: 1,
        track: Some(track),
    });
    control.send(Command::Play { seq: 2 });
    renderer.render(&mut out, 1_000_000_000);
    control.send(Command::Pause { seq: 3 });
    renderer.render(&mut out, 1_010_000_000);
    control.report();
    let shown = lock(&control.public.state).clone();
    assert_eq!(
        (shown.status, shown.track_id.as_deref()),
        (Status::Paused, Some("t"))
    );
    if played {
        control.send(Command::Play { seq: 4 });
        renderer.render(&mut out, 1_020_000_000);
        assert!(control.playing());
    }
    control.hold();
    control.told_paused
}

/// As silent_clock hands back when Silent::start fails.
fn no_silent_clock(control: &mut Control) -> (Option<Output>, Link) {
    control.device_problem = Some(Problem::DeviceOpen(
        "the silent clock could not start: refused".into(),
    ));
    (None, Link::new(SILENT_RATE, SILENT_CHANNELS, 0).0)
}

/// "t", a second long, loaded on the core and rendered once.
fn loaded_t(control: &mut Control, renderer: &mut Renderer, play: bool) {
    let mut out = vec![0.0; 2 * 480];
    let frames = 48_000;
    let track = Arc::new(LoadedTrack {
        id: "t".into(),
        media: Some(
            Media {
                sample_rate: 48_000,
                left: vec![0.0; frames].into_boxed_slice(),
                right: vec![0.0; frames].into_boxed_slice(),
            }
            .into(),
        ),
        frames: frames as i64,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [SlotMix::default(); 3],
    });
    control.spec = Some(TrackSpec {
        id: "t".into(),
        media: None,
        sample_rate: 48_000,
        frames: frames as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    });
    let view = View {
        id: "t".into(),
        rate: 48_000,
        pre_roll: (0, 0),
        frames: (frames as i64, frames as i64),
    };
    control.views.push_back((1, Some(Arc::new(view))));
    control.send(Command::Load {
        seq: 1,
        track: Some(track),
    });
    if play {
        control.send(Command::Play { seq: 2 });
    }
    renderer.render(&mut out, 1_000_000_000);
    control.report();
}

/// Slot 1 lost mid-play and the silent clock would not start: no core renders, so the transport
/// does not stay playing until the operator stops it, and the app is told it stopped.
#[test]
fn a_run_on_with_no_silent_clock_does_not_stay_playing() {
    let (mut control, mut renderer, told) = control_on_hand();
    loaded_t(&mut control, &mut renderer, true);
    assert!(control.playing());
    let before = lock(&control.public.state).clone();
    assert_eq!(before.status, Status::Playing);
    control.run_on(no_silent_clock);
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..3 {
        control.report();
    }
    assert!(!control.playing(), "still playing with no core");
    assert!(control.clock_after.is_none());
    assert_ne!(lock(&control.public.state).status, Status::Playing);
    let last = told.lock().unwrap().last().cloned().expect("nothing told");
    assert_eq!(
        (last.status, last.heard_at_unix_ms, last.play_pending),
        (Status::Paused, None, false)
    );
    assert!(last.seq >= control.sent_seq);
    // Where the run on would have been heard: past what was told, by less than its lead.
    let ran = last.position_samples - before.position_samples;
    assert!((0..48_000 / 5).contains(&ran), "stopped {ran} on");
    assert!(
        matches!(&control.device_problem, Some(Problem::DeviceOpen(why))
            if why.starts_with("the silent clock could not start")),
        "{:?}",
        control.device_problem
    );
}

/// A Play waiting while slot 1 stood is dropped with the run on: the app is not left showing
/// it pending.
#[test]
fn a_run_on_with_no_silent_clock_drops_a_waiting_play() {
    let (mut control, mut renderer, told) = control_on_hand();
    loaded_t(&mut control, &mut renderer, false);
    control.waiting_play = Some(3);
    lock(&control.public.state).play_pending = true;
    control.run_on(no_silent_clock);
    let last = told.lock().unwrap().last().cloned();
    assert_eq!(last.map(|state| state.play_pending), Some(false));
    assert!(!lock(&control.public.state).play_pending);
}

fn short(id: &str) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: 48_000,
        frames: 960,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

/// "a" with "b" next, run on without its music into "b" before the control thread follows;
/// hands back the message with the music of "a", not taken in yet, and the load "b" runs on.
fn ran_on_into_the_next_track(control: &mut Control, renderer: &mut Renderer) -> (Message, u64) {
    control.loader = Arc::new(|_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; 960].into_boxed_slice(),
            right: vec![0.0; 960].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: 48_000,
            channels: 2,
            frames: 960,
        };
        Ok((media, info))
    });
    control.handle(Message::Load(
        1,
        Some(short("a")),
        Some(Box::new((short("b"), EndAction::PlayNext))),
    ));
    let came = loop {
        match control.inbox.recv_timeout(Duration::from_secs(2)) {
            Ok(message @ Message::Loaded { .. }) => break message,
            Ok(_) => {}
            Err(error) => panic!("no music: {error:?}"),
        }
    };
    let seq = control.sent_seq;
    control.send(Command::RunOn { seq });
    let mut out = vec![0.0; 2 * 480];
    let a = control.link.shared.read().loads;
    for block in 0..4u64 {
        renderer.render(&mut out, 1_000_000_000 + block * 10_000_000);
    }
    let ran_on = control.link.shared.read().loads;
    assert_ne!(ran_on, a, "never ran on into the next track");
    (came, ran_on)
}

/// The music of "a" comes after the core ran on into "b", before the control thread followed:
/// it does not bring "a" back.
#[test]
fn music_that_comes_after_the_core_ran_on_into_the_next_track_leaves_it_there() {
    let (mut control, mut renderer, _told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let (came, ran_on) = ran_on_into_the_next_track(&mut control, &mut renderer);
    control.handle(came);
    renderer.render(&mut out, 1_040_000_000);
    let applied = control.link.shared.read();
    assert_eq!(applied.loads, ran_on, "back in {:?}", applied.snapshot);
}

/// Loaded again by the user after the core ran on into "b": its music, decoding on, is taken in.
#[test]
fn a_reload_of_the_track_the_core_ran_on_from_takes_its_music() {
    let (mut control, mut renderer, _told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let (came, _) = ran_on_into_the_next_track(&mut control, &mut renderer);
    control.handle(Message::Load(5, Some(short("a")), None));
    control.handle(came);
    renderer.render(&mut out, 1_040_000_000);
    assert_eq!(
        control.spec.as_ref().map(|spec| spec.id.as_str()),
        Some("a")
    );
    assert!(control.music_sent, "its music was not taken in");
    assert_eq!(control.link.shared.read().loads, control.current);
}

/// Edited by an app that has not heard the core ran on into "b", nor has the control thread.
#[test]
fn an_edit_of_the_track_the_core_ran_on_from_leaves_it_in_the_next() {
    let (mut control, mut renderer, _told) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let (_, ran_on) = ran_on_into_the_next_track(&mut control, &mut renderer);
    let a = TrackSpec {
        ltc_channels: vec![1],
        ..short("a")
    };
    let resume = Resume {
        position_samples: 4_800,
        play: true,
    };
    let number = control.public.seeks.fetch_add(1, Ordering::Relaxed) + 1;
    control.handle(Message::Edit(5, a, None, Some((resume, number))));
    renderer.render(&mut out, 1_040_000_000);
    let applied = control.link.shared.read();
    assert_eq!(applied.loads, ran_on, "back in {:?}", applied.snapshot);
    assert_eq!(control.sent_seq, 5);
    assert!(!control.newer_seek_queued(), "still waits for its seek");
}

/// One change of the app can edit both, and it counts "b" as told once the edit is answered.
#[test]
fn an_edit_of_the_track_the_core_ran_on_from_retimes_the_next_it_brings() {
    let (mut control, mut renderer, _told) = control_on_hand();
    ran_on_into_the_next_track(&mut control, &mut renderer);
    let a = TrackSpec {
        ltc_channels: vec![1],
        ..short("a")
    };
    let b = TrackSpec {
        offset_frames: 1800,
        ..short("b")
    };
    let next = Some(Box::new((b.clone(), EndAction::PlayNext)));
    control.handle(Message::Edit(5, a, next, None));
    assert_eq!(control.spec, Some(b));
}

#[test]
fn an_edit_while_chasing_keeps_the_chase_whatever_its_resume() {
    let (mut control, _renderer, _told) = control_on_hand();
    control.handle(Message::Load(1, Some(short("a")), None));
    control.set_driver(Driver::Chase);
    let a = TrackSpec {
        ltc_channels: vec![1],
        ..short("a")
    };
    let resume = Resume {
        position_samples: 480,
        play: true,
    };
    let number = control.public.seeks.fetch_add(1, Ordering::Relaxed) + 1;
    control.handle(Message::Edit(3, a.clone(), None, Some((resume, number))));
    assert_eq!(control.driver, Driver::Chase);
    assert_eq!(control.spec, Some(a));
    assert!(!control.newer_seek_queued(), "still waits for its seek");
}
