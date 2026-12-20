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

/// The core runs on into "b" in silence; music decoded before that switch is followed must join
/// it where it is, not load "b" again from its start.
#[test]
fn music_ready_before_a_coming_next_is_followed_joins_the_core_where_it_is() {
    let (mut control, mut renderer, _) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let a = spec("a", 24_000);
    let view = control.view_for(&a);
    control.spec = Some(a);
    control.view = Some(view.clone());
    control.send_load(Some(view), Some(media(24_000)));
    control.send(Command::Play { seq: 2 });
    let b = spec("b", 96_000);
    control.next = Some(NextTrack {
        spec: b.clone(),
        end: EndAction::PlayNext,
        kept: None,
        cached: None,
        loading: None,
        problem: None,
        from: None,
        aux: [None, None],
        again: true,
    });
    control.send_next();
    assert!(control.nexts.back().is_some_and(|sent| sent.coming));
    let epoch = control.epoch;
    let mut render = |renderer: &mut Renderer| {
        renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
    };
    render(&mut renderer);
    control.report();
    let number = control.nexts.back().unwrap().number;
    if let Some(next) = control.next.as_mut() {
        next.cached = Some(Cached {
            source: b.source().unwrap(),
            engine_rate: control.engine_rate,
            file_rate: 48_000,
            media: media(96_000),
        });
    }
    for _ in 0..100 {
        render(&mut renderer);
        if control.link.shared.read().loads == number {
            break;
        }
    }
    render(&mut renderer);
    let applied = control.link.shared.read();
    assert_eq!(applied.loads, number, "never ran on into b");
    assert!(applied.snapshot.position > 0, "b at its start");
    control.report();
    let (mut loads, mut attaches) = (0, 0);
    while let Some(command) = renderer.commands.try_pop() {
        match command {
            Command::Load { .. } => loads += 1,
            Command::Attach { .. } => attaches += 1,
            _ => {}
        }
    }
    assert_eq!((loads, attaches), (0, 1), "loads and attaches sent");
}
