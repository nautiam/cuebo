//! LTC on a second audio device, timed by the music device's clock: virtual time, no sleeping.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cuebo_engine::{
    follow, Anchor, ChannelSource, Command, Core, FollowConfig, FollowMode, LoadedTrack, Media,
    Smoother, TimeMap, MAX_CHANNELS,
};
use timecode::ltc::{render_ltc, LtcDecoder};
use timecode::{sample_at_frame, FrameRate};

const AMPLITUDE: f32 = 0.5;
const RATES: [FrameRate; 4] = [
    FrameRate::F24,
    FrameRate::F25,
    FrameRate::F2997Df,
    FrameRate::F30,
];
const SAMPLE_RATES: [u32; 2] = [44_100, 48_000];
/// 01:00:00:00 at 25 fps; any start works, a late one checks the offset is applied.
const OFFSET_FRAMES: u64 = 90_000;

/// Silent music: a track without media does not play.
fn ltc_track(sample_rate: u32, rate: FrameRate, frames: i64) -> Arc<LoadedTrack> {
    let silence = vec![0.0; frames as usize].into_boxed_slice();
    Arc::new(LoadedTrack {
        id: "a".into(),
        media: Some(cuebo_engine::Music::Memory(Arc::new(Media {
            sample_rate,
            left: silence.clone(),
            right: silence,
        }))),
        frames,
        pre_roll: 0,
        rate,
        offset_frames: OFFSET_FRAMES,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    })
}

/// One channel, LTC on it, the track loaded and playing.
fn ltc_core(sample_rate: u32, rate: FrameRate, frames: i64) -> Core {
    let mut core = Core::new(sample_rate, 1);
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[0] = ChannelSource::Ltc;
    core.apply(Command::Routing(routes));
    core.apply(Command::Gains {
        music: 1.0,
        ltc: AMPLITUDE,
    });
    core.apply(Command::Load {
        seq: 1,
        track: Some(ltc_track(sample_rate, rate, frames)),
    });
    core
}

fn rendered(core: &mut Core, len: usize, block: usize) -> Vec<f32> {
    let mut all = Vec::with_capacity(len + block);
    let mut out = vec![0.0; block];
    while all.len() < len {
        core.render(&mut out);
        all.extend_from_slice(&out);
    }
    all.truncate(len);
    all
}

fn ltc_from(first: i64, len: usize, sample_rate: u32, rate: FrameRate) -> Vec<f32> {
    let mut out = vec![0.0; len];
    render_ltc(&mut out, first, OFFSET_FRAMES, sample_rate, rate, AMPLITUDE);
    out
}

#[test]
fn one_device_ltc_is_still_the_pure_waveform_of_the_position() {
    for sample_rate in SAMPLE_RATES {
        for rate in RATES {
            let seconds = 3 * sample_rate as usize;
            let mut core = ltc_core(sample_rate, rate, 60 * i64::from(sample_rate));
            core.apply(Command::Play { seq: 2 });
            let heard = rendered(&mut core, seconds, 333);
            assert!(
                heard == ltc_from(0, seconds, sample_rate, rate),
                "{sample_rate} Hz, {rate:?}"
            );

            // A seek inside a frame is silent up to the next frame's edge.
            let to = 10 * i64::from(sample_rate) + 123;
            core.apply(Command::Seek {
                seq: 3,
                position: to,
            });
            let heard = rendered(&mut core, seconds, 512);
            let edge = sample_at_frame(
                timecode::frame_at_sample(to, sample_rate, rate) + 1,
                sample_rate,
                rate,
            );
            let quiet = (edge - to) as usize;
            assert!(heard[..quiet].iter().all(|&v| v == 0.0), "{rate:?}");
            assert!(
                heard[quiet..] == ltc_from(edge, seconds - quiet, sample_rate, rate)[..],
                "{sample_rate} Hz, {rate:?} after a seek"
            );
        }
    }
}

/// A small deterministic generator, so the jitter is the same on every run.
struct Lcg(u64);

impl Lcg {
    /// Uniform in -1..1.
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// A device's clock in virtual time: callbacks of `block` samples at `sample_rate` off by
/// `ppm`, each sample heard `latency_ns` after its callback, reported with up to `jitter_ns`.
#[derive(Clone, Copy, Debug)]
struct FakeClock {
    sample_rate: u32,
    ppm: f64,
    latency_ns: f64,
    block: usize,
    jitter_ns: f64,
    /// When its first callback comes.
    start_ns: f64,
}

impl FakeClock {
    fn real_rate(&self) -> f64 {
        f64::from(self.sample_rate) * (1.0 + self.ppm * 1e-6)
    }

    fn callback_ns(&self, n: u64) -> f64 {
        self.start_ns + (n * self.block as u64) as f64 / self.real_rate() * 1e9
    }

    /// When sample `sample` really reaches the listener.
    fn heard_ns(&self, sample: f64) -> f64 {
        self.start_ns + sample / self.real_rate() * 1e9 + self.latency_ns
    }
}

/// The second device's callback, in the spike: timed by the music's `TimeMap`.
struct SpikeRenderer {
    sample_rate: u32,
    music_rate: u32,
    rate: FrameRate,
    music: Smoother,
    own: Smoother,
    /// The LTC sample, at this device's rate, that the next output sample plays.
    next: Option<i64>,
    slip: bool,
}

/// Past this the renderer jumps instead of slipping: a seek, not drift.
const JUMP_SAMPLES: f64 = 2_000.0;

impl SpikeRenderer {
    fn new(sample_rate: u32, music_rate: u32, rate: FrameRate, slip: bool) -> Self {
        SpikeRenderer {
            sample_rate,
            music_rate,
            rate,
            music: Smoother::new(music_rate),
            own: Smoother::new(sample_rate),
            next: None,
            slip,
        }
    }

    fn render(&mut self, out: &mut [f32], first: i64, heard_at: u64, map: &TimeMap) {
        self.music.update(map.read());
        self.own.update(Anchor {
            position: first,
            at_nanos: heard_at,
            playing: true,
            generation: 1,
            loads: 1,
        });
        let at = self.own.nanos_at(first);
        let whole = self.music.position_at(at);
        let step = self.music.nanos_at(whole + 1) as f64 - self.music.nanos_at(whole) as f64;
        let into = (at as f64 - self.music.nanos_at(whole) as f64) / step.max(1.0);
        let target =
            (whole as f64 + into) * f64::from(self.sample_rate) / f64::from(self.music_rate);
        let next = match self.next {
            Some(next) if (target - next as f64).abs() < JUMP_SAMPLES => {
                let off = target - next as f64;
                // Drift is a few samples a second: one sample a callback keeps up, and a
                // jittery reading cannot cut a bit short.
                if self.slip && off.abs() >= 1.0 {
                    next + off.signum() as i64
                } else {
                    next
                }
            }
            _ => target.round() as i64,
        };
        render_ltc(
            out,
            next,
            OFFSET_FRAMES,
            self.sample_rate,
            self.rate,
            AMPLITUDE,
        );
        self.next = Some(next + out.len() as i64);
    }
}

/// Plays into a decoder and keeps how far each frame edge is from the music's.
struct NullDevice {
    clock: FakeClock,
    music: FakeClock,
    rate: FrameRate,
    decoder: LtcDecoder,
    /// How many samples after a frame's true edge the decoder reports it.
    decoder_lag: f64,
    errors_ns: Vec<f64>,
    from_ns: f64,
}

/// The decoder's lag on the pure waveform, so it is not counted against the renderer.
fn decoder_lag(sample_rate: u32, rate: FrameRate) -> f64 {
    let (num, den) = rate.exact();
    let wave = ltc_from(0, 10 * sample_rate as usize, sample_rate, rate);
    let lags: Vec<f64> = LtcDecoder::new(sample_rate)
        .push(&wave)
        .iter()
        .filter_map(|frame| {
            let number = frame.timecode.to_frame_number(rate).ok()?;
            let edge = (number + 1 - OFFSET_FRAMES) as f64 * den as f64 / num as f64;
            Some(frame.end_sample as f64 - edge * f64::from(sample_rate))
        })
        .collect();
    lags.iter().sum::<f64>() / lags.len() as f64
}

impl NullDevice {
    fn play(&mut self, samples: &[f32]) {
        let (num, den) = self.rate.exact();
        for frame in self.decoder.push(samples) {
            let Ok(number) = frame.timecode.to_frame_number(self.rate) else {
                continue;
            };
            // `end_sample` is the first sample of the frame after the one decoded.
            let edge = (number + 1) as i64 - OFFSET_FRAMES as i64;
            let edge_seconds = edge as f64 * den as f64 / num as f64;
            let music_ns = self
                .music
                .heard_ns(edge_seconds * f64::from(self.music.sample_rate));
            let heard_ns = self
                .clock
                .heard_ns(frame.end_sample as f64 - self.decoder_lag);
            if heard_ns >= self.from_ns {
                self.errors_ns.push(heard_ns - music_ns);
            }
        }
    }
}

struct Measured {
    p99_ms: f64,
    max_ms: f64,
    frames: usize,
}

/// The music device at its exact rate plays from 0; the LTC device runs `ppm` off it.
fn measure(
    music_rate: u32,
    ltc_rate: u32,
    rate: FrameRate,
    ppm: f64,
    seconds: f64,
    slip: bool,
) -> Measured {
    let renderer = SpikeRenderer::new(ltc_rate, music_rate, rate, slip);
    measure_on(
        music_rate,
        ltc_rate,
        rate,
        ppm,
        seconds,
        Second::Spike(renderer),
        1e6,
    )
}

fn measure_real(
    music_rate: u32,
    ltc_rate: u32,
    rate: FrameRate,
    ppm: f64,
    seconds: f64,
) -> Measured {
    let map = Arc::new(TimeMap::default());
    let (mut control, renderer) = ltc_out(map.clone(), ltc_rate, 1);
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[0] = ChannelSource::Ltc;
    assert!(control.send(LtcCommand::Routing(routes)));
    assert!(control.send(LtcCommand::Gain(AMPLITUDE)));
    assert!(control.send(LtcCommand::Feed(LtcFeed {
        engine_rate: music_rate,
        track: Some(LtcTrack {
            rate,
            origin: OFFSET_FRAMES,
            end: i64::MAX,
        }),
        loads: 1,
        next: None,
    })));
    measure_on(
        music_rate,
        ltc_rate,
        rate,
        ppm,
        seconds,
        Second::Real(Box::new(renderer), map),
        1e6,
    )
}

/// What plays on the second device.
enum Second {
    Spike(SpikeRenderer),
    Real(Box<LtcRenderer>, Arc<TimeMap>),
}

fn measure_on(
    music_rate: u32,
    ltc_rate: u32,
    rate: FrameRate,
    ppm: f64,
    seconds: f64,
    mut second: Second,
    jitter_ns: f64,
) -> Measured {
    let music = FakeClock {
        sample_rate: music_rate,
        ppm: 0.0,
        latency_ns: 12e6,
        block: 512,
        jitter_ns,
        start_ns: 0.0,
    };
    let clock = FakeClock {
        sample_rate: ltc_rate,
        ppm,
        latency_ns: 27e6,
        block: 441,
        jitter_ns,
        start_ns: 3.7e6,
    };
    let map: Arc<TimeMap> = match &second {
        Second::Real(_, map) => map.clone(),
        Second::Spike(_) => Arc::default(),
    };
    let mut device = NullDevice {
        clock,
        music,
        rate,
        decoder: LtcDecoder::new(ltc_rate),
        decoder_lag: decoder_lag(ltc_rate, rate),
        errors_ns: Vec::new(),
        // The clocks settle first.
        from_ns: 5e9,
    };
    let mut noise = Lcg(7);
    let mut out = vec![0.0; clock.block];
    let (mut n1, mut n2) = (0u64, 0u64);
    let end_ns = seconds * 1e9;
    while clock.callback_ns(n2) < end_ns {
        // The music's callbacks due before this one have published.
        while music.callback_ns(n1) <= clock.callback_ns(n2) {
            let position = n1 * music.block as u64;
            let heard = music.heard_ns(position as f64) + noise.next() * music.jitter_ns;
            map.publish(Anchor {
                position: position as i64,
                at_nanos: heard as u64,
                playing: true,
                generation: 1,
                loads: 1,
            });
            n1 += 1;
        }
        // Before the music has published there is nothing to follow.
        if n1 > 1 {
            let first = n2 * clock.block as u64;
            let heard = clock.heard_ns(first as f64) + noise.next() * clock.jitter_ns;
            match &mut second {
                Second::Spike(renderer) => {
                    renderer.render(&mut out, first as i64, heard as u64, &map)
                }
                Second::Real(renderer, _) => renderer.render(&mut out, heard as u64),
            }
        } else {
            out.fill(0.0);
        }
        device.play(&out);
        n2 += 1;
    }
    assert!(!device.errors_ns.is_empty(), "nothing heard");
    let mut errors: Vec<f64> = device.errors_ns.iter().map(|e| e.abs()).collect();
    errors.sort_by(f64::total_cmp);
    let at = |q: f64| errors[((errors.len() - 1) as f64 * q).round() as usize] / 1e6;
    Measured {
        p99_ms: at(0.99),
        max_ms: at(1.0),
        frames: errors.len(),
    }
}

const PPMS: [f64; 5] = [0.0, 100.0, -100.0, 200.0, -200.0];

fn check(seconds: f64) {
    for music_rate in SAMPLE_RATES {
        for ltc_rate in SAMPLE_RATES {
            for rate in RATES {
                for ppm in PPMS {
                    let m = measure(music_rate, ltc_rate, rate, ppm, seconds, true);
                    println!(
                        "{music_rate} -> {ltc_rate} Hz, {rate:?}, {ppm:+} ppm: p99 {:.3} ms, max {:.3} ms, {} frames",
                        m.p99_ms, m.max_ms, m.frames
                    );
                    let frames = (seconds - 6.0) * rate.exact().0 as f64 / rate.exact().1 as f64;
                    assert!(m.frames as f64 >= frames * 0.99, "{} frames", m.frames);
                    assert!(
                        m.p99_ms <= 1.0,
                        "{music_rate} -> {ltc_rate} Hz, {rate:?}, {ppm} ppm"
                    );
                }
            }
        }
    }
}

#[test]
fn ltc_on_a_drifting_second_device_stays_within_a_millisecond() {
    check(120.0);
}

/// The spike's measurement, for the report: `cargo test --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn ltc_on_a_drifting_second_device_for_half_an_hour() {
    check(1800.0);
}

/// How the error grows with the jitter of the callbacks' timestamps, for the report.
#[test]
#[ignore]
fn ltc_error_against_callback_jitter() {
    for jitter_ms in [0.0, 0.5, 1.0, 2.0, 3.0, 5.0] {
        for ppm in [0.0, 200.0, -200.0] {
            let renderer = SpikeRenderer::new(44_100, 48_000, FrameRate::F25, true);
            let second = Second::Spike(renderer);
            let m = measure_on(
                48_000,
                44_100,
                FrameRate::F25,
                ppm,
                300.0,
                second,
                jitter_ms * 1e6,
            );
            println!(
                "jitter {jitter_ms} ms, {ppm:+} ppm: p99 {:.3} ms, max {:.3} ms",
                m.p99_ms, m.max_ms
            );
        }
    }
}

#[test]
fn without_slipping_the_drift_shows() {
    let m = measure(48_000, 48_000, FrameRate::F25, 200.0, 120.0, false);
    // 200 ppm for two minutes is 24 ms.
    assert!(m.max_ms > 10.0, "max {} ms", m.max_ms);
}

// The renderer itself, behind a music device that is a real `Core`.

use std::collections::{HashMap, HashSet};

use cuebo_engine::{
    ltc_out, EndAction, LtcCommand, LtcControl, LtcFeed, LtcNext, LtcRenderer, LtcTrack, Status,
};
use timecode::Timecode;

const MUSIC_RATE: u32 = 48_000;
const LTC_RATE: u32 = 44_100;
const LTC_CHANNELS: usize = 2;
/// Frames that end before this have the clocks still settling.
const SETTLED_NS: f64 = 5e9;
const MATCH_MS: f64 = 1.0;

fn key(timecode: Timecode) -> u32 {
    let Timecode {
        hours,
        minutes,
        seconds,
        frames,
    } = timecode;
    u32::from(hours) * 1_000_000
        + u32::from(minutes) * 10_000
        + u32::from(seconds) * 100
        + u32::from(frames)
}

/// The LTC frames a device played, each with when its end was heard.
#[derive(Default)]
struct Heard {
    frames: Vec<(u32, f64)>,
    last_sound_ns: f64,
}

impl Heard {
    fn push(&mut self, decoder: &mut LtcDecoder, clock: &FakeClock, first: u64, mono: &[f32]) {
        for frame in decoder.push(mono) {
            self.frames
                .push((key(frame.timecode), clock.heard_ns(frame.end_sample as f64)));
        }
        if let Some(last) = mono.iter().rposition(|&v| v != 0.0) {
            self.last_sound_ns = clock.heard_ns((first + last as u64) as f64);
        }
    }
}

fn silent_track(
    id: &str,
    rate: FrameRate,
    origin: u64,
    seconds: u32,
    pre_roll: i64,
) -> Arc<LoadedTrack> {
    silent_track_at(MUSIC_RATE, id, rate, origin, seconds, pre_roll)
}

fn silent_track_at(
    sample_rate: u32,
    id: &str,
    rate: FrameRate,
    origin: u64,
    seconds: u32,
    pre_roll: i64,
) -> Arc<LoadedTrack> {
    let silence = vec![0.0; (seconds * sample_rate) as usize].into_boxed_slice();
    Arc::new(LoadedTrack {
        id: id.into(),
        media: Some(cuebo_engine::Music::Memory(Arc::new(Media {
            sample_rate,
            left: silence.clone(),
            right: silence,
        }))),
        frames: i64::from(seconds * sample_rate),
        pre_roll,
        rate,
        offset_frames: origin,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    })
}

fn to_ltc_track(track: &LoadedTrack) -> LtcTrack {
    LtcTrack {
        rate: track.rate,
        origin: track.offset_frames,
        end: track.frames,
    }
}

/// The music device: a `Core` run as `Renderer` runs it, with LTC on its one channel.
struct Music {
    core: Core,
    clock: FakeClock,
    map: Arc<TimeMap>,
    /// Commands with the load number a Load or Next gives its track.
    queued: Vec<(Command, Option<u64>)>,
    loads: u64,
    pending: Option<u64>,
    n: u64,
    out: Vec<f32>,
    decoder: LtcDecoder,
    heard: Heard,
}

struct LtcDevice {
    renderer: LtcRenderer,
    control: LtcControl,
    clock: FakeClock,
    n: u64,
    out: Vec<f32>,
    decoder: LtcDecoder,
    heard: Heard,
    /// Sound on a channel not routed to LTC.
    stray: bool,
}

/// What the app knows of the tracks: what it feeds the LTC device.
struct App {
    numbered: u64,
    track: Option<(Arc<LoadedTrack>, u64)>,
    next: Option<(Arc<LoadedTrack>, u64, EndAction)>,
    refeed_at: Option<f64>,
}

struct World {
    music: Music,
    ltc: LtcDevice,
    app: App,
    noise: Lcg,
    seq: u64,
}

fn music_clock() -> FakeClock {
    FakeClock {
        sample_rate: MUSIC_RATE,
        ppm: 0.0,
        latency_ns: 12e6,
        block: 512,
        jitter_ns: 1e6,
        start_ns: 0.0,
    }
}

fn ltc_clock(ppm: f64) -> FakeClock {
    FakeClock {
        sample_rate: LTC_RATE,
        ppm,
        latency_ns: 27e6,
        block: 441,
        jitter_ns: 1e6,
        start_ns: 3.7e6,
    }
}

fn music_core(sample_rate: u32) -> Core {
    let mut core = Core::new(sample_rate, 1);
    let mut routes = [ChannelSource::Mute; MAX_CHANNELS];
    routes[0] = ChannelSource::Ltc;
    core.apply(Command::Routing(routes));
    core.apply(Command::Gains {
        music: 1.0,
        ltc: AMPLITUDE,
    });
    core
}

impl World {
    fn new(music: FakeClock, ltc: FakeClock) -> World {
        let map = Arc::new(TimeMap::default());
        let core = music_core(MUSIC_RATE);
        let (mut control, renderer) = ltc_out(map.clone(), ltc.sample_rate, LTC_CHANNELS);
        let mut ltc_routes = [ChannelSource::Mute; MAX_CHANNELS];
        ltc_routes[1] = ChannelSource::Ltc;
        assert!(control.send(LtcCommand::Routing(ltc_routes)));
        assert!(control.send(LtcCommand::Gain(AMPLITUDE)));
        World {
            music: Music {
                core,
                clock: music,
                map,
                queued: Vec::new(),
                loads: 0,
                pending: None,
                n: 0,
                out: vec![0.0; music.block],
                decoder: LtcDecoder::new(music.sample_rate),
                heard: Heard::default(),
            },
            ltc: LtcDevice {
                renderer,
                control,
                clock: ltc,
                n: 0,
                out: vec![0.0; ltc.block * LTC_CHANNELS],
                decoder: LtcDecoder::new(ltc.sample_rate),
                heard: Heard::default(),
                stray: false,
            },
            app: App {
                numbered: 0,
                track: None,
                next: None,
                refeed_at: None,
            },
            noise: Lcg(11),
            seq: 0,
        }
    }

    fn command(&mut self, command: Command, number: Option<u64>) {
        self.music.queued.push((command, number));
    }

    fn seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn load(&mut self, track: Arc<LoadedTrack>) {
        self.app.numbered += 1;
        let number = self.app.numbered;
        self.app.track = Some((track.clone(), number));
        self.app.next = None;
        let seq = self.seq();
        self.command(
            Command::Load {
                seq,
                track: Some(track),
            },
            Some(number),
        );
        self.feed();
    }

    fn next(&mut self, track: Arc<LoadedTrack>, end: EndAction) {
        self.app.numbered += 1;
        let number = self.app.numbered;
        self.app.next = Some((track.clone(), number, end));
        self.command(
            Command::Next {
                track: Some(track),
                end,
                coming: false,
            },
            Some(number),
        );
        self.feed();
    }

    fn play(&mut self) {
        let seq = self.seq();
        self.command(Command::Play { seq }, None);
    }

    fn pause(&mut self) {
        let seq = self.seq();
        self.command(Command::Pause { seq }, None);
    }

    fn seek(&mut self, position: i64) {
        let seq = self.seq();
        self.command(Command::Seek { seq, position }, None);
    }

    fn feed(&mut self) {
        let feed = LtcFeed {
            engine_rate: self.music.clock.sample_rate,
            track: self
                .app
                .track
                .as_ref()
                .map(|(track, _)| to_ltc_track(track)),
            loads: self.app.track.as_ref().map_or(0, |(_, number)| *number),
            next: self.app.next.as_ref().map(|(track, number, end)| LtcNext {
                track: to_ltc_track(track),
                from: *number,
                first: -track.pre_roll,
                plays: *end == EndAction::PlayNext,
            }),
        };
        assert!(self.ltc.control.send(LtcCommand::Feed(feed)));
    }

    fn send(&mut self, command: LtcCommand) {
        assert!(self.ltc.control.send(command));
    }

    /// Slot 1 on another device, as after a loss: a new core and map at `sample_rate`,
    /// playing `ahead` seconds further on, told to the LTC device as the engine tells it.
    /// `gap` seconds of callbacks may come between its `Clock` and the `Feed` after it.
    fn change_clock(&mut self, sample_rate: u32, ahead: f64, gap: f64) {
        let now = self.now_ns();
        let old_rate = self.music.clock.sample_rate;
        let position = self.music.core.snapshot().position as f64 / f64::from(old_rate) + ahead;
        let (track, _) = self.app.track.clone().unwrap();
        let seconds = (track.frames / i64::from(old_rate)) as u32;
        let map = Arc::new(TimeMap::default());
        let clock = FakeClock {
            sample_rate,
            start_ns: now,
            ..self.music.clock
        };
        self.music = Music {
            core: music_core(sample_rate),
            clock,
            map: map.clone(),
            queued: Vec::new(),
            loads: 0,
            pending: None,
            n: 0,
            out: vec![0.0; clock.block],
            decoder: LtcDecoder::new(sample_rate),
            heard: std::mem::take(&mut self.music.heard),
        };
        self.send(LtcCommand::Clock(map));
        if gap > 0.0 {
            self.run(gap);
        }
        self.load(silent_track_at(
            sample_rate,
            &track.id,
            track.rate,
            track.offset_frames,
            seconds,
            0,
        ));
        self.seek((position * f64::from(sample_rate)) as i64);
        self.play();
    }

    /// A new offset for the track playing, sent to both devices at once, as the engine does.
    fn retime(&mut self, origin: u64) {
        let (track, number) = self.app.track.clone().unwrap();
        let track = Arc::new(LoadedTrack {
            id: track.id.clone(),
            media: track.media.clone(),
            aux: track.aux.clone(),
            offset_frames: origin,
            ..*track
        });
        self.command(
            Command::Retime {
                track: track.clone(),
            },
            None,
        );
        self.app.track = Some((track, number));
        self.feed();
    }

    fn now_ns(&self) -> f64 {
        self.music
            .clock
            .callback_ns(self.music.n)
            .min(self.ltc.clock.callback_ns(self.ltc.n))
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now_ns() + seconds * 1e9;
        loop {
            let music_at = self.music.clock.callback_ns(self.music.n);
            let ltc_at = self.ltc.clock.callback_ns(self.ltc.n);
            if music_at.min(ltc_at) > end {
                return;
            }
            if let Some(at) = self.app.refeed_at {
                if at <= music_at.min(ltc_at) {
                    self.app.refeed_at = None;
                    self.feed();
                }
            }
            if music_at <= ltc_at {
                self.music_callback();
            } else {
                self.ltc_callback();
            }
        }
    }

    fn music_callback(&mut self) {
        let music = &mut self.music;
        for (command, number) in music.queued.drain(..) {
            match &command {
                Command::Load { .. } => {
                    music.loads = number.unwrap();
                    music.pending = None;
                }
                Command::Next { .. } => music.pending = number,
                _ => {}
            }
            let _ = music.core.apply(command);
        }
        let before = music.core.snapshot();
        let first = music.n * music.clock.block as u64;
        let heard = music.clock.heard_ns(first as f64) + self.noise.next() * music.clock.jitter_ns;
        let end = before
            .loop_span
            .map(|(_, b)| b)
            .filter(|&b| before.position < b);
        music.map.publish_in_loop(
            Anchor {
                position: before.position,
                at_nanos: heard as u64,
                playing: before.status == Status::Playing,
                generation: before.generation,
                loads: music.loads,
            },
            end,
        );
        music.core.render(&mut music.out);
        let after = music.core.snapshot();
        if after.advances != before.advances {
            music.loads = music.pending.take().unwrap_or(music.loads);
            // The app hears of it a little later, as the engine does.
            if let Some((track, number, _)) = self.app.next.take() {
                self.app.track = Some((track, number));
                self.app.refeed_at = Some(music.clock.callback_ns(music.n) + 50e6);
            }
        }
        // As the renderer publishes them: the switch with the next track's number.
        let end = after.loop_span.map(|(_, b)| b);
        for wrap in music.core.wraps() {
            let anchor = Anchor {
                position: wrap.position,
                at_nanos: heard as u64
                    + wrap.frames as u64 * 1_000_000_000 / u64::from(music.clock.sample_rate),
                playing: wrap.playing,
                generation: wrap.generation,
                loads: music.loads,
            };
            if !wrap.playing {
                music.map.publish_in_loop(anchor, None);
            } else if wrap.next_track {
                music.map.publish_in_loop(anchor, end);
            } else {
                music.map.publish_wrap(anchor, end);
            }
        }
        music
            .heard
            .push(&mut music.decoder, &music.clock, first, &music.out);
        music.n += 1;
    }

    fn ltc_callback(&mut self) {
        let ltc = &mut self.ltc;
        let first = ltc.n * ltc.clock.block as u64;
        let heard = ltc.clock.heard_ns(first as f64) + self.noise.next() * ltc.clock.jitter_ns;
        ltc.renderer.render(&mut ltc.out, heard as u64);
        let mono: Vec<f32> = ltc
            .out
            .iter()
            .skip(1)
            .step_by(LTC_CHANNELS)
            .copied()
            .collect();
        ltc.stray |= ltc.out.iter().step_by(LTC_CHANNELS).any(|&v| v != 0.0);
        ltc.heard.push(&mut ltc.decoder, &ltc.clock, first, &mono);
        ltc.n += 1;
    }

    /// Every LTC frame of the second device against the same frame of the music device.
    fn compare(&self, delay_ms: f64) -> Compared {
        self.compare_from(SETTLED_NS, delay_ms)
    }

    fn compare_from(&self, settled_ns: f64, delay_ms: f64) -> Compared {
        let mut music: HashMap<u32, Vec<f64>> = HashMap::new();
        for &(key, at) in &self.music.heard.frames {
            music.entry(key).or_default().push(at);
        }
        // The music device has not played yet what the other may already have.
        let music_until = self
            .music
            .clock
            .heard_ns((self.music.n * self.music.clock.block as u64) as f64);
        let mut compared = Compared::default();
        for &(key, at) in &self.ltc.heard.frames {
            if at < settled_ns || at > music_until + delay_ms * 1e6 - 50e6 {
                continue;
            }
            let nearest = music.get(&key).and_then(|times| {
                times
                    .iter()
                    .map(|t| (at - t) / 1e6 - delay_ms)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            });
            match nearest {
                Some(off) if off.abs() <= 5.0 * MATCH_MS => {
                    compared.matched += 1;
                    compared.worst_ms = compared.worst_ms.max(off.abs());
                }
                _ => compared.strays.push(key),
            }
        }
        let mut ltc: HashMap<u32, Vec<f64>> = HashMap::new();
        for &(key, at) in &self.ltc.heard.frames {
            let times = ltc.entry(key).or_default();
            if times.last().is_some_and(|before| at - before < 2e9) {
                compared.repeated.push(key);
            }
            times.push(at);
        }
        let ltc_until = self
            .ltc
            .clock
            .heard_ns((self.ltc.n * self.ltc.clock.block as u64) as f64);
        for &(key, at) in &self.music.heard.frames {
            let heard_on_ltc = at + delay_ms * 1e6;
            if at < settled_ns + 0.2e9 || heard_on_ltc > ltc_until.min(music_until) - 100e6 {
                continue;
            }
            let found = ltc.get(&key).is_some_and(|times| {
                times
                    .iter()
                    .any(|t| (t - heard_on_ltc).abs() <= 5.0 * MATCH_MS * 1e6)
            });
            if !found {
                compared.missing.push(key);
            }
        }
        compared
    }
}

#[derive(Debug, Default)]
struct Compared {
    matched: usize,
    worst_ms: f64,
    /// Frames the second device played that the music device did not play then.
    strays: Vec<u32>,
    /// Frames of the music device the second one left out.
    missing: Vec<u32>,
    repeated: Vec<u32>,
}

impl Compared {
    /// `breaks`: plays and seeks after the clocks settled, each of which may cost the first
    /// frame after it.
    fn assert_follows(&self, what: &str, breaks: usize) {
        assert!(
            self.repeated.is_empty(),
            "{what}: repeated {:?}",
            self.repeated
        );
        assert!(
            self.missing.len() <= breaks,
            "{what}: missing {:?}",
            self.missing
        );
        assert!(self.matched > 0, "{what}: nothing heard");
        assert!(
            self.strays.is_empty(),
            "{what}: stray frames {:?}",
            self.strays
        );
        assert!(
            self.worst_ms <= MATCH_MS,
            "{what}: {:.3} ms off",
            self.worst_ms
        );
    }
}

const ONE_HOUR: u64 = 90_000;

fn playing_world(ppm: f64, rate: FrameRate) -> World {
    let mut world = World::new(music_clock(), ltc_clock(ppm));
    world.load(silent_track("a", rate, ONE_HOUR, 60, 0));
    world.play();
    world
}

/// The frame of `rate` that sample `position` of the music falls in, plus a fraction.
fn mid_frame(rate: FrameRate, frame: i64) -> i64 {
    let (num, den) = rate.exact();
    ((frame as f64 + 0.4) * den as f64 * f64::from(MUSIC_RATE) / num as f64) as i64
}

#[test]
fn the_second_device_plays_the_music_devices_frames_at_the_same_time() {
    for rate in RATES {
        let mut world = playing_world(150.0, rate);
        world.run(20.0);
        let compared = world.compare(0.0);
        compared.assert_follows(&format!("{rate:?}"), 0);
        // 15 settled seconds of frames, give or take the first.
        let fps = rate.exact().0 as f64 / rate.exact().1 as f64;
        assert!(compared.matched as f64 >= 14.0 * fps, "{compared:?}");
        assert!(!world.ltc.stray, "sound on a channel not routed to LTC");
    }
}

#[test]
fn a_pause_inside_a_frame_ends_the_ltc_within_half_a_frame() {
    // The worst case: the LTC device heard sooner than the music.
    let mut music = music_clock();
    music.latency_ns = 40e6;
    let mut ltc = ltc_clock(-150.0);
    ltc.latency_ns = 3e6;
    for rate in RATES {
        let mut world = World::new(music, ltc);
        world.load(silent_track("a", rate, ONE_HOUR, 60, 0));
        world.play();
        world.run(8.3);
        world.pause();
        world.run(2.0);
        let paused_ms = (world.ltc.heard.last_sound_ns - world.music.heard.last_sound_ns) / 1e6;
        let half_frame_ms = 500.0 * rate.exact().1 as f64 / rate.exact().0 as f64;
        assert!(
            paused_ms <= half_frame_ms,
            "{rate:?}: {paused_ms:.2} ms past the pause"
        );
        world.compare(0.0).assert_follows(&format!("{rate:?}"), 0);
        // And it starts again with the music.
        world.play();
        world.run(4.0);
        world
            .compare(0.0)
            .assert_follows(&format!("{rate:?} after playing again"), 1);
        let music_end = world.music.heard.frames.last().unwrap().1;
        let ltc_end = world.ltc.heard.frames.last().unwrap().1;
        assert!(
            (music_end - ltc_end).abs() < 0.1e9,
            "{rate:?}: not playing again"
        );
    }
}

#[test]
fn seeking_forward_and_back_starts_again_on_the_new_frames() {
    for rate in RATES {
        let mut world = playing_world(100.0, rate);
        world.run(7.0);
        world.seek(mid_frame(rate, 25 * 30));
        world.run(3.0);
        world.seek(mid_frame(rate, 25 * 2));
        world.run(3.0);
        let compared = world.compare(0.0);
        compared.assert_follows(&format!("{rate:?}"), 2);
        let fps = rate.exact().0 as f64 / rate.exact().1 as f64;
        assert!(
            compared.matched as f64 >= 7.0 * fps,
            "{rate:?}: {compared:?}"
        );
    }
}

#[test]
fn a_chase_jump_of_three_frames_is_followed_like_a_seek() {
    let rate = FrameRate::F25;
    let mut world = playing_world(-200.0, rate);
    world.run(7.0);
    let at = world.music.core.snapshot().position;
    world.seek(at + 3 * i64::from(MUSIC_RATE) / 25);
    world.run(3.0);
    world.compare(0.0).assert_follows("jump", 1);
}

#[test]
fn moving_on_to_a_track_at_another_rate_changes_at_the_switch() {
    let mut world = World::new(music_clock(), ltc_clock(200.0));
    // 01:00:00:00 at 25 fps for 8 s, then 02:00:00:00 at 30 fps after 0.2 s of pre-roll.
    world.load(silent_track("a", FrameRate::F25, ONE_HOUR, 8, 0));
    world.next(
        silent_track("b", FrameRate::F30, 2 * 108_000, 20, 9_600),
        EndAction::PlayNext,
    );
    world.play();
    world.run(14.0);
    world.compare(0.0).assert_follows("switch", 0);
    let b = |heard: &Heard| {
        heard
            .frames
            .iter()
            .find(|(key, _)| *key >= 1_595_900)
            .copied()
            .unwrap()
    };
    let (music_key, music_at) = b(&world.music.heard);
    let (ltc_key, ltc_at) = b(&world.ltc.heard);
    assert_eq!(ltc_key, music_key, "the first frame of b");
    assert!((ltc_at - music_at).abs() / 1e6 <= MATCH_MS);
}

#[test]
fn the_ltc_starts_on_the_frame_the_music_starts_on() {
    // The LTC device hears its sound sooner and sees the map late, a long callback after
    // the music started.
    let mut music = music_clock();
    music.latency_ns = 40e6;
    let mut ltc = ltc_clock(0.0);
    ltc.latency_ns = 3e6;
    ltc.block = 2048;
    for rate in RATES {
        for before in [1, 300, 900] {
            let mut world = World::new(music, ltc);
            world.load(silent_track("a", rate, ONE_HOUR, 60, 0));
            let edge = sample_at_frame(250, MUSIC_RATE, rate) as i64;
            world.seek(edge - before);
            world.run(1.0);
            world.play();
            world.run(2.0);
            let first = |heard: &Heard| heard.frames.first().map(|(key, _)| *key);
            assert_eq!(
                first(&world.ltc.heard),
                first(&world.music.heard),
                "{rate:?}, {before} samples before an edge"
            );
        }
    }
}

#[test]
fn a_new_offset_while_playing_changes_the_ltc_on_a_frame_edge() {
    for rate in RATES {
        let mut world = playing_world(0.0, rate);
        world.run(8.0);
        world.retime(2 * ONE_HOUR);
        let retimed = world.now_ns();
        world.run(4.0);
        let played: HashSet<u32> = world
            .music
            .heard
            .frames
            .iter()
            .map(|(key, _)| *key)
            .collect();
        let music_until = world.music.heard.frames.last().unwrap().1;
        let garbled: Vec<u32> = world
            .ltc
            .heard
            .frames
            .iter()
            .filter(|(key, at)| *at < music_until && !played.contains(key))
            .map(|(key, _)| *key)
            .collect();
        assert!(
            garbled.is_empty(),
            "{rate:?}: frames the music never played {garbled:?}"
        );
        world
            .compare_from(retimed, 0.0)
            .assert_follows(&format!("{rate:?}"), 1);
    }
}

#[test]
fn a_jump_in_the_ltc_devices_clock_starts_again_on_a_frame_edge() {
    // As after an xrun: from now on its samples are heard 100 ms later.
    for rate in RATES {
        let mut world = playing_world(0.0, rate);
        world.run(8.0);
        world.ltc.clock.latency_ns += 100e6;
        let jumped = world.now_ns();
        world.run(6.0);
        world
            .compare_from(jumped, 0.0)
            .assert_follows(&format!("{rate:?}"), 1);
    }
}

#[test]
fn a_new_clock_starts_a_new_line() {
    for (rate, gap) in [
        (FrameRate::F25, 0.0),
        (FrameRate::F2997Df, 0.0),
        (FrameRate::F25, 0.05),
    ] {
        let mut world = playing_world(30.0, rate);
        world.run(8.0);
        world.change_clock(44_100, 5.0, gap);
        let changed = world.now_ns();
        world.run(8.0);
        world.compare_from(changed + 1e9, 0.0).assert_follows(
            &format!("{rate:?} on the new clock, {gap} s before its feed"),
            1,
        );
    }
}

#[test]
fn a_positive_delay_plays_the_ltc_later() {
    for delay_ms in [20, -20] {
        let mut world = playing_world(50.0, FrameRate::F30);
        world.send(LtcCommand::DelayMs(delay_ms));
        world.run(12.0);
        world
            .compare(f64::from(delay_ms))
            .assert_follows(&format!("{delay_ms} ms"), 0);
    }
}

#[test]
fn muting_the_ltc_silences_it_until_it_is_turned_up() {
    let mut world = playing_world(0.0, FrameRate::F25);
    world.run(6.0);
    world.send(LtcCommand::Gain(0.0));
    world.run(0.5);
    let muted = world.ltc.heard.frames.len();
    let quiet_since = world.now_ns();
    world.run(2.0);
    assert!(
        world.ltc.heard.last_sound_ns < quiet_since,
        "still sounding"
    );
    assert_eq!(world.ltc.heard.frames.len(), muted);
    world.send(LtcCommand::Gain(AMPLITUDE));
    let turned_up = world.now_ns();
    world.run(3.0);
    assert!(world.ltc.heard.frames.len() > muted + 50);
    world
        .compare_from(turned_up, 0.0)
        .assert_follows("turned up", 1);
}

fn follows_for(seconds: f64, ppm: f64) {
    let m = measure_real(48_000, 44_100, FrameRate::F25, ppm, seconds);
    println!(
        "{seconds} s at {ppm:+} ppm: p99 {:.3} ms, max {:.3} ms",
        m.p99_ms, m.max_ms
    );
    assert!(m.max_ms <= MATCH_MS, "{ppm} ppm: max {} ms", m.max_ms);
}

#[test]
fn the_renderer_follows_for_an_hour_at_200_ppm() {
    follows_for(3600.0, 200.0);
    follows_for(3600.0, -200.0);
}

#[test]
fn the_renderer_follows_for_three_hours_at_200_ppm() {
    follows_for(3.0 * 3600.0, 200.0);
    follows_for(3.0 * 3600.0, -200.0);
}

#[test]
fn the_second_device_follows_a_loop_that_jumps_twice_in_a_buffer() {
    // Two chunks of the core in each callback, and a loop of four frames: two jumps a buffer.
    let mut music = music_clock();
    music.block = 16_384;
    // A jump inside the second device's buffer too.
    let mut ltc = ltc_clock(100.0);
    ltc.block = 8_820;
    let mut world = World::new(music, ltc);
    let rate = FrameRate::F25;
    world.load(silent_track("a", rate, ONE_HOUR, 60, 0));
    world.command(
        Command::Loop {
            loads: 1,
            span: Some((mid_frame(rate, 50), mid_frame(rate, 54))),
        },
        None,
    );
    world.play();
    world.run(12.0);
    // 01:00:02:01 to 01:00:02:03: the whole frames between A and B.
    let looped = [1_000_201, 1_000_202, 1_000_203];
    let settled: Vec<u32> = world
        .ltc
        .heard
        .frames
        .iter()
        .filter(|&&(_, at)| at > SETTLED_NS)
        .map(|&(key, _)| key)
        .collect();
    assert!(
        settled.iter().all(|key| looped.contains(key)),
        "{settled:?}"
    );
    // About 44 rounds of the loop after the clocks settled; most show a frame or more.
    assert!(settled.len() >= 40, "{settled:?}");
}

#[test]
fn a_loop_set_behind_the_playhead_leaves_the_second_device_sounding() {
    let mut world = World::new(music_clock(), ltc_clock(100.0));
    let rate = FrameRate::F25;
    world.load(silent_track("a", rate, ONE_HOUR, 60, 0));
    world.play();
    world.run(6.0);
    let set_at = world.now_ns();
    // Marking the bar just heard: A and B are both well behind.
    world.command(
        Command::Loop {
            loads: 1,
            span: Some((mid_frame(rate, 10), mid_frame(rate, 14))),
        },
        None,
    );
    world.run(4.0);
    let after: Vec<u32> = world
        .ltc
        .heard
        .frames
        .iter()
        .filter(|&&(_, at)| at > set_at + 0.5e9)
        .map(|&(key, _)| key)
        .collect();
    // 3.5 s at 25 fps, frame after frame.
    assert!(after.len() >= 80, "{after:?}");
    assert!(after.windows(2).all(|pair| pair[1] > pair[0]), "{after:?}");
}

#[test]
fn the_second_device_goes_past_b_once_the_loop_is_cleared() {
    let mut world = World::new(music_clock(), ltc_clock(100.0));
    let rate = FrameRate::F25;
    world.load(silent_track("a", rate, ONE_HOUR, 60, 0));
    world.command(
        Command::Loop {
            loads: 1,
            span: Some((mid_frame(rate, 50), mid_frame(rate, 75))),
        },
        None,
    );
    world.play();
    world.run(7.0);
    world.command(
        Command::Loop {
            loads: 1,
            span: None,
        },
        None,
    );
    let cleared = world.now_ns();
    world.run(3.0);
    // 01:00:03:00 is frame 75: past B.
    let past_b = world
        .ltc
        .heard
        .frames
        .iter()
        .filter(|&&(key, at)| at > cleared && key >= 1_000_300)
        .count();
    assert!(past_b >= 25, "{past_b} frames past B");
}

// Slot 1's music on a second device: the follower resamples it to that device's clock.

const TONE_HZ: f64 = 1_000.0;
const TONE: f64 = 0.5;
/// After this the loop has narrowed and the checks apply.
const SETTLED_S: f64 = 30.0;

fn tone(sample: f64, sample_rate: u32) -> f64 {
    TONE * (std::f64::consts::TAU * TONE_HZ * sample / f64::from(sample_rate)).sin()
}

#[derive(Clone, Copy, Debug)]
struct FollowSetup {
    source: FakeClock,
    own: FakeClock,
    mode: FollowMode,
    /// Slot 1 skips writing the block that starts after this.
    hole_s: Option<f64>,
    /// The second device's timestamps jump this much later from then on, as after an xrun.
    own_jump: Option<(f64, f64)>,
}

impl FollowSetup {
    fn new(own_rate: u32, ppm: f64, own_block: usize, mode: FollowMode) -> Self {
        FollowSetup {
            source: FakeClock {
                sample_rate: 48_000,
                ppm: 0.0,
                latency_ns: 30e6,
                block: 512,
                jitter_ns: 100e3,
                start_ns: 0.0,
            },
            own: FakeClock {
                sample_rate: own_rate,
                ppm,
                latency_ns: 12e6,
                block: own_block,
                jitter_ns: 100e3,
                start_ns: 3.7e6,
            },
            mode,
            hole_s: None,
            own_jump: None,
        }
    }
}

/// What the second device played, by its own sample.
struct Followed {
    setup: FollowSetup,
    out: Vec<f32>,
    /// When each callback's first sample was really heard, and the ratio the follower had.
    callbacks: Vec<(f64, Option<f64>)>,
    mode: FollowMode,
}

fn follow_for(setup: FollowSetup, seconds: f64) -> Followed {
    follow_timed(setup, seconds, |_| {})
}

/// With `timed` told how long each callback of the second device took to render.
fn follow_timed(setup: FollowSetup, seconds: f64, mut timed: impl FnMut(Duration)) -> Followed {
    let (mut tap, mut follower) = follow(FollowConfig {
        source_rate: setup.source.sample_rate,
        own_rate: setup.own.sample_rate,
        max_block: 512,
        ring_frames: 1 << 15,
        delay_nanos: 0,
        mode: setup.mode,
    });
    let source = setup.source;
    let mut own = setup.own;
    let (mut source_jitter, mut own_jitter) = (Lcg(11), Lcg(12));
    let mut block = vec![0.0f32; source.block];
    let (mut left, mut right) = (vec![0.0f32; own.block], vec![0.0f32; own.block]);
    let mut out = Vec::new();
    let mut callbacks = Vec::new();
    let (mut s, mut o) = (0u64, 0u64);
    let mut holed = false;
    let end = seconds * 1e9;
    loop {
        let (at_source, at_own) = (source.callback_ns(s), own.callback_ns(o));
        if at_source.min(at_own) > end {
            break;
        }
        if at_source <= at_own {
            let first = s * source.block as u64;
            for (n, value) in block.iter_mut().enumerate() {
                *value = tone((first + n as u64) as f64, source.sample_rate) as f32;
            }
            let hole = setup
                .hole_s
                .is_some_and(|at| !holed && at_source >= at * 1e9);
            holed |= hole;
            if !hole {
                let heard = source.heard_ns(first as f64) + source_jitter.next() * source.jitter_ns;
                tap.write(&block, &block, first as i64, heard as u64, 0);
            }
            s += 1;
        } else {
            if let Some((at, by)) = setup.own_jump {
                if own.start_ns == setup.own.start_ns && at_own >= at * 1e9 {
                    own.start_ns += by;
                }
            }
            let first = o * own.block as u64;
            let heard = own.heard_ns(first as f64);
            let reported = heard + own_jitter.next() * own.jitter_ns;
            let began = Instant::now();
            follower.render(&mut left, &mut right, first as i64, reported as u64);
            timed(began.elapsed());
            assert_eq!(left, right);
            out.extend_from_slice(&left);
            callbacks.push((heard, follower.ratio()));
            o += 1;
        }
    }
    Followed {
        setup,
        out,
        callbacks,
        mode: follower.mode(),
    }
}

impl Followed {
    /// Slot 1's sample heard at the same time as this device's sample `n`.
    fn source_sample(&self, n: usize) -> f64 {
        let block = self.setup.own.block;
        let heard =
            self.callbacks[n / block].0 + (n % block) as f64 / self.setup.own.real_rate() * 1e9;
        let source = self.setup.source;
        (heard - source.start_ns - source.latency_ns) * source.real_rate() / 1e9
    }

    fn phase(&self, n: usize) -> f64 {
        std::f64::consts::TAU * TONE_HZ * self.source_sample(n)
            / f64::from(self.setup.source.sample_rate)
    }

    fn sample_at(&self, seconds: f64) -> usize {
        (seconds * self.setup.own.real_rate()) as usize
    }

    /// How late the tone is, in slot 1's samples, over `len` samples from `from`.
    fn lag(&self, from: usize, len: usize) -> f64 {
        let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for n in from..from + len {
            let (sin, cos) = self.phase(n).sin_cos();
            let y = f64::from(self.out[n]);
            ss += sin * sin;
            sc += sin * cos;
            cc += cos * cos;
            ys += y * sin;
            yc += y * cos;
        }
        let det = ss * cc - sc * sc;
        let a = (ys * cc - yc * sc) / det;
        let b = (yc * ss - ys * sc) / det;
        // y = A sin(θ - φ) = A cos φ sin θ - A sin φ cos θ.
        let lag = (-b).atan2(a);
        lag / std::f64::consts::TAU / TONE_HZ * f64::from(self.setup.source.sample_rate)
    }

    fn mean_lag(&self, from_s: f64, to_s: f64) -> f64 {
        let window = 2_048;
        let (from, to) = (
            self.sample_at(from_s),
            self.sample_at(to_s).min(self.out.len()),
        );
        let lags: Vec<f64> = (from..to - window)
            .step_by(window)
            .map(|n| self.lag(n, window))
            .collect();
        lags.iter().sum::<f64>() / lags.len() as f64
    }

    fn worst_lag(&self, from_s: f64, to_s: f64) -> f64 {
        let window = 2_048;
        let (from, to) = (
            self.sample_at(from_s),
            self.sample_at(to_s).min(self.out.len()),
        );
        (from..to - window)
            .step_by(window)
            .map(|n| self.lag(n, window))
            .fold(
                0.0,
                |worst: f64, lag| if lag.abs() > worst.abs() { lag } else { worst },
            )
    }

    /// The lowest RMS, over windows of 2048 samples.
    fn quietest(&self, from_s: f64, to_s: f64) -> f64 {
        let to = self.sample_at(to_s).min(self.out.len());
        self.out[self.sample_at(from_s)..to]
            .as_chunks::<2_048>()
            .0
            .iter()
            .map(|w| (w.iter().map(|&y| f64::from(y).powi(2)).sum::<f64>() / 2_048.0).sqrt())
            .fold(f64::INFINITY, f64::min)
    }

    /// The ratio's worst distance from the clocks' true one, in ppm.
    fn worst_ratio_ppm(&self, from_s: f64) -> f64 {
        let truth = self.setup.own.real_rate() / self.setup.source.real_rate();
        let from = self.sample_at(from_s) / self.setup.own.block;
        self.callbacks[from..]
            .iter()
            .map(|(_, ratio)| (ratio.expect("playing") / truth - 1.0) * 1e6)
            .fold(
                0.0,
                |worst: f64, ppm| if ppm.abs() > worst.abs() { ppm } else { worst },
            )
    }

    /// What is left of each window once the tone is taken out, against the tone, in dB.
    fn worst_noise_db(&self, from_s: f64, to_s: f64) -> f64 {
        let window = 4_096;
        let (from, to) = (
            self.sample_at(from_s),
            self.sample_at(to_s).min(self.out.len()),
        );
        (from..to - window)
            .step_by(window)
            .map(|n| self.noise_db(n, window, 5))
            .fold(f64::NEG_INFINITY, f64::max)
    }

    /// Least squares on the tone; with 4 terms its gain and phase may move, with 5 an offset too.
    fn residual(&self, from: usize, len: usize, terms: usize) -> (f64, f64) {
        let mut normal = [[0.0f64; 6]; 5];
        let basis = |n: usize| {
            let (sin, cos) = self.phase(n).sin_cos();
            let t = (n - from) as f64 / len as f64 - 0.5;
            [sin, cos, t * sin, t * cos, 1.0]
        };
        for (n, &y) in self.out.iter().enumerate().skip(from).take(len) {
            let row = basis(n);
            let y = f64::from(y);
            for i in 0..terms {
                for j in 0..terms {
                    normal[i][j] += row[i] * row[j];
                }
                normal[i][5] += row[i] * y;
            }
        }
        let fit = solve(&mut normal, terms);
        let (mut noise, mut signal) = (0.0, 0.0);
        for (n, &y) in self.out.iter().enumerate().skip(from).take(len) {
            let row = basis(n);
            let model: f64 = (0..terms).map(|i| fit[i] * row[i]).sum();
            noise += (f64::from(y) - model).powi(2);
            signal += model * model;
        }
        (noise / len as f64, signal / len as f64)
    }

    fn noise_db(&self, from: usize, len: usize, terms: usize) -> f64 {
        let (noise, signal) = self.residual(from, len, terms);
        10.0 * (noise / signal).log10()
    }
}

/// Gaussian elimination on an augmented matrix of `terms` rows.
fn solve(matrix: &mut [[f64; 6]; 5], terms: usize) -> [f64; 5] {
    for col in 0..terms {
        let pivot = (col..terms)
            .max_by(|&a, &b| matrix[a][col].abs().total_cmp(&matrix[b][col].abs()))
            .unwrap();
        matrix.swap(col, pivot);
        for row in 0..terms {
            if row != col && matrix[col][col] != 0.0 {
                let factor = matrix[row][col] / matrix[col][col];
                for k in col..6 {
                    matrix[row][k] -= factor * matrix[col][k];
                }
            }
        }
    }
    let mut fit = [0.0; 5];
    for i in 0..terms {
        fit[i] = if matrix[i][i] == 0.0 {
            0.0
        } else {
            matrix[i][5] / matrix[i][i]
        };
    }
    fit
}

#[test]
fn the_follower_locks_to_a_second_device_within_a_sample() {
    let mut failed = Vec::new();
    for (own_rate, block, mode) in [
        (44_100, 441, FollowMode::Async),
        (48_000, 64, FollowMode::Async),
        (48_000, 256, FollowMode::Slip),
    ] {
        // 3 ppm: clocks so close that Slip slips once in seconds.
        for ppm in [200.0, -200.0, 3.0] {
            let run = follow_for(FollowSetup::new(own_rate, ppm, block, mode), 90.0);
            assert_eq!(run.mode, mode);
            let lag = run.worst_lag(SETTLED_S, 90.0);
            let ratio = run.worst_ratio_ppm(SETTLED_S);
            let mean = run.mean_lag(SETTLED_S, 90.0);
            let line = format!("{own_rate} Hz, block {block}, {mode:?}, {ppm} ppm: lag {lag:.3} samples (mean {mean:.3}), ratio {ratio:.2} ppm");
            println!("{line}");
            if lag.abs() > 1.0 || ratio.abs() > 20.0 {
                failed.push(line);
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Slot 1 heard 12 ms after its callback, then `delay_ns` later through the output delay;
/// the follower 30 ms after its own.
fn behind_a_slow_follower(delay_ns: f64) -> Followed {
    let mut setup = FollowSetup::new(44_100, 50.0, 441, FollowMode::Async);
    setup.source.latency_ns = 12e6 + delay_ns;
    setup.own.latency_ns = 30e6;
    follow_for(setup, 45.0)
}

#[test]
fn a_follower_fed_by_slot_1_plays_on_time_with_a_delay() {
    // The plan's rule: what the follower needs, then 20 ms and one slot 1 callback of margin.
    let need_s = 30e-3 + 441.0 / 44_100.0 - 12e-3 + 63.0 / 48_000.0;
    let delay_ns = (need_s + 20e-3 + 512.0 / 48_000.0) * 1e9;
    let run = behind_a_slow_follower(delay_ns);
    let lag = run.worst_lag(SETTLED_S, 45.0);
    assert!(lag.abs() <= 1.0, "{lag} samples off with {delay_ns} ns");
    assert!(
        run.quietest(SETTLED_S, 45.0) > TONE * 0.6,
        "the tone drops out"
    );
    // Without the delay its samples come after it had to play them.
    let late = behind_a_slow_follower(0.0);
    assert!(late.quietest(SETTLED_S, 45.0) < TONE * 0.1);
}

#[test]
fn a_1_khz_tone_through_async_keeps_its_noise_under_minus_90_db() {
    for ppm in [200.0, -200.0] {
        let run = follow_for(FollowSetup::new(44_100, ppm, 441, FollowMode::Async), 40.0);
        let noise = run.worst_noise_db(SETTLED_S, 40.0);
        println!("{ppm} ppm: {noise:.1} dB");
        assert!(noise < -90.0, "{ppm} ppm: {noise} dB");
    }
}

/// Every short window is the tone faded in or out, or silence: nothing else.
fn assert_no_garbage(run: &Followed, from_s: f64, to_s: f64) {
    let window = 32;
    let (from, to) = (run.sample_at(from_s), run.sample_at(to_s));
    let mut faded = false;
    for n in (from..to).step_by(window) {
        let peak = run.out[n..n + window]
            .iter()
            .fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(f64::from(peak) <= TONE * 1.01, "{n}: {peak}");
        faded |= f64::from(peak) < 0.1 * TONE;
        if peak == 0.0 {
            continue;
        }
        // The corner where a fade starts or ends leaves about 4 %; a cut or a wrong sample, far more.
        let (noise, _) = run.residual(n, window, 4);
        assert!(noise.sqrt() < 0.05 * TONE, "{n}: {}", noise.sqrt());
    }
    assert!(faded, "it never faded out");
}

#[test]
fn a_hole_in_the_ring_fades_out_and_in_again_on_time() {
    for mode in [FollowMode::Async, FollowMode::Slip] {
        let mut setup = FollowSetup::new(48_000, 200.0, 256, mode);
        setup.hole_s = Some(40.0);
        let run = follow_for(setup, 60.0);
        assert_no_garbage(&run, 39.9, 40.5);
        let lag = run.worst_lag(40.5, 60.0);
        println!("{mode:?}: lag {lag:.3} after the hole");
        assert!(lag.abs() <= 1.0, "{mode:?}: {lag}");
    }
}

#[test]
fn an_xrun_on_the_second_device_fades_out_and_in_again_on_time() {
    for (mode, jump) in [
        (FollowMode::Async, 30e6),
        (FollowMode::Slip, 30e6),
        (FollowMode::Async, 10e6),
    ] {
        let mut setup = FollowSetup::new(48_000, -200.0, 256, mode);
        setup.own_jump = Some((40.0, jump));
        let run = follow_for(setup, 70.0);
        assert_no_garbage(&run, 39.9, 40.5);
        // It starts again on the device's new line, a sample or so off at first, and the loop
        // opens wide to pull in.
        let early = run.worst_lag(40.5, 50.0);
        let lag = run.worst_lag(50.0, 70.0);
        println!(
            "{mode:?}, {} ms: lag {early:.3} in the first 10 s, then {lag:.3}",
            jump / 1e6
        );
        assert!(lag.abs() <= 1.0, "{mode:?}: {lag}");
    }
}

#[test]
fn slip_falls_back_to_async_between_two_rates() {
    let run = follow_for(FollowSetup::new(44_100, 0.0, 441, FollowMode::Slip), 1.0);
    assert_eq!(run.mode, FollowMode::Async);
}

/// The numbers for the report: `cargo test --release -p cuebo-engine --test multidevice
/// follower_numbers -- --ignored --nocapture`.
#[test]
#[ignore]
fn follower_numbers_with_more_jitter() {
    for jitter_ns in [100e3, 200e3, 1e6] {
        for (own_rate, block, mode) in [
            (44_100, 441, FollowMode::Async),
            (48_000, 256, FollowMode::Slip),
        ] {
            let mut setup = FollowSetup::new(own_rate, 200.0, block, mode);
            setup.source.jitter_ns = jitter_ns;
            setup.own.jitter_ns = jitter_ns;
            let run = follow_for(setup, 90.0);
            println!(
                "jitter {} µs, {mode:?}: lag {:.2} / {:.2} / {:.2} / {:.2} samples (0-10, 10-20, 20-30, 30-90 s), ratio {:.1} ppm after 30 s",
                jitter_ns / 1e3,
                run.worst_lag(0.5, 10.0),
                run.worst_lag(10.0, 20.0),
                run.worst_lag(20.0, 30.0),
                run.worst_lag(30.0, 90.0),
                run.worst_ratio_ppm(30.0),
            );
        }
    }
}

fn micros_summary(mut times: Vec<f64>, period_us: f64) -> String {
    let settled = times.split_off(times.len() / 4);
    let mut sorted = settled.clone();
    sorted.sort_by(f64::total_cmp);
    let mean = settled.iter().sum::<f64>() / settled.len() as f64;
    format!(
        "mean {mean:.1} µs, p99 {:.1} µs, max {:.1} µs, {:.2} % of the callback",
        sorted[sorted.len() * 99 / 100],
        sorted[sorted.len() - 1],
        mean / period_us * 100.0,
    )
}

/// The heaviest case of plan 20: `cargo test --release -p cuebo-engine --test multidevice
/// two_followers_of_192_khz -- --ignored --nocapture`.
#[test]
#[ignore]
fn two_followers_of_192_khz_on_44_1_khz_devices_with_blocks_of_64() {
    let source = FakeClock {
        sample_rate: 192_000,
        ppm: 0.0,
        latency_ns: 40e6,
        block: 512,
        jitter_ns: 100e3,
        start_ns: 0.0,
    };
    let owns = [3.7e6, 5.1e6].map(|start_ns| FakeClock {
        sample_rate: 44_100,
        ppm: 200.0,
        latency_ns: 12e6,
        block: 64,
        jitter_ns: 100e3,
        start_ns,
    });
    let mut pairs = owns.map(|_| {
        follow(FollowConfig {
            source_rate: source.sample_rate,
            own_rate: 44_100,
            max_block: 512,
            ring_frames: 1 << 17,
            delay_nanos: 0,
            mode: FollowMode::Async,
        })
    });
    let mut jitter = Lcg(21);
    let mut block = vec![0.0f32; source.block];
    let (mut left, mut right) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    let (mut writes, mut renders) = (Vec::new(), [Vec::new(), Vec::new()]);
    let (mut s, mut o) = (0u64, [0u64; 2]);
    let end = 20e9;
    loop {
        let at_source = source.callback_ns(s);
        let (next, at_own) = (0..2)
            .map(|k| (k, owns[k].callback_ns(o[k])))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        if at_source.min(at_own) > end {
            break;
        }
        if at_source <= at_own {
            let first = s * source.block as u64;
            for (n, value) in block.iter_mut().enumerate() {
                *value = tone((first + n as u64) as f64, source.sample_rate) as f32;
            }
            let heard = source.heard_ns(first as f64) + jitter.next() * source.jitter_ns;
            let began = Instant::now();
            for (tap, _) in &mut pairs {
                tap.write(&block, &block, first as i64, heard as u64, 0);
            }
            writes.push(began.elapsed().as_secs_f64() * 1e6);
            s += 1;
        } else {
            let own = &owns[next];
            let first = o[next] * own.block as u64;
            let reported = own.heard_ns(first as f64) + jitter.next() * own.jitter_ns;
            let began = Instant::now();
            pairs[next]
                .1
                .render(&mut left, &mut right, first as i64, reported as u64);
            renders[next].push(began.elapsed().as_secs_f64() * 1e6);
            o[next] += 1;
        }
    }
    assert!(pairs.iter().all(|(_, follower)| follower.sounding()));
    let source_period = source.block as f64 / f64::from(source.sample_rate) * 1e6;
    println!(
        "slot 1, both taps: {}",
        micros_summary(writes, source_period)
    );
    for (k, times) in renders.into_iter().enumerate() {
        let period = 64.0 / 44_100.0 * 1e6;
        println!("follower {}: {}", k + 2, micros_summary(times, period));
    }
}

#[test]
#[ignore]
fn follower_cpu_per_callback() {
    for (own_rate, mode) in [
        (48_000, FollowMode::Slip),
        (48_000, FollowMode::Async),
        (44_100, FollowMode::Async),
    ] {
        for block in [64, 512] {
            let mut times = Vec::new();
            let mut setup = FollowSetup::new(own_rate, 200.0, block, mode);
            setup.source.latency_ns = 40e6;
            follow_timed(setup, 20.0, |took| times.push(took.as_secs_f64() * 1e6));
            let settled = times.split_off(times.len() / 4);
            let mut sorted = settled.clone();
            sorted.sort_by(f64::total_cmp);
            let mean = settled.iter().sum::<f64>() / settled.len() as f64;
            let p99 = sorted[sorted.len() * 99 / 100];
            let period = block as f64 / f64::from(own_rate) * 1e6;
            println!(
                "{mode:?} 48000 -> {own_rate} Hz, block {block}: mean {mean:.1} µs, p99 {p99:.1} µs, max {:.1} µs, {:.2} % of the callback",
                sorted[sorted.len() - 1],
                mean / period * 100.0,
            );
        }
    }
}
