//! The next track told a new length once the core is on it, that switch not followed yet.

use super::ltc_feed_tests::{media, spec};
use super::report_tests::control_on_hand;
use super::*;

const TOLD: u64 = 48_000;

/// Where "b", told `TOLD` long, ends once it is `then` instead; `read_again`: with music the
/// core does not play.
fn end_of_b(then: TrackSpec, read_again: bool) -> i64 {
    let (mut control, mut renderer, _) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let epoch = control.epoch;
    let mut render = |renderer: &mut Renderer| {
        renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
        renderer.core.snapshot()
    };
    let a = spec("a", 24_000);
    let view = control.view_for(&a);
    control.spec = Some(a);
    control.view = Some(view.clone());
    control.send_load(Some(view), Some(media(24_000)), true);
    control.send(Command::Play { seq: 2 });
    let b = spec("b", TOLD);
    let read = |music| Cached {
        source: b.source().unwrap(),
        engine_rate: 48_000,
        file: Default::default(),
        file_rate: 48_000,
        media: music,
    };
    let mut next = control.new_next(b.clone(), EndAction::PlayNext, &mut vec![]);
    next.cached = Some(read(media(96_000)));
    control.next = Some(next);
    control.send_next();
    let number = control.nexts.back().unwrap().number;
    while control.link.shared.read().loads != number {
        assert_eq!(render(&mut renderer).status, Status::Playing);
    }

    control.set_next(Some(then), EndAction::PlayNext);
    if read_again {
        control.next.as_mut().unwrap().cached = Some(read(media(96_000)));
    }
    control.follow(number);
    assert_eq!(control.spec.as_ref().unwrap().id, "b");
    loop {
        let core = render(&mut renderer);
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
