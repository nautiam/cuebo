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
