//! A new length told as the core reaches the end of a track, or goes on to the next one.

use super::ltc_feed_tests::{media, spec};
use super::report_tests::control_on_hand;
use super::*;

const TOLD: u64 = 48_000;

fn render(control: &Control, renderer: &mut Renderer) -> Snapshot {
    let at = control.epoch.elapsed().as_nanos() as u64;
    renderer.render(&mut [0.0; 2 * 480], at);
    renderer.core.snapshot()
}

/// "a", told 24_000 samples long, sent and told to play.
fn plays_a() -> (Control, Renderer) {
    let (mut control, renderer, _) = control_on_hand();
    let a = spec("a", 24_000);
    let view = control.view_for(&a);
    control.cache = Some(read(&a));
    control.spec = Some(a);
    control.view = Some(view.clone());
    control.send_load(
        Some(view),
        control.cache.as_ref().map(|a| a.media.clone()),
        true,
    );
    control.send(Command::Play { seq: 2 });
    (control, renderer)
}

fn read(spec: &TrackSpec) -> Cached {
    Cached {
        source: spec.source().unwrap(),
        engine_rate: 48_000,
        file: Default::default(),
        file_rate: 48_000,
        media: media(96_000),
    }
}

/// Goes on to "b", told `TOLD` long; that switch is not followed yet.
fn runs_into_b(control: &mut Control, renderer: &mut Renderer) -> u64 {
    let b = spec("b", TOLD);
    let mut next = control.new_next(b.clone(), EndAction::PlayNext, &mut vec![]);
    next.cached = Some(read(&b));
    control.next = Some(next);
    control.send_next();
    let number = control.nexts.back().unwrap().number;
    while control.link.shared.read().loads != number {
        assert_eq!(render(control, renderer).status, Status::Playing);
    }
    number
}

/// Where "b", told `TOLD` long, ends once it is `then` instead; `read_again`: with music the
/// core does not play.
fn end_of_b(then: TrackSpec, read_again: bool) -> i64 {
    let (mut control, mut renderer) = plays_a();
    let number = runs_into_b(&mut control, &mut renderer);

    control.set_next(Some(then), EndAction::PlayNext);
    if read_again {
        control.next.as_mut().unwrap().cached = Some(read(&spec("b", TOLD)));
    }
    control.follow(number);
    assert_eq!(control.spec.as_ref().unwrap().id, "b");
    loop {
        let core = render(&control, &mut renderer);
        if core.status != Status::Playing {
            let view = control.view.as_ref().unwrap();
            assert_eq!(view.frames.0, core.position, "told another end");
            return core.position;
        }
    }
}

#[test]
fn a_longer_length_told_as_the_core_goes_on_to_the_track_plays_it_all() {
    assert_eq!(end_of_b(spec("b", 72_000), false), 72_000);
}

#[test]
fn a_shorter_length_told_as_the_core_goes_on_to_the_track_ends_it_there() {
    assert_eq!(end_of_b(spec("b", 30_000), false), 30_000);
}

#[test]
fn a_length_of_other_music_than_the_core_plays_is_not_taken() {
    assert_eq!(end_of_b(spec("b", 72_000), true), 48_000);
    let other_file = TrackSpec {
        media: Some("other.wav".into()),
        ..spec("b", 72_000)
    };
    assert_eq!(end_of_b(other_file, false), 48_000);
}

/// The current track ends in a render whose snapshot is still to come, and is told longer in it.
fn longer_in_the_last_render(
    mut control: Control,
    mut renderer: Renderer,
    pause: bool,
) -> Snapshot {
    assert_eq!(control.link.shared.read().snapshot.status, Status::Playing);
    while renderer.core.snapshot().status == Status::Playing {
        renderer.core.render(&mut [0.0; 2 * 480]);
    }
    if pause {
        control.obey(Message::Pause(3, Instant::now()));
    }
    let longer = TrackSpec {
        frames: 72_000,
        ..control.spec.clone().unwrap()
    };
    control.edit(4, longer, None, None);
    render(&control, &mut renderer)
}

#[test]
fn a_longer_length_told_in_the_last_render_plays_on() {
    let (control, mut renderer) = plays_a();
    render(&control, &mut renderer);
    let core = longer_in_the_last_render(control, renderer, false);
    assert_eq!((core.status, core.position), (Status::Playing, 24_480));

    let (mut control, mut renderer) = plays_a();
    let number = runs_into_b(&mut control, &mut renderer);
    control.follow(number);
    let core = longer_in_the_last_render(control, renderer, false);
    assert_eq!((core.status, core.position), (Status::Playing, 48_480));
}

#[test]
fn a_longer_length_told_in_the_last_render_does_not_play_on_past_a_pause() {
    let (control, mut renderer) = plays_a();
    render(&control, &mut renderer);
    let core = longer_in_the_last_render(control, renderer, true);
    assert_eq!((core.status, core.position), (Status::Stopped, 24_000));
}

/// With no length told yet, its start is its end too: standing there is no end just reached.
#[test]
fn a_track_with_no_length_that_waits_at_its_start_does_not_play_once_told_one() {
    let (mut control, mut renderer) = plays_a();
    let b = spec("b", 0);
    let mut next = control.new_next(b.clone(), EndAction::Advance, &mut vec![]);
    next.cached = Some(read(&b));
    control.next = Some(next);
    control.send_next();
    let number = control.nexts.back().unwrap().number;
    while control.link.shared.read().loads != number {
        render(&control, &mut renderer);
    }
    assert_eq!(renderer.core.snapshot().status, Status::Stopped);

    control.set_next(Some(spec("b", 72_000)), EndAction::Advance);
    control.follow(number);
    let core = render(&control, &mut renderer);
    assert_eq!(control.view.as_ref().unwrap().frames.0, 72_000);
    assert_eq!((core.status, core.position), (Status::Stopped, 0));
}
