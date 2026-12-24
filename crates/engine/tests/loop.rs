//! The A–B loop: on the core, sample by sample, and through the engine on its silent clock.

use std::any::Any;
use std::io::Write;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cuebo_engine::outputs::{DeviceRef, Devices, Health, Opened, Renderer};
use cuebo_engine::StreamConfig;
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, ChannelSource, Command, Core, DeviceInfo, EndAction, Engine,
    EngineEvent, LoadedTrack, Loader, LoopRange, Media, MediaError, MediaInfo, Music, OpenDevice,
    PacketSink, Problem, Status, TrackSpec, TransportState, Wrap, MAX_CHANNELS, MAX_WRAPS,
};
use thread_priority::{set_current_thread_priority, ThreadPriority};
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
        media: Some(Music::Memory(counting(frames as usize))),
        frames,
        pre_roll: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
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
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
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
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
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
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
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
            coming: false,
        });
        core.apply(Command::Loop {
            loads: 1,
            span: Some((9_600, 19_200)),
        });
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
        coming: false,
    });
    core.apply(Command::Loop {
        loads: 1,
        span: Some((40_000, 60_000)),
    });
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
    core.apply(Command::Loop {
        loads: 1,
        span: Some((9_600, 9_600 + FRAME - 1)),
    });
    assert_eq!(core.snapshot().loop_span, None);
    core.apply(Command::Loop {
        loads: 1,
        span: Some((9_600, 9_600 + FRAME)),
    });
    assert_eq!(core.snapshot().loop_span, Some((9_600, 9_600 + FRAME)));
    // A refused range turns a loop off.
    core.apply(Command::Loop {
        loads: 1,
        span: Some((9_600, 9_601)),
    });
    assert_eq!(core.snapshot().loop_span, None);
}

#[test]
fn b_before_a_is_swapped() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((19_200, 9_600)),
    });
    assert_eq!(core.snapshot().loop_span, Some((9_600, 19_200)));
}

#[test]
fn seeking_before_a_plays_to_b_then_wraps() {
    let (a, b) = (19_200, 28_800);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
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
    core.apply(Command::Loop {
        loads: 1,
        span: Some((9_600, 19_200)),
    });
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
    core.apply(Command::Loop {
        loads: 1,
        span: Some((9_600, 40_000)),
    });
    core.apply(Command::Retime {
        track: track("a", 30_000),
        plays_on: true,
    });
    assert_eq!(core.snapshot().loop_span, Some((9_600, 30_000)));
    core.apply(Command::Retime {
        track: track("a", 10_000),
        plays_on: true,
    });
    assert_eq!(core.snapshot().loop_span, None);
}

#[test]
fn the_fade_of_a_pause_just_before_b_goes_on_from_a() {
    let (a, b) = (9_600, 19_200);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
    core.apply(Command::Seek {
        seq: 2,
        position: b - 1_000,
    });
    core.apply(Command::Play { seq: 3 });
    render(&mut core, 900, 100);
    core.apply(Command::Pause { seq: 4 });
    let (tail, _) = render(&mut core, RAMP, RAMP);
    // The fade reads on from where the music stopped: up to B, then from A.
    let read: Vec<i64> = (b - 100..b).chain(a..a + RAMP as i64 - 100).collect();
    for (i, (&got, &position)) in tail.iter().zip(&read).enumerate() {
        let level = (RAMP - i) as f32 / RAMP as f32;
        let want = position as f32 * level;
        assert!(
            (got - want).abs() <= want * 1e-5,
            "sample {i}: {got} for {want}"
        );
    }
}

#[test]
fn a_jump_in_a_later_chunk_of_a_buffer_is_placed_by_its_frame() {
    // A buffer longer than the core's block is rendered in chunks.
    let (a, b) = (3_840, 12_000);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
    core.apply(Command::Play { seq: 2 });
    let (music, _) = render(&mut core, 20_000, 20_000);
    let wraps: Vec<Wrap> = core.wraps().collect();
    assert_eq!(wraps.len(), 1, "{wraps:?}");
    assert_eq!(wraps[0].frames, 12_000);
    assert_eq!(wraps[0].position, a);
    assert_eq!(wraps[0].generation, core.snapshot().generation);
    let expected: Vec<f32> = positions(0..b).chain(positions(a..a + 8_000)).collect();
    assert_heard(&music, &expected);
}

#[test]
fn a_loop_shorter_than_a_buffer_gives_every_jump() {
    let (a, b) = (9_600, 9_600 + FRAME);
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
    core.apply(Command::Seek {
        seq: 2,
        position: a,
    });
    core.apply(Command::Play { seq: 3 });
    let before = core.snapshot().generation;
    render(&mut core, 8_192, 8_192);
    let wraps: Vec<Wrap> = core.wraps().collect();
    let frames: Vec<usize> = wraps.iter().map(|wrap| wrap.frames).collect();
    assert_eq!(frames, [1_920, 3_840, 5_760, 7_680]);
    let generations: Vec<u64> = wraps.iter().map(|wrap| wrap.generation).collect();
    assert_eq!(generations, (before + 1..=before + 4).collect::<Vec<_>>());
    assert!(wraps.iter().all(|wrap| wrap.position == a));
    // The next render starts with none.
    render(&mut core, 64, 64);
    assert_eq!(core.wraps().count(), 0);
}

#[test]
fn past_the_most_a_buffer_keeps_the_last_jumps() {
    let (a, b) = (0, FRAME);
    let mut core = core_with(track("a", 480_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((a, b)),
    });
    core.apply(Command::Play { seq: 2 });
    let wraps_in = 40 * FRAME as usize;
    render(&mut core, wraps_in, wraps_in);
    let frames: Vec<usize> = core.wraps().map(|wrap| wrap.frames).collect();
    let last: Vec<usize> = (40 - MAX_WRAPS + 1..=40)
        .map(|k| k * FRAME as usize)
        .collect();
    assert_eq!(frames, last);
}

#[test]
fn a_load_ends_the_loop() {
    let mut core = core_with(track("a", 48_000));
    core.apply(Command::Loop {
        loads: 1,
        span: Some((9_600, 19_200)),
    });
    core.apply(Command::Load {
        seq: 2,
        track: Some(track("a", 48_000)),
    });
    assert_eq!(core.snapshot().loop_span, None);
}

// Through the engine, on the silent clock.

const SECONDS: u64 = 4;

fn silence() -> Loader {
    silence_at(RATE)
}

/// Silent music of a file at `file_rate`, decoded at the engine's rate.
fn silence_at(file_rate: u32) -> Loader {
    Arc::new(move |_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = SECONDS as usize * rate as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: file_rate,
            channels: 2,
            frames: SECONDS * u64::from(file_rate),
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
        main_gain_db: 0.0,
        aux: [None, None],
    }
}

fn at_rate(rate: u32, seconds: u64) -> TrackSpec {
    TrackSpec {
        sample_rate: rate,
        frames: seconds * u64::from(rate),
        ..spec("a")
    }
}

fn range(track_id: &str, start_sample: u64, end_sample: u64) -> Option<LoopRange> {
    Some(LoopRange {
        track_id: track_id.into(),
        sample_rate: RATE,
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
    // The loop is told before the Play: a loaded runner tells the Play later.
    wait_for(&engine, "the loop played", |state| {
        state.loop_range == Some((4_800, 9_600)) && state.status == Status::Playing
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

/// Once told, the loop stays told: no state between it and the Play shows it gone.
#[test]
fn a_loop_set_before_the_play_is_never_told_gone_on_the_way() {
    for round in 0..5 {
        let told: Arc<Mutex<Vec<TransportState>>> = Arc::default();
        let sink = told.clone();
        // Decoded only once the loop is sent: the Load with the music then comes after it.
        let go = Arc::new(AtomicBool::new(false));
        let gate = go.clone();
        let decode = silence();
        let loader: Loader =
            Arc::new(move |path: &Path, ltc: &[u16], rate, cancel: &AtomicBool| {
                while !gate.load(Ordering::SeqCst) {
                    sleep(Duration::from_millis(1));
                }
                decode(path, ltc, rate, cancel)
            });
        let engine = Engine::start_with(loader, move |event| {
            if let EngineEvent::Transport(state) = event {
                sink.lock().unwrap().push(state);
            }
        });
        engine.load(1, Some(spec("a")));
        engine.set_loop(range("a", 4_800, 9_600));
        wait_for(&engine, "the loop", |state| state.loop_range.is_some());
        go.store(true, Ordering::SeqCst);
        engine.play(2);
        wait_for(&engine, "the loop played", |state| {
            state.loop_range.is_some() && state.status == Status::Playing
        });
        let told = told.lock().unwrap().clone();
        let ranges: Vec<_> = told.iter().map(|state| state.loop_range).collect();
        let first = ranges.iter().position(Option::is_some).unwrap();
        assert!(
            ranges[first..].iter().all(Option::is_some),
            "round {round}: {:?}",
            told.iter()
                .map(|state| (state.seq, state.status, state.loop_range))
                .collect::<Vec<_>>()
        );
    }
}

/// The loop of a track played out is not told of one loaded on a new core, which numbers its
/// loads and commands from the start again.
#[test]
fn a_loop_played_out_is_not_told_of_a_track_loaded_after_a_device_change() {
    let told: Arc<Mutex<Vec<TransportState>>> = Arc::default();
    let sink = told.clone();
    let engine = Engine::start_with_devices(
        silence(),
        Arc::new(big_buffers(false)),
        StreamConfig::in_memory_only(),
        move |event| {
            if let EngineEvent::Transport(state) = event {
                sink.lock().unwrap().push(state);
            }
        },
    );
    engine.load(1, Some(spec("a")));
    wait_for(&engine, "track a", |state| state.track_id.is_some());
    // Commands on this core, so the loop's count is far past where a new core's start.
    for seq in 2..32 {
        engine.seek(seq, 0);
    }
    engine.set_loop(range("a", 4_800, 9_600));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    engine.set_next(Some(spec("b")), EndAction::PlayNext);
    // Past B of the loop, to the end and on into "b".
    engine.seek(32, SECONDS as i64 * i64::from(RATE) - 4_800);
    engine.play(33);
    wait_for(&engine, "b playing", |state| {
        state.track_id.as_deref() == Some("b") && state.status == Status::Playing
    });
    assert_eq!(engine.state().loop_range, None);
    engine.set_device(Some("big"));
    let until = Instant::now() + Duration::from_secs(5);
    while engine.status().device.is_none() {
        assert!(Instant::now() < until, "never on the device");
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(200));
    told.lock().unwrap().clear();
    engine.load(34, Some(spec("c")));
    wait_for(&engine, "track c", |state| {
        state.track_id.as_deref() == Some("c")
    });
    sleep(Duration::from_millis(200));
    let looped: Vec<_> = told
        .lock()
        .unwrap()
        .iter()
        .filter(|state| state.loop_range.is_some())
        .map(|state| (state.seq, state.track_id.clone(), state.loop_range))
        .collect();
    assert!(looped.is_empty(), "told a loop: {looped:?}");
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
fn a_track_at_another_rate_loops_where_it_was_asked() {
    let engine = Engine::start_with(silence_at(44_100), |_| {});
    engine.load(1, Some(at_rate(44_100, SECONDS)));
    // Neither end falls on a sample of the engine's 48 kHz.
    let (a, b) = (4_801, 9_601);
    engine.set_loop(Some(LoopRange {
        sample_rate: 44_100,
        ..range("a", a, b).unwrap()
    }));
    engine.play(2);
    wait_for(&engine, "the loop", |state| {
        state.loop_range == Some((a, b)) && state.status == Status::Playing
    });
    for _ in 0..20 {
        sleep(Duration::from_millis(25));
        let state = engine.state();
        assert_eq!(state.loop_range, Some((a, b)));
        assert!(state.position_samples < b as i64, "{state:?}");
    }
}

#[test]
fn b_past_the_end_is_told_as_held() {
    let engine = playing("a");
    engine.set_loop(range("a", 4_800, 10 * u64::from(RATE)));
    wait_for(&engine, "the loop", |state| {
        state.loop_range == Some((4_800, SECONDS * u64::from(RATE)))
    });
}

#[test]
fn an_end_past_i64_is_refused() {
    let engine = playing("a");
    engine.set_loop(range("a", 4_800, u64::MAX));
    sleep(Duration::from_millis(200));
    assert_eq!(engine.state().loop_range, None);
}

#[test]
fn a_new_timing_keeps_a_loop_it_fits_and_forgets_one_it_does_not() {
    let engine = Engine::start_with(silence(), |_| {});
    engine.load(1, Some(spec("a")));
    // Exactly a frame at 25 fps: too short at 24.
    engine.set_loop(range("a", 4_800, 4_800 + FRAME as u64));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    let moved = TrackSpec {
        offset_frames: 90_000,
        ..spec("a")
    };
    engine.load(2, Some(moved.clone()));
    sleep(Duration::from_millis(100));
    assert_eq!(
        engine.state().loop_range,
        Some((4_800, 4_800 + FRAME as u64))
    );
    engine.load(
        3,
        Some(TrackSpec {
            rate: FrameRate::F24,
            ..moved.clone()
        }),
    );
    wait_for(&engine, "no loop", |state| {
        state.seq == 3 && state.loop_range.is_none()
    });
    // Forgotten: back at 25 fps it does not come back.
    engine.load(4, Some(moved));
    wait_for(&engine, "the load", |state| state.seq == 4);
    sleep(Duration::from_millis(100));
    assert_eq!(engine.state().loop_range, None);
}

#[test]
fn the_next_track_does_not_loop_even_with_the_same_id() {
    // Still decoding at the switch, the next track is loaded again once it is ready.
    let slow = silence();
    let loader: Loader = Arc::new(
        move |path: &Path, channels: &[u16], rate, cancel: &AtomicBool| {
            if path.ends_with("again.wav") {
                sleep(Duration::from_millis(1_500));
            }
            slow(path, channels, rate, cancel)
        },
    );
    let engine = Engine::start_with(loader, |_| {});
    engine.load(1, Some(spec("a")));
    let again = TrackSpec {
        media: Some("again.wav".into()),
        ..spec("a")
    };
    engine.set_next(Some(again), EndAction::PlayNext);
    engine.set_loop(range("a", 4_800, 9_600));
    // From past B the first one plays to its end, then the next starts.
    engine.seek(2, 3 * i64::from(RATE));
    engine.play(3);
    wait_for(&engine, "the next track", |state| {
        state.status == Status::Playing && state.position_samples < i64::from(RATE)
    });
    wait_for(&engine, "past B", |state| state.position_samples > 12_000);
    assert_eq!(engine.state().loop_range, None);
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

#[test]
fn a_loop_stays_where_it_is_heard_when_the_file_has_another_sample_rate() {
    let told = |engine: &Engine, seq, range| {
        wait_for(
            engine,
            &format!("{range:?} once {seq} is loaded"),
            |state| state.seq == seq && state.loop_range == Some(range),
        );
    };
    let engine = Engine::start_with(silence(), |_| {});
    engine.load(1, Some(spec("a")));
    // From 1 to 3 s.
    engine.set_loop(range("a", 48_000, 144_000));
    told(&engine, 1, (48_000, 144_000));
    engine.load(2, Some(at_rate(44_100, SECONDS)));
    told(&engine, 2, (44_100, 132_300));
    engine.load(3, Some(at_rate(96_000, SECONDS)));
    told(&engine, 3, (96_000, 288_000));
    // Another track between, and a file that ends before B.
    engine.load(4, Some(spec("b")));
    wait_for(&engine, "track b", |state| state.seq == 4);
    engine.load(5, Some(at_rate(44_100, 2)));
    told(&engine, 5, (44_100, 88_200));
    engine.load(6, Some(spec("a")));
    told(&engine, 6, (48_000, 144_000));
}

#[test]
fn a_loop_asked_for_at_the_new_rate_before_the_load_is_not_moved_by_it() {
    let engine = Engine::start_with(silence(), |_| {});
    engine.load(1, Some(spec("a")));
    engine.set_loop(Some(LoopRange {
        sample_rate: 44_100,
        ..range("a", 44_100, 132_300).unwrap()
    }));
    wait_for(&engine, "1 to 3 s at 48 kHz", |state| {
        state.loop_range == Some((48_000, 144_000))
    });
    engine.load(2, Some(at_rate(44_100, SECONDS)));
    wait_for(&engine, "1 to 3 s at 44.1 kHz", |state| {
        state.seq == 2 && state.loop_range == Some((44_100, 132_300))
    });
}

/// A device that renders each buffer `late` samples after it starts to be heard, or `early`
/// samples before: when late the outputs are ahead of what the music has rendered.
struct Buffers {
    frames: usize,
    late: u64,
    early: u64,
}

const BIG: usize = 8_192;

fn big_buffers(late: bool) -> Buffers {
    Buffers {
        frames: BIG,
        late: if late { BIG as u64 } else { 0 },
        early: 0,
    }
}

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

impl Devices for Buffers {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            id: None,
            name: "big".into(),
            channels: 2,
            is_default: true,
        }]
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(RATE, 2);
        let (frames, late, early) = (self.frames, self.late, self.early);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat) = (stop.clone(), health.clone());
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut clock = 0u64;
            let mut out = vec![0.0; frames * 2];
            while !stopping.load(Ordering::SeqCst) {
                let due = began.elapsed().as_nanos() as u64 * u64::from(RATE) / 1_000_000_000;
                while clock + late <= due + early {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(RATE);
                    renderer.render(&mut out, at);
                    beat.callback();
                    // As device.rs guesses it: with no block known the engine takes the device
                    // as stood after 50 ms, not after three of its buffers.
                    let block_ns = frames as u64 * 1_000_000_000 / u64::from(RATE);
                    beat.note_guessed_latency(block_ns, frames);
                    clock += frames as u64;
                }
                sleep(Duration::from_millis(2));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                id: None,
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

type Sent = Arc<Mutex<Vec<(Instant, u32)>>>;

/// Art-Net frames as they are sent, counted at 25 fps.
struct Recorder(Sent);

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        let [f, s, m, h] = [packet[14], packet[15], packet[16], packet[17]].map(u32::from);
        let frame = ((h * 60 + m) * 60 + s) * 25 + f;
        self.0.lock().unwrap().push((Instant::now(), frame));
        Ok(())
    }
}

/// Plays a loop on a device of big buffers for `seconds`, giving the Art-Net frames sent.
fn artnet_of_a_loop(a: u64, b: u64, seconds: f64) -> Vec<(Instant, u32)> {
    artnet_on(big_buffers(false), a, b, seconds)
}

fn artnet_on(device: Buffers, a: u64, b: u64, seconds: f64) -> Vec<(Instant, u32)> {
    let engine = Engine::start_with_devices(
        silence(),
        Arc::new(device),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("big"));
    let sent: Sent = Arc::default();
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
    engine.set_loop(range("a", a, b));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    engine.play(2);
    sleep(Duration::from_secs_f64(seconds));
    let sent = sent.lock().unwrap().clone();
    sent
}

/// Where the frames go back, and when.
fn jumps(sent: &[(Instant, u32)]) -> Vec<(Instant, u32)> {
    sent.windows(2)
        .filter(|pair| pair[1].1 < pair[0].1)
        .map(|pair| pair[1])
        .collect()
}

/// Up to three runs: one that sleeps woken late put off is not a check.
fn in_time(run: impl Fn() -> Result<(), String>) {
    for k in 1..=3 {
        match run() {
            Ok(()) => return,
            Err(why) => eprintln!("run {k}: {why}"),
        }
    }
    not_checked("the sleeps woke late in every run");
}

#[test]
fn the_outputs_jump_back_when_b_is_heard_not_a_buffer_later() {
    in_time(jumps_back_run);
}

fn jumps_back_run() -> Result<(), String> {
    // A inside frame 12, B inside frame 37; a buffer is more than four frames.
    let probe = SleepProbe::start();
    let sent = artnet_of_a_loop(24_000, 72_000, 3.2);
    let slept_late = probe.worst();
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    assert!(frames.iter().all(|&frame| frame <= 37), "{frames:?}");
    let jumps = jumps(&sent);
    assert!(jumps.len() >= 2, "{frames:?}");
    if jumps.iter().any(|&(_, frame)| frame != 12) {
        return out_of_time(format!("not to frame 12: {frames:?}"), slept_late);
    }
    // A second of music between jumps, give or take the sender's wait and a frame edge.
    for pair in jumps.windows(2) {
        let between = pair[1].0 - pair[0].0;
        if between.abs_diff(Duration::from_secs(1)) >= Duration::from_millis(30) {
            return out_of_time(format!("{between:?} between jumps"), slept_late);
        }
    }
    Ok(())
}

#[test]
fn a_loop_shorter_than_a_buffer_jumps_every_time() {
    for run in 1..=3 {
        match short_loop_run() {
            Ok(()) => return,
            Err(why) => eprintln!("run {run}: {why}"),
        }
    }
    not_checked("the sleeps woke late in every run");
}

fn short_loop_run() -> Result<(), String> {
    // 50 ms: frames 12 and 13, about three jumps in each buffer.
    let (a, b) = (24_000, 26_400);
    let probe = SleepProbe::start();
    let sent = artnet_of_a_loop(a, b, 2.0);
    let slept_late = probe.worst();
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    let first = jumps(&sent).first().map(|&(at, _)| at).expect("a jump");
    let looped: Vec<u32> = sent
        .iter()
        .filter(|&&(at, _)| at >= first)
        .map(|&(_, frame)| frame)
        .collect();
    assert!(
        looped.iter().all(|&frame| frame == 12 || frame == 13),
        "{frames:?}"
    );
    let jumps = jumps(&sent);
    let span = jumps.last().unwrap().0 - first;
    let expected = span.as_secs_f64() / 0.05;
    if (jumps.len() as f64) < expected * 0.9 {
        let why = format!("{} jumps in {span:?}: {frames:?}", jumps.len());
        return out_of_time(why, slept_late);
    }
    Ok(())
}

#[test]
fn outputs_ahead_of_the_music_wait_at_b_for_the_jump() {
    let sent = artnet_on(big_buffers(true), 24_000, 72_000, 3.2);
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    assert!(jumps(&sent).len() >= 2, "{frames:?}");
    assert!(frames.iter().all(|&frame| frame <= 37), "{frames:?}");
}

#[test]
fn after_a_jump_the_window_is_told_when_a_is_heard() {
    let (a, b): (i64, i64) = (24_000, 72_000);
    let engine = Engine::start_with_devices(
        silence(),
        Arc::new(big_buffers(false)),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("big"));
    engine.load(1, Some(spec("a")));
    engine.set_loop(range("a", a as u64, b as u64));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    engine.play(2);
    let until = Instant::now() + Duration::from_secs_f64(3.2);
    let (mut heard, mut untold) = (Vec::new(), 0);
    while Instant::now() < until {
        let state = engine.state();
        if state.status == Status::Playing {
            match state.heard_at_unix_ms {
                Some(at) => heard.push((state.position_samples, at)),
                None => untold += 1,
            }
        }
        sleep(Duration::from_millis(3));
    }
    assert!(untold <= 1, "{untold} reports while playing without a time");
    let ms = |samples: i64| samples as f64 * 1000.0 / f64::from(RATE);
    let (p0, h0) = heard[0];
    let start = h0 - ms(p0);
    // The first pass plays 0 to B, each later one A to B: a second.
    let first_wrap = start + ms(b);
    let off = |&(position, at): &(i64, f64)| {
        let mut best = (at - start - ms(position)).abs();
        for pass in 0..4 {
            let a_heard = first_wrap + 1000.0 * f64::from(pass);
            best = best.min((at - a_heard - ms(position - a)).abs());
        }
        best
    };
    for report in &heard {
        assert!(off(report) < 3.0, "{report:?} is {} ms off", off(report));
    }
    // Some reports come between the jump's buffer and the next one.
    let just_after = heard
        .iter()
        .filter(|&&(position, at)| at > first_wrap && position < a + BIG as i64)
        .count();
    assert!(just_after >= 5, "{just_after} reports just after a jump");
}

fn artnet_engine(device: Buffers) -> (Engine, Sent) {
    let engine = Engine::start_with_devices(
        silence(),
        Arc::new(device),
        StreamConfig::in_memory_only(),
        |_| {},
    );
    engine.set_device(Some("big"));
    let sent: Sent = Arc::default();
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
    (engine, sent)
}

#[test]
fn a_loop_set_behind_the_playhead_lets_the_timecode_go_on() {
    let (engine, sent) = artnet_engine(big_buffers(false));
    engine.play(2);
    sleep(Duration::from_secs(1));
    // Marking the bar just heard: A and B are both behind.
    engine.set_loop(range("a", 4_800, 9_600));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    let set = Instant::now();
    sleep(Duration::from_secs(1));
    let sent = sent.lock().unwrap().clone();
    let after: Vec<u32> = sent
        .iter()
        .filter(|&&(at, _)| at > set)
        .map(|&(_, frame)| frame)
        .collect();
    assert!(after.len() >= 20, "{after:?}");
    assert!(
        after.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "{after:?}"
    );
}

#[test]
fn clearing_the_loop_lets_the_timecode_waiting_at_b_go_on() {
    for run in 1..=3 {
        match clearing_run() {
            Ok(()) => return,
            Err(why) => eprintln!("run {run}: {why}"),
        }
    }
    not_checked("the sleeps woke late in every run");
}

fn clearing_run() -> Result<(), String> {
    // The outputs run ahead of the music, so they wait at B before the music gets there.
    let (engine, sent) = artnet_engine(big_buffers(true));
    engine.set_loop(range("a", 24_000, 72_000));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    let probe = SleepProbe::start();
    engine.play(2);
    let until = Instant::now() + Duration::from_secs(3);
    while sent
        .lock()
        .unwrap()
        .last()
        .is_none_or(|&(_, frame)| frame < 37)
    {
        assert!(Instant::now() < until, "frame 37 never went");
        sleep(Duration::from_millis(1));
    }
    engine.set_loop(None);
    sleep(Duration::from_millis(800));
    let slept_late = probe.worst();
    let sent = sent.lock().unwrap().clone();
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    // Cleared once B was heard, it has rightly jumped.
    if !jumps(&sent).is_empty() {
        return out_of_time(format!("jumped: {frames:?}"), slept_late);
    }
    let at = |wanted: u32| {
        sent.iter()
            .find(|&&(_, frame)| frame == wanted)
            .unwrap_or_else(|| panic!("frame {wanted}: {frames:?}"))
            .0
    };
    // Frame 37 is on the line, frame 0 is not: a late frame 0 would hide a wait at B. The
    // music device tells of its buffers up to one late.
    let late = (at(38) - at(37)).saturating_sub(Duration::from_millis(40));
    if late >= Duration::from_millis(200) {
        return out_of_time(format!("{late:?} late: {frames:?}"), slept_late);
    }
    if frames.last().is_none_or(|&frame| frame <= 50) {
        return out_of_time(format!("stopped short: {frames:?}"), slept_late);
    }
    Ok(())
}

#[test]
fn small_buffers_far_ahead_of_the_ear_keep_every_jump_in_time() {
    // Runs where sleeps woke late (macOS coalescing timers) are excused, which hides the same on a
    // busy Mac: the real-Mac bench decides whether senders need a time-constraint policy.
    for run in 1..=3 {
        match small_buffers_run() {
            Ok(()) => return,
            Err(why) => eprintln!("run {run}: {why}"),
        }
    }
    not_checked("the sleeps woke late in every run");
}

fn not_checked(why: &str) {
    // Past libtest's capture, which shows only what failing tests print.
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(std::io::stderr(), "{test} not checked: {why}");
}

const SLEEP_LATE: Duration = Duration::from_millis(5);

struct SleepProbe {
    stop: Arc<AtomicBool>,
    worst_ns: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl SleepProbe {
    fn start() -> SleepProbe {
        let stop = Arc::new(AtomicBool::new(false));
        let worst_ns = Arc::new(AtomicU64::new(0));
        let (stopping, worst) = (stop.clone(), worst_ns.clone());
        let thread = std::thread::spawn(move || {
            let _ = set_current_thread_priority(ThreadPriority::Max);
            let wait = Duration::from_millis(5);
            while !stopping.load(Ordering::SeqCst) {
                let at = Instant::now();
                spin_sleep::sleep(wait);
                let late = at.elapsed().saturating_sub(wait).as_nanos() as u64;
                worst.fetch_max(late, Ordering::SeqCst);
            }
        });
        SleepProbe {
            stop,
            worst_ns,
            thread: Some(thread),
        }
    }

    fn worst(mut self) -> Duration {
        self.stop_now();
        Duration::from_nanos(self.worst_ns.load(Ordering::SeqCst))
    }

    fn stop_now(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Drop for SleepProbe {
    fn drop(&mut self) {
        self.stop_now();
    }
}

fn out_of_time(why: String, slept_late: Duration) -> Result<(), String> {
    assert!(slept_late >= SLEEP_LATE, "{why}");
    Err(format!("{why} (a sleep woke {slept_late:?} late)"))
}

fn small_buffers_run() -> Result<(), String> {
    // 128-frame buffers rendered half a second before they are heard.
    let device = Buffers {
        frames: 128,
        late: 0,
        early: 24_000,
    };
    let (engine, sent) = artnet_engine(device);
    engine.set_loop(range("a", 24_000, 72_000));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    let probe = SleepProbe::start();
    engine.play(2);
    sleep(Duration::from_millis(700));
    let state = engine.state();
    let (unix, instant) = (std::time::SystemTime::now(), Instant::now());
    let heard_ms = state.heard_at_unix_ms.expect("playing");
    sleep(Duration::from_millis(2_500));
    let slept_late = probe.worst();
    let sent = sent.lock().unwrap().clone();
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    let unix_ms = |at: Instant| {
        let since = unix.duration_since(std::time::UNIX_EPOCH).unwrap();
        let after = at.saturating_duration_since(instant).as_secs_f64();
        let before = instant.saturating_duration_since(at).as_secs_f64();
        (since.as_secs_f64() + after - before) * 1000.0
    };
    // In the first pass each frame goes when its first sample is heard.
    let ms = |samples: i64| samples as f64 * 1000.0 / f64::from(RATE);
    let first_pass = sent.iter().take_while(|&&(_, frame)| frame < 37);
    for &(at, frame) in first_pass.filter(|&&(_, frame)| frame > 0) {
        let due = heard_ms + ms(i64::from(frame) * FRAME - state.position_samples);
        let off = unix_ms(at) - due;
        if off.abs() >= 15.0 {
            return out_of_time(
                format!("frame {frame} {off} ms off: {frames:?}"),
                slept_late,
            );
        }
    }
    assert!(frames.iter().all(|&frame| frame <= 37), "{frames:?}");
    let jumps = jumps(&sent);
    assert!(jumps.len() >= 2, "{frames:?}");
    for &(at, frame) in &jumps {
        assert_eq!(frame, 12, "{frames:?}");
        // A is heard 1.5 s, 2.5 s, ... after the first sample.
        let since_start = unix_ms(at) - (heard_ms - ms(state.position_samples));
        let rounds = (since_start - 1_500.0) / 1_000.0;
        let off = (rounds - rounds.round()) * 1_000.0;
        if off.abs() >= 15.0 {
            return out_of_time(format!("a jump {off} ms off: {frames:?}"), slept_late);
        }
    }
    Ok(())
}

#[test]
fn past_the_most_jumps_in_a_buffer_the_timecode_holds_at_b() {
    // 683 ms buffers and a loop of one frame: 17 jumps a buffer, more than are kept.
    let device = Buffers {
        frames: 32_768,
        late: 0,
        early: 0,
    };
    let sent = artnet_on(device, 24_000, 25_920, 3.0);
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    assert!(frames.iter().all(|&frame| frame <= 13), "{frames:?}");
    assert!(jumps(&sent).len() >= 10, "{frames:?}");
}

#[test]
fn b_moved_before_a_jump_is_heard_holds_only_the_rounds_after_it() {
    for run in 1..=3 {
        match b_moved_run() {
            Ok(()) => return,
            Err(why) => eprintln!("run {run}: {why}"),
        }
    }
    not_checked("the sleeps woke late in every run");
}

/// Frame 37 is heard for the last 20 ms before the old B: a sender that wakes later has lost it.
const FRAME_37_HEARD: Duration = Duration::from_millis(20);

fn b_moved_run() -> Result<(), String> {
    // Rendered half a second ahead: the jump at the old B is published before B is heard.
    let probe = SleepProbe::start();
    let device = Buffers {
        frames: 128,
        late: 0,
        early: 24_000,
    };
    let (engine, sent) = artnet_engine(device);
    engine.set_loop(range("a", 24_000, 72_000));
    wait_for(&engine, "the loop", |state| state.loop_range.is_some());
    engine.play(2);
    let until = Instant::now() + Duration::from_secs(3);
    while sent
        .lock()
        .unwrap()
        .last()
        .is_none_or(|&(_, frame)| frame < 30)
    {
        assert!(Instant::now() < until, "frame 30 never went");
        sleep(Duration::from_millis(1));
    }
    // The music has already jumped back at 1.5 s; the ear is still in the first pass.
    engine.set_loop(range("a", 24_000, 62_400));
    sleep(Duration::from_millis(2_500));
    let slept_late = probe.worst();
    let sent = sent.lock().unwrap().clone();
    let frames: Vec<u32> = sent.iter().map(|&(_, frame)| frame).collect();
    let jumps = jumps(&sent);
    let first_jump = jumps.first().expect("a jump").0;
    let first_pass: Vec<u32> = sent
        .iter()
        .filter(|&&(at, _)| at < first_jump)
        .map(|&(_, frame)| frame)
        .collect();
    // Up to the old B, every frame as it was heard; never a frame at or past B.
    if first_pass.last() != Some(&37) {
        let why = format!(
            "the first pass ended at {:?}: {frames:?}",
            first_pass.last()
        );
        assert!(slept_late >= FRAME_37_HEARD, "{why}");
        return Err(format!("{why} (a sleep woke {slept_late:?} late)"));
    }
    if first_pass.windows(2).any(|pair| pair[1] > pair[0] + 1) {
        return out_of_time(format!("a frame left out: {frames:?}"), slept_late);
    }
    assert!(frames.iter().all(|&frame| frame <= 37), "{frames:?}");
    // Later rounds stop at the new B, inside frame 32.
    let later = sent.iter().filter(|&&(at, _)| at >= first_jump);
    assert!(later.clone().all(|&(_, frame)| frame <= 32), "{frames:?}");
    assert!(jumps.len() >= 3, "{frames:?}");
    Ok(())
}

#[test]
fn with_a_delay_the_position_goes_back_to_a_when_the_jump_is_heard() {
    let (a, b) = (i64::from(RATE) / 2, i64::from(RATE) * 3 / 2);
    let engine = Engine::start_with(silence(), |_| {});
    engine.set_output_delay(Duration::from_millis(200));
    engine.load(1, Some(spec("a")));
    engine.set_loop(range("a", a as u64, b as u64));
    wait_for(&engine, "the loop", |state| {
        state.loop_range == Some((a as u64, b as u64))
    });
    engine.play(2);
    let until = Instant::now() + Duration::from_secs(3);
    let (mut told, mut window) = (Vec::new(), Vec::new());
    while Instant::now() < until {
        let state = engine.state();
        let now = Instant::now();
        told.push((now, state.position_samples));
        // Where the video window puts it: the position, moved on by the time since it was heard.
        if let Some(heard_at) = state.heard_at_unix_ms {
            let unix_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs_f64()
                * 1e3;
            let since = (unix_ms - heard_at) / 1e3 * f64::from(RATE);
            window.push((now, state.position_samples + since as i64));
        }
        sleep(Duration::from_millis(2));
    }
    let (read, checked) = goes_back_when_heard(&told, b, "the position");
    assert!(read >= 1, "no wrap was read: {:?}", told.last());
    let (read, checked_window) = goes_back_when_heard(&window, b, "the window");
    assert!(
        read >= 1,
        "no wrap of the window was read: {:?}",
        window.last()
    );
    if checked == 0 || checked_window == 0 {
        not_checked("the reads woke late");
    }
}

#[test]
fn with_a_delay_a_seek_right_after_play_is_told_at_once() {
    in_time(|| {
        let engine = Engine::start_with(silence(), |_| {});
        engine.set_output_delay(Duration::from_millis(200));
        engine.load(1, Some(spec("a")));
        engine.play(2);
        wait_for(&engine, "play", |state| state.status == Status::Playing);
        told_at_once(&engine, 3, 3 * i64::from(RATE))
    });
}

#[test]
fn with_a_delay_a_seek_is_told_at_once() {
    in_time(|| {
        let engine = Engine::start_with(silence(), |_| {});
        engine.set_output_delay(Duration::from_millis(200));
        engine.load(1, Some(spec("a")));
        engine.play(2);
        wait_for(&engine, "play", |state| state.status == Status::Playing);
        sleep(Duration::from_millis(400));
        told_at_once(&engine, 3, 3 * i64::from(RATE))
    });
}

#[test]
fn with_a_delay_a_seek_to_a_in_the_loop_is_told_at_once() {
    in_time(|| {
        let (a, b) = (i64::from(RATE) / 2, i64::from(RATE) * 3 / 2);
        let engine = Engine::start_with(silence(), |_| {});
        engine.set_output_delay(Duration::from_millis(200));
        engine.load(1, Some(spec("a")));
        engine.set_loop(range("a", a as u64, b as u64));
        wait_for(&engine, "the loop", |state| {
            state.loop_range == Some((a as u64, b as u64))
        });
        engine.play(2);
        wait_for(&engine, "mid-loop", |state| {
            state.position_samples >= i64::from(RATE) * 9 / 10
        });
        told_at_once(&engine, 3, a)
    });
}

#[test]
fn with_a_delay_a_seek_just_short_of_b_is_told_at_once_and_wraps_once() {
    in_time(|| seek_short_of_b(i64::from(RATE) / 20));
}

#[test]
fn with_a_delay_a_seek_that_wraps_in_its_first_block_is_told_at_once() {
    in_time(|| seek_short_of_b(i64::from(RATE) / 1000));
}

/// Its jump to A is rendered before the seek is heard.
fn seek_short_of_b(short: i64) -> Result<(), String> {
    let (a, b) = (i64::from(RATE) / 2, i64::from(RATE) * 3 / 2);
    let engine = Engine::start_with(silence(), |_| {});
    engine.set_output_delay(Duration::from_millis(200));
    engine.load(1, Some(spec("a")));
    engine.set_loop(range("a", a as u64, b as u64));
    wait_for(&engine, "the loop", |state| {
        state.loop_range == Some((a as u64, b as u64))
    });
    engine.play(2);
    wait_for(&engine, "mid-loop", |state| {
        state.position_samples >= i64::from(RATE) * 9 / 10
    });
    let target = b - short;
    let probe = SleepProbe::start();
    let asked = Instant::now();
    engine.seek(3, target);
    let (mut told, mut wrapped) = (None, false);
    while asked.elapsed() < Duration::from_millis(600) {
        let at = engine.state().position_samples;
        if told.is_none() && at >= target {
            told = Some(asked.elapsed());
        }
        if told.is_some() {
            wrapped |= at < target;
            assert!(
                !(wrapped && at >= target),
                "back up to {at} after the jump to A"
            );
        }
        sleep(Duration::from_millis(1));
    }
    let told = told.unwrap_or_else(|| panic!("never told: {:?}", engine.state()));
    assert!(wrapped, "never went back to A: {:?}", engine.state());
    if told >= Duration::from_millis(150) {
        return out_of_time(format!("told {told:?} after the seek"), probe.worst());
    }
    Ok(())
}

/// As the operator asked it: told within a block or two, though heard the delay later, and
/// never before it once told.
fn told_at_once(engine: &Engine, seq: u64, target: i64) -> Result<(), String> {
    let probe = SleepProbe::start();
    let asked = Instant::now();
    engine.seek(seq, target);
    let mut told = None;
    while asked.elapsed() < Duration::from_millis(600) {
        let state = engine.state();
        let at = state.position_samples;
        if state.status == Status::Playing {
            if told.is_none() && (target..target + i64::from(RATE) / 10).contains(&at) {
                told = Some(asked.elapsed());
            }
            assert!(
                told.is_none() || at >= target,
                "back to {at} after the seek to {target}"
            );
        }
        sleep(Duration::from_millis(1));
    }
    let told = told.unwrap_or_else(|| panic!("never told: {:?}", engine.state()));
    if told >= Duration::from_millis(150) {
        return out_of_time(format!("told {told:?} after the seek"), probe.worst());
    }
    Ok(())
}

/// Each step back is from near B, and what it steps back to moves on at once. Gives the steps
/// back to A that were read, and how many of them were read close enough to check.
fn goes_back_when_heard(seen: &[(Instant, i64)], b: i64, what: &str) -> (usize, usize) {
    let near = i64::from(RATE) / 20;
    // The window's two clocks are read apart: a preempted read moves it back a little.
    let wrap = i64::from(RATE) / 4;
    // Reads further apart than this say nothing of when a step was told.
    let dense = Duration::from_millis(20);
    let (mut read, mut checked) = (0, 0);
    for (index, pair) in seen.windows(2).enumerate() {
        let ((was_at, was), (back_at, back)) = (pair[0], pair[1]);
        if back > was - wrap {
            continue;
        }
        read += 1;
        if back_at - was_at > dense {
            continue;
        }
        // Told for long before the step, the report stalled: the step is late, not early.
        let first = seen[..=index]
            .iter()
            .rposition(|&(_, position)| position != was);
        let since = first.map_or(seen[0].0, |first| seen[first + 1].0);
        if was_at - since > dense {
            continue;
        }
        assert!(
            was >= b - near,
            "{what} back to {back} from {was}, B is {b}"
        );
        let after = &seen[index + 1..];
        let Some(moved) = after.iter().position(|&(_, position)| position != back) else {
            continue;
        };
        if after[moved].0 - after[moved - 1].0 > dense {
            continue;
        }
        let stood = after[moved - 1].0 - back_at;
        assert!(
            stood < Duration::from_millis(60),
            "{what} stood at {back} {stood:?}"
        );
        checked += 1;
    }
    (read, checked)
}
