//! A next track sent while its music is decoded again, as after a device of another rate.

use super::report_tests::control_on_hand;
use super::*;

fn spec(id: &str, frames: u64) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: 48_000,
        frames,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn media(frames: u64) -> Music {
    Media {
        sample_rate: 48_000,
        left: vec![0.0; frames as usize].into_boxed_slice(),
        right: vec![0.0; frames as usize].into_boxed_slice(),
    }
    .into()
}

/// "a" plays into "b", sent as a Next whose music comes, with `end`; the core switches into "b"
/// before its music is sent again.
pub(super) fn switched_into_coming_b(end: EndAction) -> (Control, Renderer) {
    let (mut control, renderer) = switched_into_b(end, false);
    let number = control.nexts.back().unwrap().number;
    // As the decode's end does: the Next goes again, now with its music.
    control.next.as_mut().unwrap().cached = cached(&control, &spec("b", 96_000));
    control.send_next();
    assert!(control
        .nexts
        .back()
        .is_some_and(|sent| sent.number > number && !sent.coming));
    (control, renderer)
}

fn cached(control: &Control, spec: &TrackSpec) -> Option<Cached> {
    let frames = to_engine(spec.frames as i64, spec.sample_rate, control.engine_rate);
    Some(Cached {
        source: spec.source().unwrap(),
        engine_rate: control.engine_rate,
        file: Default::default(),
        file_rate: spec.sample_rate,
        media: media(frames as u64),
    })
}

/// "a" plays into "b", sent with its music or, without, as coming; that switch is not followed yet.
pub(super) fn switched_into_b(end: EndAction, with_music: bool) -> (Control, Renderer) {
    switched_into(spec("b", 96_000), end, with_music)
}

fn switched_into(b: TrackSpec, end: EndAction, with_music: bool) -> (Control, Renderer) {
    let (mut control, mut renderer, _) = control_on_hand();
    // This core counts from its own first command, not from those the silent clock got.
    control.commands_sent = 0;
    let mut out = vec![0.0; 2 * 480];
    let a = spec("a", 24_000);
    let view = control.view_for(&a);
    control.spec = Some(a);
    control.view = Some(view.clone());
    control.send_load(Some(view), Some(media(24_000)), true);
    control.send(Command::Play { seq: 2 });
    let cached = cached(&control, &b).filter(|_| with_music);
    control.next = Some(NextTrack {
        spec: b,
        end,
        kept: None,
        cached,
        loading: None,
        problem: None,
        from: None,
        aux: [None, None],
        again: true,
    });
    control.send_next();
    assert!(control
        .nexts
        .back()
        .is_some_and(|sent| sent.coming != with_music));
    let epoch = control.epoch;
    let mut render = |renderer: &mut Renderer| {
        renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
    };
    render(&mut renderer);
    control.report();
    let number = control.nexts.back().unwrap().number;
    for _ in 0..100 {
        render(&mut renderer);
        if control.link.shared.read().loads == number {
            break;
        }
    }
    render(&mut renderer);
    assert_eq!(
        control.link.shared.read().loads,
        number,
        "never moved on to b"
    );
    (control, renderer)
}

#[derive(Debug, Default, PartialEq)]
struct Sent {
    loads: usize,
    plays: usize,
    attaches: usize,
    cleared_nexts: usize,
}

fn sent(renderer: &mut Renderer) -> Sent {
    let mut sent = Sent::default();
    while let Some(command) = renderer.commands.try_pop() {
        match command {
            Command::Load { .. } => sent.loads += 1,
            Command::Play { .. } => sent.plays += 1,
            Command::Attach { .. } => sent.attaches += 1,
            Command::Next { track: None, .. } => sent.cleared_nexts += 1,
            _ => {}
        }
    }
    sent
}

/// The core runs on into "b" in silence; music decoded before that switch is followed must join
/// it where it is, not load "b" again from its start.
#[test]
fn music_ready_before_a_coming_next_is_followed_joins_the_core_where_it_is() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    assert!(
        control.link.shared.read().snapshot.position > 0,
        "b at its start"
    );
    let _ = sent(&mut renderer);
    control.report();
    let expected = Sent {
        attaches: 1,
        cleared_nexts: 1,
        ..Sent::default()
    };
    assert_eq!(sent(&mut renderer), expected);
}

/// Advanced to, "b" stands at its start: its music is loaded there, and nothing plays it.
#[test]
fn music_ready_before_a_coming_next_that_stands_is_followed_is_loaded_without_a_play() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::Advance);
    let applied = control.link.shared.read();
    assert_eq!(
        (applied.snapshot.status, applied.snapshot.position),
        (Status::Stopped, 0)
    );
    let _ = sent(&mut renderer);
    control.report();
    let got = sent(&mut renderer);
    assert_eq!((got.loads, got.plays, got.attaches), (1, 0, 0), "{got:?}");
}

pub(super) fn render(control: &Control, renderer: &mut Renderer) {
    renderer.render(
        &mut [0.0; 2 * 480],
        control.epoch.elapsed().as_nanos() as u64,
    );
}

/// Paused in "b" before that switch is followed: where, once the core has taken it.
fn paused_in_b(control: &mut Control, renderer: &mut Renderer) -> i64 {
    control.handle(Message::Pause(3, Instant::now()));
    render(control, renderer);
    let paused = control.link.shared.read().snapshot;
    assert_eq!(paused.status, Status::Paused);
    assert!(paused.position > 0, "b at its start");
    paused.position
}

fn assert_stands_at(at: i64, control: &Control, renderer: &mut Renderer) {
    render(control, renderer);
    let now = control.link.shared.read().snapshot;
    assert_eq!((now.status, now.position), (Status::Paused, at));
    assert!(control.music_sent, "b without its music");
}

fn loading(id: u64, spec: &TrackSpec) -> Option<Loading> {
    Some(Loading {
        id,
        source: spec.source().unwrap(),
        engine_rate: 48_000,
        file: Default::default(),
        cancel: Arc::default(),
    })
}

/// The music of "b" is not in yet.
fn decoding_b(control: &mut Control) {
    let next = control.next.as_mut().unwrap();
    next.cached = None;
    next.loading = loading(7, &next.spec);
}

fn b_decoded(control: &mut Control) {
    let info = MediaInfo {
        sample_rate: 48_000,
        channels: 2,
        frames: 96_000,
    };
    control.current_loaded(7, Ok((media(96_000), info)));
}

#[test]
fn a_pause_before_a_coming_next_is_followed_holds_when_its_music_is_ready() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    let at = paused_in_b(&mut control, &mut renderer);
    control.report();
    assert_stands_at(at, &control, &mut renderer);
}

#[test]
fn a_pause_before_a_coming_next_is_followed_holds_when_its_music_comes_later() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    decoding_b(&mut control);
    let at = paused_in_b(&mut control, &mut renderer);
    control.report();
    b_decoded(&mut control);
    assert_stands_at(at, &control, &mut renderer);
}

/// The music of "a" was still decoded again when "b" began: a play then waits for it.
fn play_waits_for_a(control: &mut Control) {
    control.loading = loading(5, control.spec.as_ref().unwrap());
    control.handle(Message::Play(4));
    assert_eq!(control.waiting_play, Some(4));
}

fn assert_plays_on_from(at: i64, control: &Control, renderer: &mut Renderer) {
    render(control, renderer);
    let now = control.link.shared.read().snapshot;
    assert_eq!(
        (now.status, now.position, now.seq),
        (Status::Playing, at + 480, 4)
    );
    assert!(control.music_sent, "b without its music");
}

#[test]
fn a_pause_then_a_play_before_a_coming_next_is_followed_plays_on_with_its_music() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    let at = paused_in_b(&mut control, &mut renderer);
    play_waits_for_a(&mut control);
    control.report();
    assert_plays_on_from(at, &control, &mut renderer);
}

#[test]
fn a_pause_then_a_play_before_a_coming_next_is_followed_plays_on_once_its_music_comes() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    decoding_b(&mut control);
    let at = paused_in_b(&mut control, &mut renderer);
    play_waits_for_a(&mut control);
    control.report();
    b_decoded(&mut control);
    assert_plays_on_from(at, &control, &mut renderer);
}

/// Followed with the pause still on its way, the core seems to run on: the play goes after it.
#[test]
fn a_play_after_a_pause_the_core_has_not_taken_is_sent_when_a_coming_next_is_followed() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    let at = control.link.shared.read().snapshot.position;
    control.handle(Message::Pause(3, Instant::now()));
    play_waits_for_a(&mut control);
    control.report();
    assert_plays_on_from(at, &control, &mut renderer);
}

/// The core has no music of "b" to play yet: it leaves that play aside, paused.
#[test]
fn a_pause_and_a_play_the_core_has_not_taken_play_on_when_a_coming_next_is_followed() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    let at = control.link.shared.read().snapshot.position;
    control.handle(Message::Pause(3, Instant::now()));
    control.handle(Message::Play(4));
    control.report();
    assert_plays_on_from(at, &control, &mut renderer);
}

#[test]
fn a_play_the_core_has_not_taken_goes_on_from_the_pause_when_a_coming_next_is_followed() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    let at = paused_in_b(&mut control, &mut renderer);
    control.handle(Message::Play(4));
    control.report();
    assert_plays_on_from(at, &control, &mut renderer);
}

#[test]
fn a_seek_the_core_has_not_taken_is_kept_when_a_coming_next_is_followed() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    paused_in_b(&mut control, &mut renderer);
    control.handle(Message::Seek(4, 30_000, 1));
    control.report();
    assert_stands_at(30_000, &control, &mut renderer);
}

#[test]
fn a_pause_then_a_play_before_a_next_with_its_music_is_followed_plays_on() {
    let (mut control, mut renderer) = switched_into_b(EndAction::PlayNext, true);
    let at = paused_in_b(&mut control, &mut renderer);
    play_waits_for_a(&mut control);
    control.report();
    assert_plays_on_from(at, &control, &mut renderer);
}

fn assert_is(want: (Status, i64, u64), control: &Control, renderer: &mut Renderer) {
    render(control, renderer);
    let now = control.link.shared.read().snapshot;
    assert_eq!((now.status, now.position, now.seq), want);
    assert_eq!(control.spec.as_ref().map(|spec| &*spec.id), Some("b"));
    assert!(control.music_sent, "b without its music");
}

#[test]
fn a_play_in_a_track_advanced_to_plays_it_while_the_track_before_still_loads() {
    for with_music in [true, false] {
        let (mut control, mut renderer) = match with_music {
            true => switched_into_b(EndAction::Advance, true),
            false => switched_into_coming_b(EndAction::Advance),
        };
        control.loading = loading(5, control.spec.as_ref().unwrap());
        control.handle(Message::Play(4));
        control.report();
        assert_is((Status::Playing, 480, 4), &control, &mut renderer);
    }
}

/// The core has no music of "b" yet: a play sent straight to it is left aside.
#[test]
fn a_play_in_a_track_advanced_to_before_its_music_plays_it() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::Advance);
    assert!(control.loading.is_none());
    control.handle(Message::Play(4));
    render(&control, &mut renderer);
    control.report();
    render(&control, &mut renderer);
    let now = control.link.shared.read().snapshot;
    assert_eq!((now.status, now.seq), (Status::Playing, 4));
    assert!(control.music_sent, "b without its music");
}

#[test]
fn a_play_in_a_track_advanced_to_plays_it_once_its_music_comes() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::Advance);
    decoding_b(&mut control);
    control.handle(Message::Play(4));
    control.report();
    b_decoded(&mut control);
    assert_is((Status::Playing, 480, 4), &control, &mut renderer);
}

/// Asked of "a", which has ended since: "b" waits at its start, and the app, which leaves out
/// what is older than its last command, is told so.
#[test]
fn a_play_that_waited_for_the_track_before_is_answered_by_the_track_advanced_to() {
    for with_music in [true, false] {
        let (mut control, mut renderer) = match with_music {
            true => switched_into_b(EndAction::Advance, true),
            false => switched_into_coming_b(EndAction::Advance),
        };
        control.waiting_play = Some(4);
        control.report();
        assert_is((Status::Stopped, 0, 4), &control, &mut renderer);
    }
}

#[test]
fn a_seek_in_a_track_advanced_to_is_kept_when_its_music_comes() {
    for ready in [true, false] {
        let (mut control, mut renderer) = switched_into_coming_b(EndAction::Advance);
        if !ready {
            decoding_b(&mut control);
        }
        control.handle(Message::Seek(4, 30_000, 1));
        render(&control, &mut renderer);
        assert_eq!(control.link.shared.read().snapshot.position, 30_000);
        control.report();
        if !ready {
            b_decoded(&mut control);
        }
        assert_is((Status::Stopped, 30_000, 4), &control, &mut renderer);
    }
}

/// The states of "b" told in answer to the last command.
fn told_of_b(control: &mut Control) -> Arc<Mutex<Vec<(Status, i64)>>> {
    let told: Arc<Mutex<Vec<_>>> = Arc::default();
    let sink = told.clone();
    control.events = Box::new(move |event| match event {
        EngineEvent::Transport(state)
            if state.seq == 4 && state.track_id.as_deref() == Some("b") =>
        {
            sink.lock()
                .unwrap()
                .push((state.status, state.position_samples));
        }
        _ => {}
    });
    told
}

/// Sent for "a" while the core rendered the block that ended it, and taken in "b": the app, told
/// of a move only by a new seq or status, is never told of "b" anywhere but at its start.
#[test]
fn a_seek_in_the_track_before_leaves_the_track_advanced_to_at_its_start() {
    let mut wrong = Vec::new();
    for (with_music, decoding) in [(true, false), (false, false), (false, true)] {
        for taken in [true, false] {
            let (mut control, mut renderer) = match with_music {
                true => switched_into_b(EndAction::Advance, true),
                false => switched_into_coming_b(EndAction::Advance),
            };
            if decoding {
                decoding_b(&mut control);
            }
            let told = told_of_b(&mut control);
            control.sent_seq = 4;
            control.seek_to(20_000);
            if taken {
                render(&control, &mut renderer);
                assert_eq!(control.link.shared.read().snapshot.position, 20_000);
            }
            control.report();
            render(&control, &mut renderer);
            control.report();
            if decoding {
                b_decoded(&mut control);
                render(&control, &mut renderer);
                control.report();
            }
            let told = told.lock().unwrap().clone();
            let now = control.link.shared.read().snapshot;
            assert!(control.music_sent, "b without its music");
            if told != [(Status::Stopped, 0)] || (now.status, now.position) != (Status::Stopped, 0)
            {
                wrong.push((with_music, decoding, taken, told, now.position));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// 1001 samples at 44.1 kHz are 1089.5 at the core's rate: it starts at -1090.
#[test]
fn a_track_put_back_at_its_start_stands_on_the_first_sample_of_its_pre_roll() {
    let b = TrackSpec {
        sample_rate: 44_100,
        pre_roll_samples: 1_001,
        ..spec("b", 96_000)
    };
    let (mut control, mut renderer) = switched_into(b, EndAction::Advance, true);
    assert_eq!(control.link.shared.read().snapshot.position, -1_090);
    let told = told_of_b(&mut control);
    control.sent_seq = 4;
    control.seek_to(20_000);
    render(&control, &mut renderer);
    control.report();
    assert_is((Status::Stopped, -1_090, 4), &control, &mut renderer);
    control.report();
    assert_eq!(*told.lock().unwrap(), [(Status::Stopped, -1_001)]);
}

/// "b" is to play on, but stands: its first decode was not in when "a" ended.
fn stood_in_b() -> (Control, Renderer) {
    let (mut control, renderer) = switched_into_coming_b(EndAction::Advance);
    let sent = control.nexts.front_mut().unwrap();
    (sent.end, sent.coming) = (EndAction::PlayNext, false);
    (control, renderer)
}

#[test]
fn a_seek_in_a_next_track_that_waits_for_its_first_decode_is_where_it_plays_from() {
    for decoding in [false, true] {
        let (mut control, mut renderer) = stood_in_b();
        if decoding {
            decoding_b(&mut control);
        }
        control.handle(Message::Seek(4, 30_000, 1));
        render(&control, &mut renderer);
        control.report();
        if decoding {
            b_decoded(&mut control);
        }
        render(&control, &mut renderer);
        let now = control.link.shared.read().snapshot;
        assert_eq!((now.status, now.seq), (Status::Playing, 4));
        assert!(
            (30_480..=30_960).contains(&now.position),
            "{}",
            now.position
        );
        assert!(control.music_sent, "b without its music");
    }
}

#[test]
fn a_seek_taken_in_the_track_before_is_not_kept_for_the_track_advanced_to() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::Advance);
    control.sent_seq = 4;
    // As after a seek in "a" that the core took there.
    control.seek = Some((control.current, 20_000, 20_000));
    control.report();
    assert_is((Status::Stopped, 0, 4), &control, &mut renderer);
}

/// Played on into before its first decode was in, "b" stands too, until it loads.
#[test]
fn a_seek_taken_in_the_track_before_is_not_kept_for_a_track_played_on_into() {
    let (mut control, mut renderer) = stood_in_b();
    control.sent_seq = 4;
    control.seek = Some((control.current, 20_000, 20_000));
    control.report();
    assert_is((Status::Playing, 480, 4), &control, &mut renderer);
}

/// Taken in "b" with its music, a play sent in that same block plays it: it is not put back.
#[test]
fn a_track_advanced_to_that_plays_already_is_not_put_back_at_its_start() {
    let (mut control, mut renderer) = switched_into_b(EndAction::Advance, true);
    control.sent_seq = 4;
    control.send(Command::Play { seq: 4 });
    render(&control, &mut renderer);
    control.report();
    assert_is((Status::Playing, 960, 4), &control, &mut renderer);
}

/// Slot 2 of "b" is read from the start of "b" until the core takes its music, which comes in
/// far past there: its blocks there come first, as those of slot 1.
#[test]
fn slot_2_of_a_coming_next_is_read_where_its_music_joins() {
    let (mut control, mut renderer) = switched_into_coming_b(EndAction::PlayNext);
    let source = Media {
        sample_rate: 48_000,
        left: vec![0.0; 96_000].into_boxed_slice(),
        right: vec![0.0; 96_000].into_boxed_slice(),
    };
    let window = Window {
        block_frames: 4_800,
        ahead: 9_600,
        ahead_while_building: 9_600,
        behind: 0,
    };
    let streams = control.public.streams.clone();
    let stream = Arc::new(BlockStream::start(Arc::new(source), window, streams).unwrap());
    stream.pin(Some(0));
    let with_aux = |spec: &mut TrackSpec| {
        spec.aux[0] = Some(AuxSpec {
            path: "aux.wav".into(),
            mix: SlotMix::default(),
        });
    };
    for sent in &mut control.nexts {
        with_aux(&mut sent.spec);
        sent.aux[0] = true;
    }
    let next = control.next.as_mut().unwrap();
    with_aux(&mut next.spec);
    let mut aux = Aux::new("aux.wav".into(), 48_000);
    aux.music = Some(Music::Stream(stream.clone()));
    aux.state = AuxState::Ready;
    next.aux[0] = Some(aux);
    for _ in 0..140 {
        render(&control, &mut renderer);
    }
    let at = control.link.shared.read().snapshot.position;
    assert!(at > 60_000 && !stream.holds(at));
    control.report();
    let until = Instant::now() + Duration::from_secs(2);
    while !stream.holds(at) && Instant::now() < until {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(stream.holds(at), "slot 2 not read at {at}");
}

fn streamed(control: &Control) -> Arc<BlockStream> {
    let Music::Memory(source) = media(96_000) else {
        panic!("not held in memory");
    };
    let window = Window {
        block_frames: 4_800,
        ahead: 9_600,
        ahead_while_building: 9_600,
        behind: 0,
    };
    let streams = control.public.streams.clone();
    Arc::new(BlockStream::start(source, window, streams).unwrap())
}

const STREAMED: MediaInfo = MediaInfo {
    sample_rate: 48_000,
    channels: 2,
    frames: 96_000,
};

fn assert_read_at(at: i64, stream: &BlockStream) {
    let until = Instant::now() + Duration::from_secs(2);
    while !stream.holds(at) && Instant::now() < until {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(stream.holds(at), "read from the place before the seek");
}

#[test]
fn music_that_comes_with_a_seek_on_its_way_is_read_from_where_it_goes() {
    let (mut control, _renderer) = switched_into_coming_b(EndAction::PlayNext);
    decoding_b(&mut control);
    control.report();
    control.handle(Message::Seek(3, 72_000, 1));
    let stream = streamed(&control);
    control.current_loaded(7, Ok((Music::Stream(stream.clone()), STREAMED)));
    assert!(control.music_sent, "b without its music");
    assert_read_at(72_000, &stream);
}

fn slot_2_decoding(control: &mut Control) {
    control.report();
    let b = control.spec.as_mut().unwrap();
    b.aux[0] = Some(AuxSpec {
        path: "aux.wav".into(),
        mix: SlotMix::default(),
    });
    let mut aux = Aux::new("aux.wav".into(), 48_000);
    aux.loading = loading(8, b);
    control.aux[0] = Some(aux);
}

#[test]
fn slot_2_that_comes_with_a_seek_on_its_way_is_read_from_where_it_goes() {
    let (mut control, _renderer) = switched_into_b(EndAction::PlayNext, true);
    slot_2_decoding(&mut control);
    control.handle(Message::Seek(3, 72_000, 1));
    let stream = streamed(&control);
    control.loaded(8, Ok((Music::Stream(stream.clone()), STREAMED)));
    assert_read_at(72_000, &stream);
}

#[test]
fn slot_2_moved_with_a_seek_on_its_way_is_read_from_where_it_goes() {
    let (mut control, _renderer) = switched_into_b(EndAction::PlayNext, true);
    slot_2_decoding(&mut control);
    let stream = streamed(&control);
    control.loaded(8, Ok((Music::Stream(stream.clone()), STREAMED)));
    control.handle(Message::Seek(3, 72_000, 1));
    let slot_2 = SlotMix {
        offset_samples: 36_000,
        ..SlotMix::default()
    };
    let id = control.spec.as_ref().unwrap().id.clone();
    control.set_slot_mix(&id, [SlotMix::default(), slot_2, SlotMix::default()], 1);
    assert_read_at(36_000, &stream);
}
