//! What the chase sends the core on the tick its timecode stops.

use super::report_tests::control_on_hand;
use super::*;
use crate::chase::SampleKind;

/// Says once that the timecode stood at `frame`.
struct StopsAt(Option<u64>);

impl TimecodeSource for StopsAt {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        if let Some(frame) = self.0.take() {
            out.push(TimecodeSample {
                at: Instant::now(),
                frame,
                rate: FrameRate::F25,
                kind: SampleKind::Stopped,
            });
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

/// The core still plays when the chase sees the stop, so `hold_at` alone would send it again
/// later in the same tick.
#[test]
fn a_chase_stop_sends_its_pause_and_seek_once_in_the_tick_it_is_seen() {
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
    assert_eq!(lock(&control.public.state).status, Status::Playing);
    control.chase = Some(Chase::new(
        Box::new(StopsAt(Some(50))),
        ChaseConfig::default(),
        ChaseMode::Chase,
    ));
    control.tick();
    let (mut pauses, mut seeks) = (0, 0);
    while let Some(command) = renderer.commands.try_pop() {
        match command {
            Command::Pause { .. } | Command::Hold { .. } => pauses += 1,
            Command::Seek { .. } | Command::SeekHeard { .. } => seeks += 1,
            _ => {}
        }
    }
    assert_eq!((pauses, seeks), (1, 1), "pauses and seeks sent");
}
