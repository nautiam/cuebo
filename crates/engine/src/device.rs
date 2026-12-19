//! The real output device, through cpal.

use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream,
    StreamConfig, I24,
};

pub(crate) use crate::device_watch::unique_names;
use crate::device_watch::{CpalNames, DeviceNames, Listed};
use crate::engine::{no_device_named, DeviceInfo, DeviceRef, OpenDevice, Problem};
use crate::ltc_out::LtcRenderer;
use crate::outputs::{Devices, Health, Opened, Renderer};
use crate::route::MAX_CHANNELS;

/// One output format a device offers.
pub(crate) struct Candidate {
    pub channels: u16,
    pub format: SampleFormat,
    pub min_rate: u32,
    pub max_rate: u32,
}

/// Higher is better; 0 is a format the engine cannot write.
pub(crate) fn format_rank(format: SampleFormat) -> u8 {
    match format {
        SampleFormat::F32 => 8,
        SampleFormat::I32 => 7,
        SampleFormat::I24 => 6,
        SampleFormat::I16 => 5,
        SampleFormat::F64 => 4,
        SampleFormat::U16 => 3,
        SampleFormat::I8 => 2,
        SampleFormat::U8 => 1,
        _ => 0,
    }
}

/// The candidate to open at the device's default rate: the most channels the engine drives,
/// then the best format.
pub(crate) fn pick_config(candidates: &[Candidate], default_rate: u32) -> Option<(usize, u32)> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.channels > 0 && format_rank(c.format) > 0)
        .filter(|(_, c)| c.min_rate <= default_rate && default_rate <= c.max_rate)
        .max_by_key(|(_, c)| {
            let fits = usize::from(c.channels) <= MAX_CHANNELS;
            let channels = i32::from(c.channels);
            (
                fits,
                if fits { channels } else { -channels },
                format_rank(c.format),
            )
        })
        .map(|(index, _)| (index, default_rate))
}

pub(crate) fn device_name(device: &Device) -> String {
    match device.description() {
        Ok(description) => description.name().to_string(),
        Err(_) => device
            .id()
            .map(|id| id.to_string())
            .unwrap_or_else(|_| "unknown device".to_string()),
    }
}

pub(crate) fn device_id(device: &Device) -> Option<String> {
    device.id().ok().map(|id| id.id().to_string())
}

/// ALSA ids that name a card by its index count as none: the index can point at another card
/// after a replug.
pub(crate) fn stored_id(display: &str) -> Option<String> {
    let (host, id) = display.split_once(':')?;
    if host.is_empty() || id.is_empty() {
        return None;
    }
    let by_index = host == "alsa"
        && id.split_once(':').is_some_and(|(_, args)| {
            args.split(',').enumerate().any(|(place, arg)| {
                arg.strip_prefix("CARD=")
                    .or((place == 0).then_some(arg))
                    .is_some_and(|card| {
                        !card.is_empty() && card.bytes().all(|b| b.is_ascii_digit())
                    })
            })
        });
    (!by_index).then(|| display.to_string())
}

pub(crate) fn device_ref_id(device: &Device) -> Option<String> {
    device.id().ok().and_then(|id| stored_id(&id.to_string()))
}

/// By id alone when there is one, never the label: a twin must not open in its place.
pub(crate) fn pick(listed: &[(String, Option<String>)], target: &DeviceRef) -> Option<usize> {
    listed.iter().position(|(label, id)| match &target.id {
        Some(wanted) => id.as_ref() == Some(wanted),
        None => *label == target.label,
    })
}

/// The device's own entry in the list, so its name reads the same there.
pub(crate) fn label_in(
    listed: impl IntoIterator<Item = (Device, String)>,
    device: &Device,
) -> String {
    let id = device_id(device);
    listed
        .into_iter()
        .find(|(listed, _)| id.is_some() && device_id(listed) == id)
        .map(|(_, label)| label)
        .unwrap_or_else(|| device_name(device).trim().to_string())
}

/// Every output device with its unique name.
fn named_devices(host: &cpal::Host) -> Result<Vec<(Device, String)>, cpal::Error> {
    let devices: Vec<Device> = host.output_devices()?.collect();
    let names: Vec<(String, Option<String>)> = devices
        .iter()
        .map(|device| (device_name(device), device_id(device)))
        .collect();
    Ok(devices.into_iter().zip(unique_names(&names)).collect())
}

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
            other => {
                return Err(Problem::DeviceOpen(format!(
                    "unsupported sample format {other}"
                )))
            }
        }
    };
}

/// Frames rendered at a time, so a device buffer of any size needs no allocation.
const SCRATCH_FRAMES: usize = 4096;

/// What a stream's callback runs: the music, or the LTC of a device beside it.
trait Render: Send + 'static {
    fn render(&mut self, out: &mut [f32], heard_at: u64);
}

impl Render for Renderer {
    fn render(&mut self, out: &mut [f32], heard_at: u64) {
        Renderer::render(self, out, heard_at);
    }
}

impl Render for LtcRenderer {
    fn render(&mut self, out: &mut [f32], heard_at: u64) {
        LtcRenderer::render(self, out, heard_at);
    }
}

fn build<T: SizedSample + FromSample<f32>, R: Render>(
    device: &Device,
    config: StreamConfig,
    mut renderer: R,
    health: Arc<Health>,
    epoch: Instant,
) -> Result<Stream, cpal::Error> {
    let channels = usize::from(config.channels.max(1));
    let rate = u64::from(config.sample_rate.max(1));
    let mut scratch = vec![0.0f32; SCRATCH_FRAMES * channels];
    let beat = health.clone();
    device.build_output_stream(
        config,
        move |data: &mut [T], info: &OutputCallbackInfo| {
            beat.callback();
            let now = epoch.elapsed().as_nanos() as u64;
            let frames = (data.len() / channels) as u64;
            let stamp = info.timestamp();
            let reported = stamp
                .playback
                .checked_duration_since(stamp.callback)
                .filter(|latency| !latency.is_zero());
            let latency =
                reported.unwrap_or_else(|| Duration::from_nanos(frames * 1_000_000_000 / rate));
            let nanos = latency.as_nanos() as u64;
            match reported {
                Some(_) => beat.note_latency(nanos, frames as usize),
                None => beat.note_guessed_latency(nanos, frames as usize),
            }
            let mut done = 0u64;
            for chunk in data.chunks_mut(scratch.len()) {
                let rendered = &mut scratch[..chunk.len()];
                let at = now + latency.as_nanos() as u64 + done * 1_000_000_000 / rate;
                renderer.render(rendered, at);
                for (slot, sample) in chunk.iter_mut().zip(rendered.iter()) {
                    *slot = T::from_sample(*sample);
                }
                done += (chunk.len() / channels) as u64;
            }
        },
        move |error| match error.kind() {
            ErrorKind::Xrun => health.xrun(),
            ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => {
                health.lose(error.to_string())
            }
            ErrorKind::StreamInvalidated => health.invalidate(error.to_string()),
            // Running without real-time priority, or rerouted to the new default: still playing.
            _ => {}
        },
        None,
    )
}

pub(crate) struct Cpal;

impl Devices for Cpal {
    fn list(&self) -> Vec<DeviceInfo> {
        let host = cpal::default_host();
        let default = host
            .default_output_device()
            .and_then(|device| device_id(&device));
        let Ok(devices) = named_devices(&host) else {
            return Vec::new();
        };
        devices
            .into_iter()
            .map(|(device, name)| {
                let channels = device
                    .supported_output_configs()
                    .map(|configs| configs.map(|config| config.channels()).max().unwrap_or(0))
                    .unwrap_or(0);
                DeviceInfo {
                    is_default: default.is_some() && device_id(&device) == default,
                    id: device_ref_id(&device),
                    name,
                    channels,
                }
            })
            .collect()
    }

    fn open(
        &self,
        device: Option<&DeviceRef>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        open_with(device, epoch, make)
    }

    fn open_ltc(
        &self,
        device: &DeviceRef,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> LtcRenderer,
    ) -> Result<Opened, Problem> {
        open_with(Some(device), epoch, make)
    }

    fn outputs(&self) -> Vec<(String, Option<String>)> {
        CpalNames.outputs()
    }

    fn outputs_with_ids(&self) -> Vec<Listed> {
        CpalNames.outputs_with_ids()
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        CpalNames.inputs()
    }

    fn default_output(&self) -> Option<String> {
        CpalNames.default_output()
    }
}

fn open_with<R: Render>(
    target: Option<&DeviceRef>,
    epoch: Instant,
    make: &mut dyn FnMut(u32, usize) -> R,
) -> Result<Opened, Problem> {
    let host = cpal::default_host();
    let list_error = |error: cpal::Error| Problem::DeviceOpen(error.to_string());
    let (device, label) = match target {
        None => {
            let device = host.default_output_device().ok_or(Problem::NoDevice)?;
            let label = label_in(named_devices(&host).into_iter().flatten(), &device);
            (device, label)
        }
        Some(target) => {
            let mut devices = named_devices(&host).map_err(list_error)?;
            if devices.is_empty() {
                return Err(Problem::NoDevice);
            }
            let listed: Vec<(String, Option<String>)> = devices
                .iter()
                .map(|(device, label)| (label.clone(), device_ref_id(device)))
                .collect();
            let index = pick(&listed, target).ok_or_else(|| no_device_named(&target.label))?;
            devices.swap_remove(index)
        }
    };
    let open_error = |error: cpal::Error| Problem::DeviceOpen(error.to_string());
    let default_rate = device
        .default_output_config()
        .map_err(open_error)?
        .sample_rate();
    let mut ranges: Vec<_> = device
        .supported_output_configs()
        .map_err(open_error)?
        .collect();
    let candidates: Vec<Candidate> = ranges
        .iter()
        .map(|range| Candidate {
            channels: range.channels(),
            format: range.sample_format(),
            min_rate: range.min_sample_rate(),
            max_rate: range.max_sample_rate(),
        })
        .collect();
    let (index, rate) = pick_config(&candidates, default_rate).ok_or_else(|| {
        Problem::DeviceOpen(format!(
            "no output format the engine can use at {default_rate} Hz"
        ))
    })?;
    let supported = ranges.swap_remove(index).with_sample_rate(rate);
    let format = supported.sample_format();
    let config = supported.config();
    let channels = config.channels;
    let renderer = make(rate, usize::from(channels));
    let health = Arc::new(Health::default());
    let stream = with_sample_type!(format, T => build::<T, R>(&device, config, renderer, health.clone(), epoch))
            .map_err(open_error)?;
    stream.play().map_err(open_error)?;
    let stream: Box<dyn Any> = Box::new(stream);
    Ok(Opened {
        info: OpenDevice {
            id: device_ref_id(&device),
            name: label,
            channels,
            sample_rate: rate,
        },
        health,
        stream,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::SampleFormat::{F32, I16, I24};

    fn candidate(channels: u16, format: cpal::SampleFormat, min: u32, max: u32) -> Candidate {
        Candidate {
            channels,
            format,
            min_rate: min,
            max_rate: max,
        }
    }

    #[test]
    fn picks_the_most_channels_at_the_default_rate() {
        let candidates = [
            candidate(2, F32, 44_100, 48_000),
            candidate(8, I16, 48_000, 48_000),
        ];
        assert_eq!(pick_config(&candidates, 48_000), Some((1, 48_000)));
    }

    #[test]
    fn prefers_float_among_equal_channel_counts() {
        let candidates = [
            candidate(2, I16, 48_000, 48_000),
            candidate(2, F32, 48_000, 48_000),
            candidate(2, I24, 48_000, 48_000),
        ];
        assert_eq!(pick_config(&candidates, 48_000), Some((1, 48_000)));
    }

    #[test]
    fn skips_configs_without_the_default_rate() {
        let candidates = [
            candidate(2, F32, 44_100, 48_000),
            candidate(8, F32, 96_000, 96_000),
        ];
        assert_eq!(pick_config(&candidates, 48_000), Some((0, 48_000)));
    }

    #[test]
    fn caps_the_channel_count() {
        let candidates = [
            candidate(128, F32, 48_000, 48_000),
            candidate(64, I16, 48_000, 48_000),
            candidate(32, F32, 48_000, 48_000),
        ];
        assert_eq!(pick_config(&candidates, 48_000), Some((1, 48_000)));
        // With nothing that fits, the smallest of the rest: its extra channels stay silent.
        let candidates = [
            candidate(256, F32, 48_000, 48_000),
            candidate(128, F32, 48_000, 48_000),
        ];
        assert_eq!(pick_config(&candidates, 48_000), Some((1, 48_000)));
    }

    fn named(list: &[(&str, Option<&str>)]) -> Vec<String> {
        let devices: Vec<(String, Option<String>)> = list
            .iter()
            .map(|(name, id)| (name.to_string(), id.map(str::to_string)))
            .collect();
        unique_names(&devices)
    }

    #[test]
    fn repeated_names_get_their_id_and_unique_ones_stay() {
        let names = named(&[
            ("sof-hda-dsp, ", Some("hw:CARD=sofhdadsp,DEV=0")),
            ("PipeWire Sound Server", Some("pipewire")),
            ("sof-hda-dsp, ", Some("hw:CARD=sofhdadsp,DEV=1")),
        ]);
        assert_eq!(
            names,
            [
                "sof-hda-dsp, (hw:CARD=sofhdadsp,DEV=0)",
                "PipeWire Sound Server",
                "sof-hda-dsp, (hw:CARD=sofhdadsp,DEV=1)",
            ]
        );
    }

    #[test]
    fn a_repeated_name_without_an_id_gets_its_place() {
        let names = named(&[("x", None), ("x", Some("b")), ("y", None), ("x", None)]);
        assert_eq!(names, ["x #1", "x (b)", "y", "x #3"]);
    }

    #[test]
    fn names_stay_unique_when_ids_repeat() {
        let names = named(&[("x", Some("a")), ("x", Some("a")), ("x", Some("c"))]);
        assert_eq!(names, ["x (a) #1", "x (a) #2", "x (c)"]);
    }

    #[test]
    fn nothing_usable_gives_none() {
        assert_eq!(pick_config(&[], 48_000), None);
        let candidates = [
            candidate(0, F32, 48_000, 48_000),
            candidate(2, F32, 96_000, 192_000),
        ];
        assert_eq!(pick_config(&candidates, 48_000), None);
    }

    #[test]
    fn a_stored_id_keeps_its_host() {
        assert_eq!(
            stored_id("alsa:hw:CARD=USB,DEV=0").as_deref(),
            Some("alsa:hw:CARD=USB,DEV=0")
        );
        assert_eq!(
            stored_id("wasapi:{0.0.0.1}").as_deref(),
            Some("wasapi:{0.0.0.1}")
        );
    }

    #[test]
    fn an_alsa_id_by_card_index_is_not_stored() {
        assert_eq!(stored_id("alsa:hw:CARD=1,DEV=0"), None);
        assert_eq!(stored_id("alsa:plughw:CARD=0,DEV=3"), None);
        assert_eq!(stored_id("alsa:hw:0,0"), None);
        assert_eq!(stored_id("alsa:plughw:1"), None);
        assert_eq!(
            stored_id("alsa:hw:CARD=,DEV=0").as_deref(),
            Some("alsa:hw:CARD=,DEV=0")
        );
        assert_eq!(stored_id("jack:system:1").as_deref(), Some("jack:system:1"));
        assert_eq!(
            stored_id("alsa:hw:CARD=X1,DEV=0").as_deref(),
            Some("alsa:hw:CARD=X1,DEV=0")
        );
    }

    #[test]
    fn an_id_with_no_host_is_not_stored() {
        assert_eq!(stored_id("USB"), None);
        assert_eq!(stored_id("alsa:"), None);
        assert_eq!(stored_id(":hw:CARD=USB,DEV=0"), None);
        assert_eq!(stored_id(""), None);
    }

    fn listed() -> Vec<(String, Option<String>)> {
        vec![
            ("USB (id1)".to_string(), Some("alsa:id1".to_string())),
            ("USB (id2)".to_string(), Some("alsa:id2".to_string())),
            ("Built-in".to_string(), None),
        ]
    }

    #[test]
    fn a_ref_with_an_id_is_found_by_id_under_another_label() {
        let target = DeviceRef {
            id: Some("alsa:id2".to_string()),
            label: "USB".to_string(),
            base: "USB".to_string(),
        };
        assert_eq!(pick(&listed(), &target), Some(1));
    }

    #[test]
    fn a_ref_with_an_id_is_not_found_by_label_when_its_id_is_gone() {
        let target = DeviceRef {
            id: Some("alsa:id9".to_string()),
            label: "USB (id1)".to_string(),
            base: "USB".to_string(),
        };
        assert_eq!(pick(&listed(), &target), None);
    }

    #[test]
    fn a_ref_with_no_id_is_found_by_label() {
        assert_eq!(pick(&listed(), &DeviceRef::from("Built-in")), Some(2));
        assert_eq!(pick(&listed(), &DeviceRef::from("USB (id1)")), Some(0));
        assert_eq!(pick(&listed(), &DeviceRef::from("USB")), None);
    }
}
