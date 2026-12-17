//! LTC on a second audio device, timed by the music device's clock: virtual time, no sleeping.

use std::sync::Arc;

use cuebo_engine::{
    Anchor, ChannelSource, Command, Core, LoadedTrack, Media, Smoother, TimeMap, MAX_CHANNELS,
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
        media: Some(Arc::new(Media {
            sample_rate,
            left: silence.clone(),
            right: silence,
        })),
        frames,
        pre_roll: 0,
        rate,
        offset_frames: OFFSET_FRAMES,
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
    measure_with(music_rate, ltc_rate, rate, ppm, seconds, slip, 1e6)
}

fn measure_with(
    music_rate: u32,
    ltc_rate: u32,
    rate: FrameRate,
    ppm: f64,
    seconds: f64,
    slip: bool,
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
    let map = TimeMap::default();
    let mut renderer = SpikeRenderer::new(ltc_rate, music_rate, rate, slip);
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
            renderer.render(&mut out, first as i64, heard as u64, &map);
        } else {
            out.fill(0.0);
        }
        device.play(&out);
        n2 += 1;
    }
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
            let m = measure_with(
                48_000,
                44_100,
                FrameRate::F25,
                ppm,
                300.0,
                true,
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
