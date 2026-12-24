//! What an LTC slot is fed while a new core attaches.

use super::report_tests::control_on_hand;
use super::*;

fn with_ltc_slot(control: &mut Control) -> LtcRenderer {
    let (ltc, renderer) = ltc_out(control.link.shared.map.clone(), 44_100, 2);
    let slot = &mut control.ltc_slots[0];
    slot.wanted = Some(LtcSlot {
        device: "ltc a".into(),
        device_id: None,
        routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
        delay_ms: 0,
        music: false,
    });
    slot.out = Some(LtcOut {
        opened: Opened {
            info: OpenDevice {
                id: None,
                name: "ltc a".into(),
                channels: 2,
                sample_rate: 44_100,
            },
            health: Arc::default(),
            stream: Box::new(()),
        },
        control: ltc,
        meter: Arc::new(Meter::new(2)),
        watch: Watchdog::new(Instant::now()),
        music: None,
        routes: [ChannelSource::Mute; MAX_CHANNELS],
    });
    renderer
}

/// Fed for a core at another rate while it follows the clock before, the slot reads that
/// clock's samples at the wrong rate and starts its LTC again.
#[test]
fn an_ltc_slot_is_fed_for_the_new_core_only_once_it_takes_over() {
    let (mut control, _, _) = control_on_hand();
    let mut renderer = with_ltc_slot(&mut control);
    let mut out = vec![0.0; 2 * 441];
    let before = control.engine_rate;
    control.configure_ltc(0);
    renderer.render(&mut out, 0);
    assert_eq!(renderer.fed_rate(), Some(before));
    control.clock_after = Some(control.link.shared.map.clone());
    control.engine_rate = 44_100;
    assert_ne!(before, control.engine_rate);
    // As the tick does for a slot left unsent when the clock changed.
    control.ltc_slots[0].unsent = true;
    control.configure_ltc(0);
    renderer.render(&mut out, 10_000_000);
    assert_eq!(renderer.fed_rate(), Some(before), "fed before it took over");
    // As follow_new_clock does once the new core takes over.
    control.clock_after = None;
    control.feed_senders();
    renderer.render(&mut out, 20_000_000);
    assert_eq!(renderer.fed_rate(), Some(44_100));
}

pub(super) fn spec(id: &str, frames: u64) -> TrackSpec {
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

pub(super) fn media(frames: u64) -> Music {
    Media {
        sample_rate: 48_000,
        left: vec![0.0; frames as usize].into_boxed_slice(),
        right: vec![0.0; frames as usize].into_boxed_slice(),
    }
    .into()
}

/// The core ran on into "b", sent under the number given while its music was decoded; that
/// switch is not followed yet.
fn ran_on_into_b() -> (Control, Renderer, u64) {
    let (mut control, mut renderer, _) = control_on_hand();
    let mut out = vec![0.0; 2 * 480];
    let a = spec("a", 24_000);
    let view = control.view_for(&a);
    control.spec = Some(a);
    control.view = Some(view.clone());
    control.send_load(Some(view), Some(media(24_000)), true);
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
    let number = control.nexts.back().unwrap().number;
    let epoch = control.epoch;
    let mut render = |renderer: &mut Renderer| {
        renderer.render(&mut out, epoch.elapsed().as_nanos() as u64);
    };
    render(&mut renderer);
    control.report();
    for _ in 0..100 {
        render(&mut renderer);
        if control.link.shared.read().loads == number {
            break;
        }
    }
    assert_eq!(
        control.link.shared.read().loads,
        number,
        "never ran on into b"
    );
    (control, renderer, number)
}

/// Sent again with its music before the switch into it is followed, the track is still promised
/// to the LTC slots under the number the core plays it at.
#[test]
fn a_next_track_sent_again_after_the_core_ran_on_into_it_keeps_the_number_it_runs_at() {
    let (mut control, _renderer, number) = ran_on_into_b();
    let b = spec("b", 96_000);
    // As once its music is ready: the next track goes again, with it.
    if let Some(next) = control.next.as_mut() {
        next.cached = Some(Cached {
            source: b.source().unwrap(),
            engine_rate: control.engine_rate,
            file: Default::default(),
            file_rate: 48_000,
            media: media(96_000),
        });
    }
    control.send_next();
    assert!(
        control.nexts.back().unwrap().number > number,
        "not sent again"
    );
    assert_eq!(control.ltc_feed().next.map(|next| next.from), Some(number));
}

/// Fed before the core takes the Next sent again: it may still move on by the one before.
#[test]
fn a_next_track_sent_again_is_promised_by_every_number_the_core_may_move_on_by() {
    let (mut control, _renderer, _) = control_on_hand();
    let b = TrackSpec {
        media: None,
        ..spec("b", 48_000)
    };
    control.set_next(Some(b), EndAction::PlayNext);
    let first = control.nexts.back().unwrap().number;
    control.send_next();
    let promised = |control: &Control| {
        let next = control.ltc_feed().next.unwrap();
        (next.from, next.last, next.plays)
    };
    assert_eq!(promised(&control), (first, first + 1, true));
    // It ends another way now: by the numbers before it, the core would play on.
    control.next.as_mut().unwrap().end = EndAction::Advance;
    control.send_next();
    assert_eq!(promised(&control), (first + 2, first + 2, false));
}

/// Told to stand at its start instead, too late: the core plays "b" already.
#[test]
fn an_end_changed_after_the_core_ran_on_into_the_next_track_leaves_it_playing() {
    let (mut control, _renderer, number) = ran_on_into_b();
    control.set_next(Some(spec("b", 96_000)), EndAction::Advance);
    let next = control.ltc_feed().next.unwrap();
    assert_eq!((next.from, next.plays), (number, true));
}

/// A next track cleared stands until the core takes the clearing, but not past a load, which
/// brings its own.
#[test]
fn a_load_lets_go_of_the_next_track_cleared_before_it() {
    let (mut control, _renderer, _) = control_on_hand();
    let silent = |id: &str| TrackSpec {
        media: None,
        ..spec(id, 48_000)
    };
    control.load(1, Some(silent("a")), None, true, false);
    control.set_next(Some(silent("b")), EndAction::PlayNext);
    control.set_next(None, EndAction::Stop);
    let fed = |control: &Control| control.next_fed().map(|(spec, ..)| spec.id.clone());
    assert_eq!(fed(&control).as_deref(), Some("b"));
    control.load(
        2,
        Some(silent("c")),
        Some((silent("d"), EndAction::PlayNext)),
        true,
        false,
    );
    assert_eq!(fed(&control).as_deref(), Some("d"));
}
