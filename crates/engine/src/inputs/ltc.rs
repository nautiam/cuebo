//! LTC from an audio input. The device callback only copies the LTC channel into a ring; the
//! `cuebo-ltc-in` thread decodes it and times each frame by when its samples were captured.
// Without devices, only the tests read a capture.
#![cfg_attr(not(feature = "audio"), allow(dead_code, unused_imports))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use timecode::ltc::scan::{match_rate, MeasuredRate};
use timecode::ltc::{DecodedFrame, LtcDecoder};
use timecode::FrameRate;

use super::{Fed, ProblemFlag};
use crate::chase::{InputProblem, SampleKind, TimecodeSample, TimecodeSource};

/// Device blocks the ring holds marks for; far more than arrive between two reads.
const MARKS: usize = 1024;
const RING_SECONDS: usize = 1;
const SCRATCH_FRAMES: usize = 4096;
const IDLE: Duration = Duration::from_millis(2);
/// The rate is measured over at least this many samples' worth of seconds.
const MEASURE_SECONDS: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputDeviceInfo {
    pub name: String,
    pub channels: u16,
    pub is_default: bool,
}

/// One device block: where it starts in the stream and when its first sample was captured.
#[derive(Clone, Copy, Debug)]
struct Mark {
    first: u64,
    frames: u32,
    capture: Instant,
}

/// The device callback's half.
pub(crate) struct Writer {
    samples: HeapProd<f32>,
    marks: HeapProd<Mark>,
    next: u64,
}

impl Writer {
    /// One block of `channels` interleaved samples with the LTC on `channel`. Never allocates.
    pub(crate) fn write<T: Copy>(
        &mut self,
        data: &[T],
        channels: usize,
        channel: usize,
        capture: Instant,
        to_f32: impl Fn(T) -> f32,
    ) {
        let channels = channels.max(1);
        let frames = data.len() / channels;
        let first = self.next;
        self.next += frames as u64;
        // A block that does not fit is skipped whole: the reader sees the gap in the marks.
        if channel >= channels
            || frames > u32::MAX as usize
            || self.samples.vacant_len() < frames
            || self.marks.is_full()
        {
            return;
        }
        for frame in data.chunks_exact(channels) {
            let _ = self.samples.try_push(to_f32(frame[channel]));
        }
        let _ = self.marks.try_push(Mark {
            first,
            frames: frames as u32,
            capture,
        });
    }
}

/// Consecutive frames measured so far for the rate.
struct Measure {
    first_end: u64,
    last_end: u64,
    reference: u64,
    intervals: u64,
}

/// The decoding thread's half.
pub(crate) struct Reader {
    samples: HeapCons<f32>,
    marks: HeapCons<Mark>,
    sample_rate: u32,
    decoder: LtcDecoder,
    /// Stream index of the decoder's first sample.
    base: u64,
    next: u64,
    scratch: Vec<f32>,
    rate: Option<FrameRate>,
    measure: Option<Measure>,
}

pub(crate) fn capture(sample_rate: u32, ring_frames: usize) -> (Writer, Reader) {
    let (samples, samples_out) = HeapRb::<f32>::new(ring_frames.max(1)).split();
    let (marks, marks_out) = HeapRb::<Mark>::new(MARKS).split();
    let writer = Writer {
        samples,
        marks,
        next: 0,
    };
    let reader = Reader {
        samples: samples_out,
        marks: marks_out,
        sample_rate: sample_rate.max(1),
        decoder: LtcDecoder::new(sample_rate.max(1)),
        base: 0,
        next: 0,
        scratch: vec![0.0; SCRATCH_FRAMES],
        rate: None,
        measure: None,
    };
    (writer, reader)
}

impl Reader {
    /// Decodes every block captured so far; false when there was none.
    pub(crate) fn read(&mut self, out: &mut impl FnMut(TimecodeSample)) -> bool {
        let mut any = false;
        while let Some(mark) = self.marks.try_pop() {
            any = true;
            if mark.first != self.next {
                self.decoder = LtcDecoder::new(self.sample_rate);
                self.base = mark.first;
                self.measure = None;
            }
            self.next = mark.first + u64::from(mark.frames);
            let mut left = mark.frames as usize;
            while left > 0 {
                let chunk = left.min(self.scratch.len());
                let popped = self.samples.pop_slice(&mut self.scratch[..chunk]);
                left -= chunk;
                for frame in self.decoder.push(&self.scratch[..popped]) {
                    self.accept(frame, mark, out);
                }
                if popped < chunk {
                    break;
                }
            }
        }
        any
    }

    fn accept(&mut self, frame: DecodedFrame, mark: Mark, out: &mut impl FnMut(TimecodeSample)) {
        let end = self.base + frame.end_sample;
        let in_step = self.measure_rate(end, frame.drop_frame);
        let Some(rate) = self.rate.filter(|_| in_step) else {
            return;
        };
        if frame.drop_frame != rate.is_drop_frame() {
            return;
        }
        let Ok(number) = frame.timecode.to_frame_number(rate) else {
            return;
        };
        let (num, den) = rate.exact();
        let frame_length = Duration::from_nanos(den * 1_000_000_000 / num);
        let Some(at) = self
            .instant_of(end, mark)
            .and_then(|end| end.checked_sub(frame_length))
        else {
            return;
        };
        out(TimecodeSample {
            at,
            frame: number,
            rate,
            kind: SampleKind::Running,
        });
    }

    fn instant_of(&self, sample: u64, mark: Mark) -> Option<Instant> {
        let nanos = |samples: u64| {
            Duration::from_nanos(
                (u128::from(samples) * 1_000_000_000 / u128::from(self.sample_rate)) as u64,
            )
        };
        if sample >= mark.first {
            mark.capture.checked_add(nanos(sample - mark.first))
        } else {
            mark.capture.checked_sub(nanos(mark.first - sample))
        }
    }

    /// Whether this frame came one frame of the rate followed after the one before. A sender that
    /// changed rate, straight on or across a stop, numbers at the new one: dropped until measured.
    fn measure_rate(&mut self, end: u64, drop_frame: bool) -> bool {
        let sr = u64::from(self.sample_rate);
        let Some(measure) = self.measure.as_mut() else {
            self.measure = Some(Measure {
                first_end: end,
                last_end: end,
                reference: 0,
                intervals: 0,
            });
            return false;
        };
        let gap = end.saturating_sub(measure.last_end);
        // A frame of 23.976 to 30 fps, within 2 % of the first gap of this stretch.
        let plausible = 31 * gap >= sr && 23 * gap <= sr;
        let near = |reference: u64| 50 * gap.abs_diff(reference) <= reference;
        let in_step = plausible
            && self.rate.is_some_and(|rate| {
                let (num, den) = rate.exact();
                near(sr * den / num)
            });
        let near = measure.reference == 0 || near(measure.reference);
        if !plausible || !near {
            *measure = Measure {
                first_end: end,
                last_end: end,
                reference: 0,
                intervals: 0,
            };
            return in_step;
        }
        if measure.reference == 0 {
            measure.reference = gap;
        }
        measure.last_end = end;
        measure.intervals += 1;
        let span = end - measure.first_end;
        if span < MEASURE_SECONDS * sr {
            return in_step;
        }
        let fps_milli = (u128::from(measure.intervals) * u128::from(sr) * 1000 / u128::from(span))
            .min(u128::from(u32::MAX)) as u32;
        self.rate = match match_rate(
            measure.intervals,
            span,
            self.sample_rate,
            drop_frame,
            fps_milli,
        ) {
            MeasuredRate::Known(rate) => Some(rate),
            // Within 0.2 %, as 29.97 and 23.976 non-drop are: followed as 30 and 24, as over MTC.
            MeasuredRate::Other {
                fps_milli,
                drop_frame,
            } => FrameRate::ALL.into_iter().find(|rate| {
                let (num, den) = rate.exact();
                let nominal = (num * 1000 / den) as u32;
                rate.is_drop_frame() == drop_frame && 500 * nominal.abs_diff(fps_milli) <= nominal
            }),
        };
        *measure = Measure {
            first_end: end,
            last_end: end,
            reference: 0,
            intervals: 0,
        };
        in_step
    }
}

fn run(
    mut reader: Reader,
    samples: SyncSender<TimecodeSample>,
    stop: &AtomicBool,
    problem: &ProblemFlag,
) {
    while !stop.load(Ordering::Relaxed) {
        let read = reader.read(&mut |sample| {
            let _ = samples.try_send(sample);
        });
        if !read {
            std::thread::sleep(IDLE);
        }
        if problem.get().is_some() {
            return;
        }
    }
}

/// A source reading an already captured stream, for tests without a device.
#[cfg(test)]
pub(crate) fn from_reader(reader: Reader) -> Box<dyn TimecodeSource> {
    let (samples, received) = super::queue();
    let stop = Arc::new(AtomicBool::new(false));
    let problem = ProblemFlag::default();
    let thread = {
        let (stop, problem) = (stop.clone(), problem.clone());
        std::thread::Builder::new()
            .name("cuebo-ltc-in".into())
            .spawn(move || run(reader, samples, &stop, &problem))
            .ok()
    };
    Box::new(Fed::new(received, problem, stop, thread, None))
}

type OpenFed = fn(Option<&str>, u16) -> Result<(Fed, String), InputProblem>;

/// Keeps its channel, so it opens itself again once the device is back.
struct LtcIn {
    device: Option<String>,
    channel: u16,
    fed: Option<Fed>,
    opened: Option<String>,
    open: OpenFed,
}

impl TimecodeSource for LtcIn {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        if let Some(fed) = &mut self.fed {
            fed.poll(out);
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        match &self.fed {
            Some(fed) => fed.problem(),
            None => Some(InputProblem::InputDevice),
        }
    }

    fn input_device(&self) -> Option<String> {
        self.device.clone()
    }

    fn opened_device(&self) -> Option<String> {
        let gone = self.problem() == Some(InputProblem::InputDevice);
        self.opened.clone().filter(|_| !gone)
    }

    fn reopen(&mut self, device: &str) -> bool {
        // Closed first: some systems will not open a device a dead stream still holds.
        self.fed = None;
        self.opened = None;
        let Ok((fed, opened)) = (self.open)(Some(device), self.channel) else {
            return false;
        };
        self.fed = Some(fed);
        self.opened = Some(opened);
        self.device = Some(device.to_string());
        true
    }
}

/// `device: None` is the default input. `channel` counts from 0.
#[cfg(feature = "audio")]
pub fn open_ltc(
    device: Option<&str>,
    channel: u16,
) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    let (fed, opened) = open_fed(device, channel)?;
    Ok(Box::new(LtcIn {
        device: device.map(str::to_string),
        channel,
        fed: Some(fed),
        opened: Some(opened),
        open: open_fed,
    }))
}

#[cfg(feature = "audio")]
fn open_fed(device: Option<&str>, channel: u16) -> Result<(Fed, String), InputProblem> {
    let (samples, received) = super::queue();
    let stop = Arc::new(AtomicBool::new(false));
    let problem = ProblemFlag::default();
    let (opened, wait) = std::sync::mpsc::sync_channel(1);
    let device = device.map(str::to_string);
    let thread = {
        let (stop, problem) = (stop.clone(), problem.clone());
        std::thread::Builder::new()
            .name("cuebo-ltc-in".into())
            .spawn(move || {
                // cpal streams are not Send everywhere, so this thread owns it from start to end.
                let stream = device::open(device.as_deref(), usize::from(channel), &problem);
                let reader = match stream {
                    Ok((stream, reader, label)) => {
                        let _ = opened.send(Ok(label));
                        Some((stream, reader))
                    }
                    Err(error) => {
                        let _ = opened.send(Err(error));
                        None
                    }
                };
                if let Some((_stream, reader)) = reader {
                    run(reader, samples, &stop, &problem);
                }
            })
            .map_err(|_| InputProblem::InputDevice)?
    };
    match wait.recv() {
        Ok(Ok(label)) => Ok((Fed::new(received, problem, stop, Some(thread), None), label)),
        Ok(Err(error)) => {
            let _ = thread.join();
            Err(error)
        }
        Err(_) => Err(InputProblem::InputDevice),
    }
}

#[cfg(not(feature = "audio"))]
pub fn open_ltc(_: Option<&str>, _: u16) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    Err(InputProblem::InputDevice)
}

#[cfg(feature = "audio")]
pub fn ltc_input_devices() -> Vec<InputDeviceInfo> {
    device::list()
}

#[cfg(not(feature = "audio"))]
pub fn ltc_input_devices() -> Vec<InputDeviceInfo> {
    Vec::new()
}

#[cfg(feature = "audio")]
mod device {
    use std::time::{Duration, Instant};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{
        Device, ErrorKind, FromSample, InputCallbackInfo, SampleFormat, SizedSample, Stream,
        StreamConfig, I24,
    };

    use super::{capture, InputDeviceInfo, Reader, Writer, RING_SECONDS};
    use crate::chase::InputProblem;
    use crate::device::{device_id, device_name, format_rank, label_in, unique_names};
    use crate::inputs::ProblemFlag;

    fn named(host: &cpal::Host) -> Vec<(Device, String)> {
        let Ok(devices) = host.input_devices() else {
            return Vec::new();
        };
        let devices: Vec<Device> = devices.collect();
        let names: Vec<(String, Option<String>)> = devices
            .iter()
            .map(|device| (device_name(device), device_id(device)))
            .collect();
        devices.into_iter().zip(unique_names(&names)).collect()
    }

    pub(super) fn list() -> Vec<InputDeviceInfo> {
        let host = cpal::default_host();
        let default = host
            .default_input_device()
            .and_then(|device| device_id(&device));
        named(&host)
            .into_iter()
            .map(|(device, name)| InputDeviceInfo {
                is_default: default.is_some() && device_id(&device) == default,
                channels: device
                    .supported_input_configs()
                    .map(|configs| configs.map(|config| config.channels()).max().unwrap_or(0))
                    .unwrap_or(0),
                name,
            })
            .collect()
    }

    pub(super) fn open(
        name: Option<&str>,
        channel: usize,
        problem: &ProblemFlag,
    ) -> Result<(Stream, Reader, String), InputProblem> {
        let host = cpal::default_host();
        let (device, label) = match name {
            None => host.default_input_device().map(|device| {
                let label = label_in(named(&host), &device);
                (device, label)
            }),
            Some(name) => named(&host).into_iter().find(|(_, label)| label == name),
        }
        .ok_or(InputProblem::InputDevice)?;
        let lost = |_| InputProblem::InputDevice;
        let default = device.default_input_config().map_err(lost)?;
        let supported = if usize::from(default.channels()) > channel {
            default
        } else {
            let rate = default.sample_rate();
            device
                .supported_input_configs()
                .map_err(lost)?
                .filter(|range| usize::from(range.channels()) > channel)
                .filter(|range| format_rank(range.sample_format()) > 0)
                .filter_map(|range| range.try_with_sample_rate(rate))
                .max_by_key(|config| format_rank(config.sample_format()))
                .ok_or(InputProblem::InputDevice)?
        };
        let format = supported.sample_format();
        let config = supported.config();
        let rate = config.sample_rate.max(1);
        let (writer, reader) = capture(rate, rate as usize * RING_SECONDS);
        let problem = problem.clone();
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, channel, writer, problem),
            SampleFormat::I16 => build::<i16>(&device, config, channel, writer, problem),
            SampleFormat::I32 => build::<i32>(&device, config, channel, writer, problem),
            SampleFormat::I24 => build::<I24>(&device, config, channel, writer, problem),
            SampleFormat::F64 => build::<f64>(&device, config, channel, writer, problem),
            SampleFormat::U16 => build::<u16>(&device, config, channel, writer, problem),
            SampleFormat::I8 => build::<i8>(&device, config, channel, writer, problem),
            SampleFormat::U8 => build::<u8>(&device, config, channel, writer, problem),
            _ => return Err(InputProblem::InputDevice),
        }
        .map_err(lost)?;
        stream.play().map_err(lost)?;
        Ok((stream, reader, label))
    }

    fn build<T>(
        device: &Device,
        config: StreamConfig,
        channel: usize,
        mut writer: Writer,
        problem: ProblemFlag,
    ) -> Result<Stream, cpal::Error>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let channels = usize::from(config.channels.max(1));
        let rate = u64::from(config.sample_rate.max(1));
        device.build_input_stream(
            config,
            move |data: &[T], info: &InputCallbackInfo| {
                let now = Instant::now();
                let frames = (data.len() / channels) as u64;
                let stamp = info.timestamp();
                let delay = stamp
                    .callback
                    .checked_duration_since(stamp.capture)
                    .filter(|delay| !delay.is_zero())
                    .unwrap_or_else(|| Duration::from_nanos(frames * 1_000_000_000 / rate));
                let capture = now.checked_sub(delay).unwrap_or(now);
                writer.write(data, channels, channel, capture, f32::from_sample_);
            },
            move |error| match error.kind() {
                ErrorKind::DeviceNotAvailable
                | ErrorKind::HostUnavailable
                | ErrorKind::StreamInvalidated => problem.set(InputProblem::InputDevice),
                _ => {}
            },
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chase::{ChaseConfig, ChaseState, Chaser, DEFAULT_FREEWHEEL_FRAMES};
    use std::sync::atomic::AtomicUsize;
    use timecode::ltc::{dbfs_to_amplitude, render_ltc};
    use timecode::{sample_at_frame, Timecode};

    const BLOCK: usize = 480;

    fn origin(rate: FrameRate) -> u64 {
        Timecode::parse("01:00:00:00", rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap()
    }

    /// `seconds` of LTC from 01:00:00:00 on channel 1 of a stereo input, music-like noise on 0.
    fn stereo(sample_rate: u32, rate: FrameRate, seconds: u32, amplitude: f32) -> Vec<f32> {
        let frames = (seconds * sample_rate) as usize;
        let mut code = vec![0.0f32; frames];
        render_ltc(&mut code, 0, origin(rate), sample_rate, rate, amplitude);
        let mut seed = 7u32;
        code.iter()
            .flat_map(|&ltc| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                [(seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5, ltc]
            })
            .collect()
    }

    /// Feeds `data` block by block as if captured from `start`, reading after each block.
    fn feed(sample_rate: u32, data: &[f32], start: Instant) -> Vec<TimecodeSample> {
        let (mut writer, mut reader) = capture(sample_rate, sample_rate as usize);
        let mut found = Vec::new();
        for (index, block) in data.chunks(BLOCK * 2).enumerate() {
            let first = (index * BLOCK) as u64;
            let at = start + Duration::from_nanos(first * 1_000_000_000 / u64::from(sample_rate));
            writer.write(block, 2, 1, at, |sample| sample);
            reader.read(&mut |sample| found.push(sample));
        }
        found
    }

    fn check_timing(sample_rate: u32, rate: FrameRate, found: &[TimecodeSample], start: Instant) {
        assert!(
            found.len() > 25,
            "{rate:?} at {sample_rate}: {} samples",
            found.len()
        );
        let origin = origin(rate);
        for sample in found {
            assert_eq!(sample.rate, rate);
            assert_eq!(sample.kind, SampleKind::Running);
            let k = sample.frame - origin;
            let expected = start
                + Duration::from_nanos(
                    sample_at_frame(k as i64, sample_rate, rate) as u64 * 1_000_000_000
                        / u64::from(sample_rate),
                );
            let error = if sample.at > expected {
                sample.at - expected
            } else {
                expected - sample.at
            };
            assert!(
                error <= Duration::from_millis(1),
                "{rate:?} at {sample_rate}: frame {k} is {error:?} off"
            );
        }
    }

    #[test]
    fn every_rate_is_timed_within_a_millisecond() {
        for sample_rate in [44_100, 48_000] {
            for rate in FrameRate::ALL {
                let start = Instant::now();
                let data = stereo(sample_rate, rate, 3, 0.5);
                let found = feed(sample_rate, &data, start);
                check_timing(sample_rate, rate, &found, start);
            }
        }
    }

    #[test]
    fn nothing_comes_out_before_a_second_of_measuring() {
        let start = Instant::now();
        let data = stereo(48_000, FrameRate::F25, 3, 0.5);
        let found = feed(48_000, &data, start);
        let first = found.first().unwrap().frame - origin(FrameRate::F25);
        assert!((25..=27).contains(&first), "first frame {first}");
    }

    #[test]
    fn inverted_and_quiet_ltc_are_timed_the_same() {
        let start = Instant::now();
        let quiet = stereo(48_000, FrameRate::F30, 3, dbfs_to_amplitude(-40.0));
        check_timing(48_000, FrameRate::F30, &feed(48_000, &quiet, start), start);
        let inverted: Vec<f32> = stereo(48_000, FrameRate::F30, 3, 0.5)
            .iter()
            .enumerate()
            .map(|(index, &sample)| if index % 2 == 1 { -sample } else { sample })
            .collect();
        check_timing(
            48_000,
            FrameRate::F30,
            &feed(48_000, &inverted, start),
            start,
        );
    }

    #[test]
    fn noise_alone_gives_nothing() {
        let mut seed = 1u32;
        let noise: Vec<f32> = (0..48_000 * 3 * 2)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            })
            .collect();
        assert!(feed(48_000, &noise, Instant::now()).is_empty());
    }

    #[test]
    fn a_block_that_does_not_fit_is_skipped_and_decoding_starts_over() {
        let sample_rate = 48_000;
        let data = stereo(sample_rate, FrameRate::F25, 4, 0.5);
        let (mut writer, mut reader) = capture(sample_rate, BLOCK * 4);
        let start = Instant::now();
        let mut found = Vec::new();
        for (index, block) in data.chunks(BLOCK * 2).enumerate() {
            let first = (index * BLOCK) as u64;
            let at = start + Duration::from_nanos(first * 1_000_000_000 / u64::from(sample_rate));
            writer.write(block, 2, 1, at, |sample| sample);
            // The reader falls behind by more than the ring holds, two seconds in.
            if !(199..205).contains(&index) {
                reader.read(&mut |sample| found.push(sample));
            }
        }
        check_timing(sample_rate, FrameRate::F25, &found, start);
        let frames: Vec<u64> = found.iter().map(|sample| sample.frame).collect();
        assert!(frames.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_wrong_channel_writes_nothing() {
        let (mut writer, mut reader) = capture(48_000, 48_000);
        writer.write(&[0.5f32; 64], 2, 2, Instant::now(), |sample| sample);
        assert!(!reader.read(&mut |_| panic!("no sample")));
    }

    #[test]
    fn the_reader_thread_hands_samples_to_poll() {
        let sample_rate = 48_000;
        let data = stereo(sample_rate, FrameRate::F25, 3, 0.5);
        let (mut writer, reader) = capture(sample_rate, data.len());
        let start = Instant::now();
        for (index, block) in data.chunks(BLOCK * 2).enumerate() {
            let first = (index * BLOCK) as u64;
            let at = start + Duration::from_nanos(first * 1_000_000_000 / u64::from(sample_rate));
            writer.write(block, 2, 1, at, |sample| sample);
        }
        let mut source = from_reader(reader);
        let mut found = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while found.len() < 40 && Instant::now() < deadline {
            source.poll(&mut found);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(found.len() >= 40, "{} samples", found.len());
        assert_eq!(source.problem(), None);
        check_timing(sample_rate, FrameRate::F25, &found, start);
    }

    static OPEN_FEDS: AtomicUsize = AtomicUsize::new(0);
    static OPENS: AtomicUsize = AtomicUsize::new(0);
    static REFUSE: AtomicBool = AtomicBool::new(false);

    struct Live;

    impl Drop for Live {
        fn drop(&mut self) {
            OPEN_FEDS.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn live_fed(problem: Option<InputProblem>) -> Fed {
        let (sender, received) = crate::inputs::queue();
        let flag = ProblemFlag::default();
        if let Some(problem) = problem {
            flag.set(problem);
        }
        OPEN_FEDS.fetch_add(1, Ordering::SeqCst);
        let keep: Box<dyn Send> = Box::new((sender, Live));
        Fed::new(
            received,
            flag,
            Arc::new(AtomicBool::new(false)),
            None,
            Some(keep),
        )
    }

    fn fake_open(device: Option<&str>, channel: u16) -> Result<(Fed, String), InputProblem> {
        assert_eq!((device, channel), (Some("Mic #2"), 1));
        assert_eq!(
            OPEN_FEDS.load(Ordering::SeqCst),
            0,
            "the old stream is still open"
        );
        OPENS.fetch_add(1, Ordering::SeqCst);
        if REFUSE.load(Ordering::SeqCst) {
            return Err(InputProblem::InputDevice);
        }
        Ok((live_fed(None), "Mic #2".into()))
    }

    #[test]
    fn a_lost_input_opens_its_channel_again_under_the_name_listed_now() {
        let mut source = LtcIn {
            device: Some("Mic".into()),
            channel: 1,
            fed: Some(live_fed(Some(InputProblem::InputDevice))),
            opened: Some("Mic".into()),
            open: fake_open,
        };
        assert_eq!(source.input_device().as_deref(), Some("Mic"));
        assert_eq!(source.opened_device(), None, "gone");
        assert_eq!(source.problem(), Some(InputProblem::InputDevice));
        REFUSE.store(true, Ordering::SeqCst);
        assert!(!source.reopen("Mic #2"));
        assert_eq!(source.problem(), Some(InputProblem::InputDevice));
        assert_eq!(source.input_device().as_deref(), Some("Mic"));
        assert_eq!(source.opened_device(), None);
        let mut out = Vec::new();
        source.poll(&mut out);
        assert!(out.is_empty());
        REFUSE.store(false, Ordering::SeqCst);
        assert!(source.reopen("Mic #2"));
        assert_eq!(source.problem(), None);
        assert_eq!(source.input_device().as_deref(), Some("Mic #2"));
        assert_eq!(source.opened_device().as_deref(), Some("Mic #2"));
        assert_eq!(OPENS.load(Ordering::SeqCst), 2);
    }

    /// The control loop's view: every 10 ms it takes in what the reader has decoded, then asks.
    /// Also the tick the last block came in on: the signal stops there.
    fn states_while_polled(rate: FrameRate, block: usize) -> (Vec<ChaseState>, usize) {
        let sample_rate = 48_000u32;
        let data = stereo(sample_rate, rate, 4, 0.5);
        let (mut writer, mut reader) = capture(sample_rate, sample_rate as usize);
        let mut chaser = Chaser::new(ChaseConfig::default());
        let start = Instant::now();
        let time_of = |samples: usize| {
            start + Duration::from_nanos(samples as u64 * 1_000_000_000 / u64::from(sample_rate))
        };
        let blocks: Vec<&[f32]> = data.chunks(block * 2).collect();
        let mut next_block = 0;
        let mut last_tick = 0;
        let mut states = Vec::new();
        for tick in 0..600 {
            let now = start + Duration::from_millis(10 * tick as u64);
            // A block reaches the reader once its last sample is captured.
            while next_block < blocks.len() && time_of((next_block + 1) * block) <= now {
                writer.write(blocks[next_block], 2, 1, time_of(next_block * block), |s| s);
                next_block += 1;
                last_tick = tick;
            }
            reader.read(&mut |sample| chaser.push_received(sample, now));
            states.push(chaser.state_at(now));
        }
        (states, last_tick)
    }

    #[test]
    fn real_ltc_locks_stays_locked_and_is_let_go_soon_after_it_stops() {
        for rate in [FrameRate::F25, FrameRate::F30] {
            for block in [480, 2048, 4096] {
                let (states, last_tick) = states_while_polled(rate, block);
                let locked = |state: &ChaseState| matches!(state, ChaseState::Locked { .. });
                let first = states.iter().position(locked);
                // A second of measuring the rate, then a few frames to lock.
                assert!(
                    first.is_some_and(|tick| tick <= 160),
                    "{rate:?}, blocks of {block}: never locked, last {:?}",
                    states.last()
                );
                let first = first.unwrap();
                let broken = states[first..last_tick]
                    .iter()
                    .position(|state| !locked(state));
                assert_eq!(
                    broken.map(|tick| (first + tick, states[first + tick])),
                    None,
                    "{rate:?}, blocks of {block}: lost the lock"
                );
                // Due 1.5 frames on, held back by up to a frame, a block and a tick, then the
                // freewheel.
                let (num, den) = rate.exact();
                let frame = den as f64 / num as f64;
                let bound = 2.5 * frame
                    + block as f64 / 48_000.0
                    + 0.01
                    + f64::from(DEFAULT_FREEWHEEL_FRAMES) * frame;
                let gone = states[last_tick..]
                    .iter()
                    .position(|state| *state == ChaseState::NoSignal);
                assert!(
                    gone.is_some_and(|ticks| ticks as f64 * 0.01 <= bound + 0.01),
                    "{rate:?}, blocks of {block}: no signal after {gone:?} ticks, bound {bound} s"
                );
            }
        }
    }

    /// `seconds` of LTC from `tc`, rendered as if at `rendered_at` Hz, on channel 1.
    fn ltc_part(rendered_at: u32, rate: FrameRate, tc: &str, seconds: u32) -> Vec<f32> {
        let mut code = vec![0.0f32; (seconds * rendered_at) as usize];
        let from = Timecode::parse(tc, rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap();
        render_ltc(&mut code, 0, from, rendered_at, rate, 0.5);
        code.iter().flat_map(|&ltc| [0.0, ltc]).collect()
    }

    #[test]
    fn non_drop_29_97_is_read_as_30() {
        // 30 fps rendered at 48 048 Hz plays at 29.97 fps at 48 000 Hz.
        let data = ltc_part(48_048, FrameRate::F30, "01:00:00:00", 3);
        let found = feed(48_000, &data, Instant::now());
        assert!(found.len() > 25, "{} samples", found.len());
        assert!(found.iter().all(|sample| sample.rate == FrameRate::F30));
    }

    #[test]
    fn a_rate_switch_is_measured_again_and_never_read_at_the_old_rate() {
        // Straight on, and across a stop of half a second, as a DAW does.
        for (from, to, stop) in [
            (FrameRate::F25, FrameRate::F30, 0),
            (FrameRate::F24, FrameRate::F25, 0),
            (FrameRate::F25, FrameRate::F30, 24_000),
        ] {
            let mut data = ltc_part(48_000, from, "01:00:00:00", 2);
            data.extend(vec![0.0; 2 * stop]);
            data.extend(ltc_part(48_000, to, "02:00:00:00", 2));
            let start = Instant::now();
            let switch =
                start + Duration::from_nanos((96_000 + stop as u64) * 1_000_000_000 / 48_000);
            let found = feed(48_000, &data, start);
            let old: Vec<_> = found
                .iter()
                .filter(|sample| sample.rate == from && sample.at >= switch)
                .collect();
            assert!(old.is_empty(), "{to:?} read at {from:?}: {old:?}");
            let first = found.iter().find(|sample| sample.rate == to);
            assert!(
                first.is_some_and(|sample| sample.at <= switch + Duration::from_millis(1300)),
                "{from:?} to {to:?}: first at {to:?} {:?} after",
                first.map(|sample| sample.at - switch)
            );
        }
    }
}
