//! A chase turned on as the core moves on to the next track, that switch not followed yet.

use super::coming_next_tests::{render, switched_into_b, switched_into_coming_b};
use super::*;
use crate::chase::SampleKind;

/// Timecode at 25 fps: standing at `frame`, or running on from it since `since`.
struct Timecode {
    frame: u64,
    since: Option<Instant>,
    sent: u64,
}

impl TimecodeSource for Timecode {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        let mut push = |at, frame, kind| {
            out.push(TimecodeSample {
                at,
                frame,
                rate: FrameRate::F25,
                kind,
            });
        };
        let Some(since) = self.since else {
            if self.sent == 0 {
                push(Instant::now(), self.frame, SampleKind::Stopped);
            }
            self.sent = 1;
            return;
        };
        while since + Duration::from_millis(40 * self.sent) <= Instant::now() {
            let at = since + Duration::from_millis(40 * self.sent);
            push(at, self.frame + self.sent, SampleKind::Running);
            self.sent += 1;
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        None
    }
}

fn chase(control: &mut Control, frame: u64, since: Option<Instant>) {
    let source = Timecode {
        frame,
        since,
        sent: 0,
    };
    control.handle(Message::TimecodeIn(Some((
        Box::new(source),
        ChaseConfig::default(),
        ChaseMode::Chase,
    ))));
}

fn b_starts_at(control: &mut Control, frame: u64) {
    for sent in &mut control.nexts {
        sent.spec.offset_frames = frame;
    }
    control.next.as_mut().unwrap().spec.offset_frames = frame;
}

fn switched(end: EndAction, with_music: bool) -> (Control, Renderer) {
    match with_music {
        true => switched_into_b(end, true),
        false => switched_into_coming_b(end),
    }
}

/// Where the core stands after each of a few ticks.
fn stands(control: &mut Control, renderer: &mut Renderer) -> Vec<i64> {
    (0..4)
        .map(|_| {
            control.tick();
            render(control, renderer);
            let now = control.link.shared.read().snapshot;
            assert_ne!(now.status, Status::Playing);
            now.position
        })
        .collect()
}

#[test]
fn a_chase_turned_on_as_the_next_track_began_holds_it_where_its_timecode_stands() {
    let mut wrong = Vec::new();
    for end in [EndAction::PlayNext, EndAction::Advance] {
        for with_music in [true, false] {
            for (offset, at) in [(0, 19_200), (5, 9_600)] {
                for held_for_a in [false, true] {
                    let (mut control, mut renderer) = switched(end, with_music);
                    b_starts_at(&mut control, offset);
                    chase(&mut control, 10, None);
                    if held_for_a {
                        // As when the core moves on once the tick has read where it is.
                        control.chase_tick(false);
                    }
                    let stood = stands(&mut control, &mut renderer);
                    if stood != [at; 4] {
                        wrong.push((end, with_music, offset, held_for_a, stood));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Sent as the core moved on, the chase's seek for the track before is taken in the next one,
/// off its timecode: it is sought again at once, and that seek says nothing of the lead.
#[test]
fn a_chase_seek_for_the_track_before_is_put_right_in_the_next_and_teaches_no_lead() {
    for end in [EndAction::PlayNext, EndAction::Advance] {
        let (mut control, mut renderer) = switched(end, true);
        control.spec.as_mut().unwrap().offset_frames = 5;
        // Locked on already, at frame 8: 3 frames into "a", 8 into "b".
        let since = Instant::now() - Duration::from_millis(320);
        chase(&mut control, 0, Some(since));
        control.chase_tick(false);
        render(&control, &mut renderer);
        control.tick();
        render(&control, &mut renderer);
        let now = control.link.shared.read().snapshot;
        let timecode = since.elapsed().as_secs_f64() * 48_000.0;
        let off = (now.position as f64 - 480.0 - timecode) / 1_920.0;
        assert_eq!(now.status, Status::Playing, "{end:?}");
        assert!(off.abs() < 2.0, "{end:?}: {off} frames off");
        // As a device plays: what a thread that woke late left out would be learnt as lead.
        let mut rendered = Instant::now();
        for _ in 0..40 {
            thread::sleep(Duration::from_millis(10));
            control.tick();
            while rendered.elapsed() >= Duration::from_millis(10) {
                render(&control, &mut renderer);
                rendered += Duration::from_millis(10);
            }
        }
        let chase = control.chase.as_ref().unwrap();
        assert!(chase.learnt && chase.lead < 0.15, "{end:?}: {}", chase.lead);
    }
}

/// No later than its pause: the window would show the playhead where that landed, then jump.
#[test]
fn where_a_chase_holds_a_playing_track_is_told_right_after_its_pause() {
    let (mut control, mut renderer) = switched(EndAction::PlayNext, true);
    let told: Arc<Mutex<Vec<(Status, i64)>>> = Arc::default();
    let sink = told.clone();
    control.events = Box::new(move |event| {
        if let EngineEvent::Transport(state) = event {
            let mut told = sink.lock().unwrap();
            told.push((state.status, state.position_samples));
        }
    });
    let from = Instant::now();
    chase(&mut control, 10, None);
    stands(&mut control, &mut renderer);
    let took = from.elapsed();
    assert_eq!(
        told.lock().unwrap().last(),
        Some(&(Status::Paused, 19_200)),
        "after {took:?}"
    );
}
