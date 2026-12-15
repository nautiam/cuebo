//! Plays music plus LTC on a real output device, optionally captures it back, and reports.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{
    Device, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    SupportedStreamConfig, I24,
};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use timecode::ltc::dbfs_to_amplitude;
use timecode::{FrameRate, Timecode};

use crate::channel_map::{fit_channel_map, parse_channel_map};
use crate::devices::{device_name, find_device, input_devices, output_devices};
use crate::loopback::LoopbackAnalyzer;
use crate::render::{LtcSettings, Renderer, Shared, StallWatch};
use crate::report::{judge, stats, Report, Verdict};
use crate::signal::{ClickTrack, Music, WavMusic};

pub struct PlayArgs {
    pub device: String,
    pub map: String,
    pub seconds: u32,
    pub rate: FrameRate,
    pub start: String,
    pub sample_rate: Option<u32>,
    pub level_dbfs: f32,
    pub wav: Option<PathBuf>,
    pub loopback_device: Option<String>,
    pub loopback_ltc: Option<u16>,
    pub loopback_click: Option<u16>,
    pub report: PathBuf,
}

/// Room for the time between callbacks: one entry per callback, enough for hours of small buffers.
const MAX_INTERVALS: usize = 4_000_000;
/// How long to keep capturing after playback ends, so the tail still in the device arrives.
const LOOPBACK_TAIL: Duration = Duration::from_millis(500);
const POLL_INTERVAL: Duration = Duration::from_millis(20);
const PROGRESS_INTERVAL: Duration = Duration::from_secs(30);
/// Playback is given up when the device has not asked for audio for this long.
const STALL_LIMIT: Duration = Duration::from_secs(5);

/// Runs `$call` with the type alias `$t` set to the sample type of `$format`.
macro_rules! with_sample_type {
    ($format:expr, $t:ident => $call:expr) => {
        match $format {
            SampleFormat::I8 => {
                type $t = i8;
                $call
            }
            SampleFormat::I16 => {
                type $t = i16;
                $call
            }
            SampleFormat::I24 => {
                type $t = I24;
                $call
            }
            SampleFormat::I32 => {
                type $t = i32;
                $call
            }
            SampleFormat::U8 => {
                type $t = u8;
                $call
            }
            SampleFormat::U16 => {
                type $t = u16;
                $call
            }
            SampleFormat::F32 => {
                type $t = f32;
                $call
            }
            SampleFormat::F64 => {
                type $t = f64;
                $call
            }
            other => return Err(format!("unsupported sample format {other}")),
        }
    };
}

fn record_error(shared: &Shared, stream: &str, error: cpal::Error) {
    shared.record_error(stream, error.kind() == ErrorKind::Xrun, error.to_string());
}

/// Chooses an output format with enough channels for the map, at the wanted sample rate.
fn choose_output_config(
    device: &Device,
    channels_needed: usize,
    sample_rate: Option<u32>,
) -> Result<SupportedStreamConfig, String> {
    let default = device
        .default_output_config()
        .map_err(|e| format!("cannot read the device's default output format: {e}"))?;
    let rate = sample_rate.unwrap_or(default.sample_rate());
    if default.channels() as usize >= channels_needed && default.sample_rate() == rate {
        return Ok(default);
    }
    let ranges: Vec<_> = device
        .supported_output_configs()
        .map_err(|e| format!("cannot read the device's output formats: {e}"))?
        .collect();
    let max_channels = ranges.iter().map(|r| r.channels()).max().unwrap_or(0);
    let mut candidates: Vec<_> = ranges
        .into_iter()
        .filter(|r| r.channels() as usize >= channels_needed)
        .filter_map(|r| r.try_with_sample_rate(rate))
        .collect();
    candidates.sort_by_key(|c| c.channels());
    candidates.into_iter().next().ok_or_else(|| {
        format!(
            "the device cannot play {channels_needed} channels at {rate} Hz \
             (it has at most {max_channels} channels; see `tc-probe devices`)"
        )
    })
}

fn choose_input_config(
    device: &Device,
    channels_needed: usize,
    sample_rate: u32,
) -> Result<SupportedStreamConfig, String> {
    if let Ok(default) = device.default_input_config() {
        if default.channels() as usize >= channels_needed && default.sample_rate() == sample_rate {
            return Ok(default);
        }
    }
    let mut candidates: Vec<_> = device
        .supported_input_configs()
        .map_err(|e| format!("cannot read the loopback device's input formats: {e}"))?
        .filter(|r| r.channels() as usize >= channels_needed)
        .filter_map(|r| r.try_with_sample_rate(sample_rate))
        .collect();
    candidates.sort_by_key(|c| c.channels());
    candidates.into_iter().next().ok_or_else(|| {
        format!(
            "the loopback device cannot capture {channels_needed} channels at {sample_rate} Hz; \
             input and output must run at the same sample rate"
        )
    })
}

fn build_output<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mut renderer: Renderer,
    shared: Arc<Shared>,
) -> Result<Stream, cpal::Error> {
    device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let frames = data.len() / renderer.channels();
            renderer.render(frames, Instant::now(), |offset, block| {
                for (dst, src) in data[offset..offset + block.len()].iter_mut().zip(block) {
                    *dst = T::from_sample(*src);
                }
            });
        },
        move |error| record_error(&shared, "output", error),
        None,
    )
}

/// Which input channels the capture callback forwards, as (ltc, click) pairs.
struct CaptureChannels {
    channels: usize,
    ltc_index: usize,
    click_index: Option<usize>,
}

fn build_input<T, P>(
    device: &Device,
    config: StreamConfig,
    pick: CaptureChannels,
    mut producer: P,
    overflows: Arc<AtomicU64>,
    shared: Arc<Shared>,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
    P: Producer<Item = f32> + Send + 'static,
{
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            for frame in data.chunks_exact(pick.channels) {
                let ltc = f32::from_sample(frame[pick.ltc_index]);
                let click = pick.click_index.map_or(0.0, |i| f32::from_sample(frame[i]));
                if producer.push_slice(&[ltc, click]) < 2 {
                    overflows.fetch_add(1, Ordering::Relaxed);
                }
            }
        },
        move |error| record_error(&shared, "loopback input", error),
        None,
    )
}

struct LoopbackSetup {
    stream: Stream,
    device_name: String,
    ltc_channel: u16,
    click_channel: Option<u16>,
}

/// Runs the probe, writes the report to `args.report` and returns it.
/// `interrupted` ends playback early; the report is still written.
pub fn run(args: PlayArgs, interrupted: Arc<AtomicBool>) -> Result<Report, String> {
    let map = parse_channel_map(&args.map)?;
    let start = Timecode::parse(&args.start, args.rate)
        .map_err(|e| format!("--start {}: {e:?}", args.start))?;
    let origin_frame = start
        .to_frame_number(args.rate)
        .map_err(|e| format!("--start {}: {e:?}", args.start))?;

    let device = find_device(output_devices()?, &args.device, "output")?;
    let supported = choose_output_config(&device, map.len(), args.sample_rate)?;
    let config = supported.config();
    let sample_rate = config.sample_rate;
    let map = fit_channel_map(&map, config.channels as usize)?;

    let music: Box<dyn Music> = match &args.wav {
        Some(path) => Box::new(WavMusic::open(path, sample_rate)?),
        None => Box::new(ClickTrack { sample_rate }),
    };

    let shared = Arc::new(Shared::new(MAX_INTERVALS));
    let renderer = Renderer::new(
        music,
        map.clone(),
        LtcSettings {
            origin_frame,
            sample_rate,
            rate: args.rate,
            amplitude: dbfs_to_amplitude(args.level_dbfs),
        },
        args.seconds,
        shared.clone(),
    );

    // One second of (ltc, click) pairs: far more than arrives between two polls of the main thread.
    let (producer, mut consumer) = HeapRb::<f32>::new(sample_rate as usize * 2).split();
    let overflows = Arc::new(AtomicU64::new(0));
    let loopback = match &args.loopback_device {
        None => None,
        Some(query) => {
            let ltc_channel = args
                .loopback_ltc
                .ok_or("--loopback-device needs --loopback-ltc <channel>")?;
            let click_channel = args.loopback_click;
            if ltc_channel == 0 || click_channel == Some(0) {
                return Err("loopback channels are numbered from 1".to_string());
            }
            let input = find_device(input_devices()?, query, "input")?;
            let channels_needed = ltc_channel.max(click_channel.unwrap_or(0)) as usize;
            let supported = choose_input_config(&input, channels_needed, sample_rate)?;
            let input_config = supported.config();
            let pick = CaptureChannels {
                channels: input_config.channels as usize,
                ltc_index: ltc_channel as usize - 1,
                click_index: click_channel.map(|c| c as usize - 1),
            };
            let stream = with_sample_type!(supported.sample_format(), T => build_input::<T, _>(
                &input,
                input_config,
                pick,
                producer,
                overflows.clone(),
                shared.clone(),
            ))
            .map_err(|e| format!("cannot open the loopback input stream: {e}"))?;
            Some(LoopbackSetup {
                stream,
                device_name: device_name(&input),
                ltc_channel,
                click_channel,
            })
        }
    };
    let mut analyzer = loopback.as_ref().map(|setup| {
        // A click lands on a frame boundary only when a second is a whole number of frames.
        let measure_click = setup.click_channel.is_some() && !args.rate.is_drop_frame();
        if setup.click_channel.is_some() && !measure_click {
            println!("note: click-to-timecode offset is not measured at 29.97 drop-frame");
        }
        LoopbackAnalyzer::new(sample_rate, args.rate, measure_click)
    });

    let output = with_sample_type!(supported.sample_format(), T => build_output::<T>(
        &device,
        config,
        renderer,
        shared.clone(),
    ))
    .map_err(|e| format!("cannot open the output stream: {e}"))?;
    if let Some(setup) = &loopback {
        setup
            .stream
            .play()
            .map_err(|e| format!("cannot start the loopback input stream: {e}"))?;
    }
    output
        .play()
        .map_err(|e| format!("cannot start the output stream: {e}"))?;

    let map_names: Vec<String> = map.iter().map(|m| m.name().to_string()).collect();
    println!(
        "playing {} s on '{}' ({} ch, {} Hz), channels {}; Ctrl+C stops early",
        args.seconds,
        device_name(&device),
        config.channels,
        sample_rate,
        map_names.join(",")
    );

    let mut pairs = vec![0.0f32; 16_384];
    let (mut ltc_block, mut click_block) = (Vec::new(), Vec::new());
    let mut drain = |analyzer: &mut Option<LoopbackAnalyzer>| {
        let Some(analyzer) = analyzer.as_mut() else {
            return;
        };
        loop {
            // Pairs are pushed whole, so an odd count only means the second half is on its way.
            let available = consumer.occupied_len() / 2 * 2;
            let take = available.min(pairs.len());
            if take == 0 {
                break;
            }
            let got = consumer.pop_slice(&mut pairs[..take]);
            ltc_block.clear();
            click_block.clear();
            for [ltc, click] in pairs[..got].as_chunks::<2>().0 {
                ltc_block.push(*ltc);
                click_block.push(*click);
            }
            analyzer.push(&ltc_block, &click_block);
        }
    };

    let mut last_progress = Instant::now();
    let mut stall = StallWatch::new(Instant::now(), STALL_LIMIT);
    while !shared.finished.load(Ordering::Relaxed) && !interrupted.load(Ordering::Relaxed) {
        std::thread::sleep(POLL_INTERVAL);
        drain(&mut analyzer);
        if stall.stalled(shared.callbacks.load(Ordering::Relaxed), Instant::now()) {
            let message = format!(
                "the device stopped asking for audio for {} s; playback given up",
                STALL_LIMIT.as_secs()
            );
            eprintln!("error: {message}");
            shared.record_error("output", false, message);
            break;
        }
        if last_progress.elapsed() >= PROGRESS_INTERVAL {
            last_progress = Instant::now();
            let played = shared.frames_rendered.load(Ordering::Relaxed) / sample_rate as u64;
            println!("  {played} / {} s", args.seconds);
        }
    }
    if analyzer.is_some() {
        let tail_end = Instant::now() + LOOPBACK_TAIL;
        while Instant::now() < tail_end {
            std::thread::sleep(POLL_INTERVAL);
            drain(&mut analyzer);
        }
    }
    drop(output);
    let loopback_result = loopback.map(|setup| {
        drop(setup.stream);
        drain(&mut analyzer);
        analyzer
            .take()
            .expect("an analyzer exists whenever loopback is set up")
            .finish(setup.device_name, setup.ltc_channel, setup.click_channel)
    });

    let mut stream_errors = shared.stream_errors();
    let dropped = overflows.load(Ordering::Relaxed);
    if dropped > 0 {
        stream_errors.push(format!(
            "loopback input: {dropped} captured frames were dropped before analysis"
        ));
    }
    let (buffer_frames_min, buffer_frames_max) = shared.buffer_frames();

    let mut report = Report {
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        host: cpal::default_host().id().name().to_string(),
        device: device_name(&device),
        device_channels: config.channels,
        sample_rate,
        buffer_frames_min,
        buffer_frames_max,
        channel_map: map_names,
        fps: crate::rate_label(args.rate).to_string(),
        start: start.to_string(),
        seconds_requested: args.seconds,
        frames_rendered: shared.frames_rendered.load(Ordering::Relaxed),
        callbacks: shared.callbacks.load(Ordering::Relaxed),
        callback_interval_ms: stats(&shared.callback_intervals_ms()),
        stream_errors,
        underruns: shared.underruns.load(Ordering::Relaxed),
        loopback: loopback_result,
        verdict: Verdict {
            pass: false,
            reasons: Vec::new(),
        },
    };
    report.verdict = judge(&report);

    std::fs::write(&args.report, report.to_json()?)
        .map_err(|e| format!("cannot write {}: {e}", args.report.display()))?;
    println!("report written to {}", args.report.display());
    Ok(report)
}
