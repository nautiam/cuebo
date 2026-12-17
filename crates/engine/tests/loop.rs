//! The A–B loop: on the core, sample by sample, and through the engine on its silent clock.

use std::any::Any;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{Devices, Health, Opened, Renderer};
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChannelSource, Command, Core, DeviceInfo, EndAction, Engine,
    EngineEvent, LoadedTrack, Loader, LoopRange, Media, MediaError, MediaInfo, OpenDevice,
    PacketSink, Problem, Status, TrackSpec, TransportState, MAX_CHANNELS,
};
use timecode::ltc::LtcDecoder;
use timecode::FrameRate;

const RATE: u32 = 48_000;
/// One frame at 25 fps.
const FRAME: i64 = 1_920;
/// The fade-in at a play: its samples are quieter than the counter.
const RAMP: usize = 240;

/// The music counts its own samples: the left channel at sample i is i.
fn counting(len: usize) -> Arc<Media> {
    let left: Box<[f32]> = (0..len).map(|i| i as f32).collect();
    Arc::new(Media {
        sample_rate: RATE,
        right: left.clone(),
        left,
    })
}

fn track(id: &str, frames: i64) -> Arc<LoadedTrack> {
    Arc::new(LoadedTrack {
        id: id.into(),
        media: Some(counting(frames as usize)),
        frames,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
    })
}

/// Music on the first channel, LTC on the second.
fn core_with(track: Arc<LoadedTrack>) -> Core {
    let mut core = Core::new(RATE, 2);
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[0] = ChannelSource::Left;
    routes[1] = ChannelSource::Ltc;
    core.apply(Command::Routing(routes));
    core.apply(Command::Load {
        seq: 1,
        track: Some(track),
    });
    core
}

/// Renders `frames` in blocks of `block`, giving back the music and the LTC.
fn render(core: &mut Core, frames: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut music = Vec::with_capacity(frames);
    let mut ltc = Vec::with_capacity(frames);
    let mut out = vec![0.0; block * 2];
    while music.len() < frames {
        core.render(&mut out);
        for pair in out.chunks(2) {
            music.push(pair[0]);
            ltc.push(pair[1]);
        }
    }
    music.truncate(frames);
    ltc.truncate(frames);
    (music, ltc)
}

fn positions(range: std::ops::Range<i64>) -> impl Iterator<Item = f32> {
    range.map(|i| i as f32)
}

fn assert_heard(music: &[f32], expected: &[f32]) {
    assert_eq!(music.len(), expected.len());
    for (i, (got, want)) in music.iter().zip(expected).enumerate().skip(RAMP) {
        assert_eq!(got, want, "sample {i} of the output");
    }
}

fn frames_of(ltc: &[f32]) -> Vec<u64> {
    LtcDecoder::new(RATE)
        .push(ltc)
        .iter()
        .map(|frame| frame.timecode.to_frame_number(FrameRate::F25).unwrap())
        .collect()
}

#[test]
fn a_loop_wraps_from_b_to_a_on_the_sample() {
    let (a, b) = (9_600, 19_200);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((a, b))));
    core.apply(Command::Play { seq: 2 });
    let heard = (b + 3 * (b - a) + 500) as usize;
    let (music, _) = render(&mut core, heard, 256);
    let expected: Vec<f32> = positions(0..b)
        .chain(positions(a..b))
        .chain(positions(a..b))
        .chain(positions(a..b))
        .chain(positions(a..a + 500))
        .collect();
    assert_heard(&music, &expected);
    assert_eq!(core.snapshot().status, Status::Playing);
    assert_eq!(core.snapshot().loop_span, Some((a, b)));
}

#[test]
fn each_wrap_is_a_new_generation() {
    let (a, b) = (9_600, 19_200);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((a, b))));
    core.apply(Command::Play { seq: 2 });
    let started = core.snapshot().generation;
    let mut seen = vec![started];
    let mut out = vec![0.0; 2 * 64];
    for _ in 0..(b + 3 * (b - a) - 100) / 64 {
        core.render(&mut out);
        let generation = core.snapshot().generation;
        if seen.last() != Some(&generation) {
            seen.push(generation);
        }
    }
    assert_eq!(seen, (started..=started + 3).collect::<Vec<_>>());
}

#[test]
fn the_ltc_jumps_back_cleanly_on_a_frame_edge() {
    // Both ends inside a frame: after the jump the LTC starts again at the first edge after A,
    // and no frame is heard that the music did not reach.
    let (a, b) = (5 * FRAME + 400, 9 * FRAME + 720);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((a, b))));
    core.apply(Command::Play { seq: 2 });
    let (_, ltc) = render(&mut core, (b + 3 * (b - a)) as usize, 512);
    let decoded = frames_of(&ltc);
    let mut runs: Vec<Vec<u64>> = Vec::new();
    for frame in decoded.iter().copied() {
        match runs.last_mut() {
            Some(run) if run.last() == Some(&(frame - 1)) => run.push(frame),
            _ => runs.push(vec![frame]),
        }
    }
    assert_eq!(runs.len(), 4, "decoded {decoded:?}");
    assert_eq!(runs[0].last(), Some(&8), "decoded {decoded:?}");
    for run in &runs[1..] {
        // The receiver may need the first frame after the gap to find the bit length again.
        assert!(run[0] == 6 || run[0] == 7, "decoded {decoded:?}");
        assert_eq!(run.last(), Some(&8), "decoded {decoded:?}");
    }
}

#[test]
fn the_next_track_does_not_loop() {
    for end in [EndAction::PlayNext, EndAction::Advance] {
        let mut core = core_with(track("a", 48_000));
        core.apply(Command::Next {
            track: Some(track("b", 48_000)),
            end,
        });
        core.apply(Command::Loop(Some((9_600, 19_200))));
        // Past B the loop lets the track play to its end.
        core.apply(Command::Seek {
            seq: 2,
            position: 40_000,
        });
        core.apply(Command::Play { seq: 3 });
        // Blocks that end on the switch, so the next track starts in a block of its own.
        let (music, _) = render(&mut core, 8_000, 200);
        assert_heard(&music, &positions(40_000..48_000).collect::<Vec<_>>());
        if end == EndAction::Advance {
            assert_eq!(core.snapshot().status, Status::Stopped);
            core.apply(Command::Play { seq: 4 });
        }
        assert_eq!(core.snapshot().advances, 1);
        assert_eq!(core.snapshot().loop_span, None, "{end:?}");
        let (music, _) = render(&mut core, 20_000, 256);
        assert_heard(&music, &positions(0..20_000).collect::<Vec<_>>());
    }
}

#[test]
fn b_after_the_end_is_held_before_the_end() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Next {
        track: Some(track("b", 48_000)),
        end: EndAction::PlayNext,
    });
    core.apply(Command::Loop(Some((40_000, 60_000))));
    assert_eq!(core.snapshot().loop_span, Some((40_000, 48_000)));
    core.apply(Command::Seek {
        seq: 2,
        position: 44_000,
    });
    core.apply(Command::Play { seq: 3 });
    let (music, _) = render(&mut core, 4_000 + 8_000 + 1_000, 256);
    let expected: Vec<f32> = positions(44_000..48_000)
        .chain(positions(40_000..48_000))
        .chain(positions(40_000..41_000))
        .collect();
    assert_heard(&music, &expected);
    assert_eq!(core.snapshot().status, Status::Playing);
    assert_eq!(core.snapshot().advances, 0);
}

#[test]
fn a_range_shorter_than_a_frame_is_refused() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((9_600, 9_600 + FRAME - 1))));
    assert_eq!(core.snapshot().loop_span, None);
    core.apply(Command::Loop(Some((9_600, 9_600 + FRAME))));
    assert_eq!(core.snapshot().loop_span, Some((9_600, 9_600 + FRAME)));
    // A refused range turns a loop off.
    core.apply(Command::Loop(Some((9_600, 9_601))));
    assert_eq!(core.snapshot().loop_span, None);
}

#[test]
fn b_before_a_is_swapped() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((19_200, 9_600))));
    assert_eq!(core.snapshot().loop_span, Some((9_600, 19_200)));
}

#[test]
fn seeking_before_a_plays_to_b_then_wraps() {
    let (a, b) = (19_200, 28_800);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((a, b))));
    core.apply(Command::Seek {
        seq: 2,
        position: 4_800,
    });
    core.apply(Command::Play { seq: 3 });
    let (music, _) = render(&mut core, (b - 4_800 + 1_000) as usize, 256);
    let expected: Vec<f32> = positions(4_800..b).chain(positions(a..a + 1_000)).collect();
    assert_heard(&music, &expected);
}

#[test]
fn seeking_after_b_plays_on() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((9_600, 19_200))));
    core.apply(Command::Seek {
        seq: 2,
        position: 19_200,
    });
    core.apply(Command::Play { seq: 3 });
    let (music, _) = render(&mut core, 28_800 + 500, 256);
    let expected: Vec<f32> = positions(19_200..48_000)
        .chain(std::iter::repeat_n(0.0, 500))
        .collect();
    assert_heard(&music, &expected);
    assert_eq!(core.snapshot().status, Status::Stopped);
}

#[test]
fn a_new_timing_keeps_the_loop_and_holds_b_before_a_shorter_end() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((9_600, 40_000))));
    core.apply(Command::Retime {
        track: track("a", 30_000),
    });
    assert_eq!(core.snapshot().loop_span, Some((9_600, 30_000)));
    core.apply(Command::Retime {
        track: track("a", 10_000),
    });
    assert_eq!(core.snapshot().loop_span, None);
}

#[test]
fn a_load_ends_the_loop() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop(Some((9_600, 19_200))));
    core.apply(Command::Load {
        seq: 2,
        track: Some(track("a", 48_000)),
    });
    assert_eq!(core.snapshot().loop_span, None);
}

// Through the engine, on the silent clock.

const SECONDS: u64 = 4;

fn silence() -> Loader {
    Arc::new(|_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = SECONDS as usize * rate as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: RATE,
            channels: 2,
            frames: SECONDS * u64::from(RATE),
        };
        Ok::<_, MediaError>((media, info))
    })
}

fn spec(id: &str) -> TrackSpec {
    TrackSpec {
        id: id.into(),
        media: Some(format!("{id}.wav").into()),
        sample_rate: RATE,
        frames: SECONDS * u64::from(RATE),
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
    }
}

fn range(track_id: &str, start_sample: u64, end_sample: u64) -> Option<LoopRange> {
    Some(LoopRange {
        track_id: track_id.into(),
        start_sample,
        end_sample,
    })
}

fn wait_for(engine: &Engine, what: &str, done: impl Fn(&TransportState) -> bool) {
    let until = Instant::now() + Duration::from_secs(2);
    while !done(&engine.state()) {
        assert!(Instant::now() < until, "never {what}: {:?}", engine.state());
        sleep(Duration::from_millis(2));
    }
}

fn playing(id: &str) -> Engine {
    let engine = Engine::start_with(silence(), |_| {});
    engine.load(1, Some(spec(id)));
    engine.play(2);
    wait_for(&engine, "playing", |state| state.status == Status::Playing);
    engine
}

#[test]
fn the_engine_loops_the_current_track() {
    let engine = Engine::start_with(silence(), |_| {});
    engine.load(1, Some(spec("a")));
    engine.set_loop(range("a", 4_800, 9_600));
    engine.play(2);
    wait_for(&engine, "the loop", |state| {
        state.loop_range == Some((4_800, 9_600))
    });
    for _ in 0..20 {
        sleep(Duration::from_millis(25));
        let state = engine.state();
        assert!(state.position_samples < 9_600, "{state:?}");
        assert_eq!(state.status, Status::Playing);
    }
    engine.set_loop(None);
    wait_for(&engine, "no loop", |state| state.loop_range.is_none());
    wait_for(&engine, "past B", |state| state.position_samples > 9_600);
}

#[test]
fn a_new_loop_is_told_to_the_app_while_stopped() {
    let told: Arc<Mutex<Vec<TransportState>>> = Arc::default();
    let sink = told.clone();
    let engine = Engine::start_with(silence(), move |event| {
        if let EngineEvent::Transport(state) = event {
            sink.lock().unwrap().push(state);
        }
    });
    engine.load(1, Some(spec("a")));
    wait_for(&engine, "track a", |state| state.track_id.is_some());
    engine.set_loop(range("a", 9_600, 4_800));
    let until = Instant::now() + Duration::from_secs(2);
    while !told
        .lock()
        .unwrap()
        .iter()
        .any(|state| state.loop_range == Some((4_800, 9_600)))
    {
        assert!(
            Instant::now() < until,
            "never told: {:?}",
            told.lock().unwrap()
        );
        sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_loop_on_another_track_does_nothing() {
    let engine = playing("a");
    engine.set_loop(range("b", 4_800, 9_600));
    sleep(Duration::from_millis(300));
    let state = engine.state();
    assert_eq!(state.loop_range, None);
    assert!(state.position_samples > 9_600, "{state:?}");
}

#[test]
fn the_loop_of_a_track_comes_back_with_it() {
    let engine = playing("a");
    engine.set_loop(range("a", 4_800, 9_600));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    engine.load(3, Some(spec("b")));
    wait_for(&engine, "track b", |state| {
        state.track_id.as_deref() == Some("b") && state.loop_range.is_none()
    });
    engine.load(4, Some(spec("a")));
    wait_for(&engine, "the loop of a", |state| {
        state.track_id.as_deref() == Some("a") && state.loop_range == Some((4_800, 9_600))
    });
}

/// A device that renders big buffers, each as it starts to be heard.
struct BigBuffers;

const BIG: usize = 8_192;

struct Rendering {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Rendering {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Devices for BigBuffers {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            name: "big".into(),
            channels: 2,
            is_default: true,
        }]
    }

    fn open(
        &self,
        _: Option<&str>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(RATE, 2);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; BIG * 2];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(RATE) / 1_000_000_000;
                while clock <= due {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(RATE);
                    renderer.render(&mut out, at);
                    beat.callback();
                    clock += BIG as u64;
                }
                sleep(Duration::from_millis(2));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                name: "big".into(),
                channels: 2,
                sample_rate: RATE,
            },
            health,
            stream: Box::new(Rendering {
                stop,
                thread: Some(thread),
            }) as Box<dyn Any>,
        })
    }
}

struct Recorder(Arc<Mutex<Vec<[u8; 19]>>>);

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.0.lock().unwrap().push(*packet);
        Ok(())
    }
}

#[test]
fn the_outputs_jump_back_when_b_is_heard_not_a_buffer_later() {
    let engine = Engine::start_with_devices(silence(), Arc::new(BigBuffers), |_| {});
    engine.set_device(Some("big"));
    let sent: Arc<Mutex<Vec<[u8; 19]>>> = Arc::default();
    engine.set_artnet_with(
        ArtnetConfig {
            enabled: true,
            interface: None,
            target: ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
            offset_frames: 0,
        },
        Box::new(Recorder(sent.clone())),
    );
    engine.load(1, Some(spec("a")));
    // B inside frame 37, A inside frame 12; a buffer is more than four frames.
    let (a, b) = (24_000, 72_000);
    engine.set_loop(range("a", a, b));
    engine.play(2);
    wait_for(&engine, "playing", |state| state.status == Status::Playing);
    sleep(Duration::from_millis(3_200));
    let frames: Vec<u32> = sent
        .lock()
        .unwrap()
        .iter()
        .map(|packet| {
            let [f, s, m, h] = [packet[14], packet[15], packet[16], packet[17]].map(u32::from);
            ((h * 60 + m) * 60 + s) * 25 + f
        })
        .collect();
    let jumps = frames.windows(2).filter(|pair| pair[1] < pair[0]).count();
    assert!(jumps >= 2, "{frames:?}");
    assert!(frames.iter().all(|&frame| frame <= 37), "{frames:?}");
}
