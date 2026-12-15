//! Finding and listing real audio devices.

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{Device, SupportedStreamConfig, SupportedStreamConfigRange};

use crate::select::pick_by_query;

const COMMON_SAMPLE_RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

pub fn device_name(device: &Device) -> String {
    match device.description() {
        Ok(description) => description.name().to_string(),
        Err(_) => device
            .id()
            .map(|id| id.to_string())
            .unwrap_or_else(|_| "unknown device".to_string()),
    }
}

pub fn output_devices() -> Result<Vec<Device>, String> {
    cpal::default_host()
        .output_devices()
        .map(|devices| devices.collect())
        .map_err(|e| format!("cannot list output devices: {e}"))
}

pub fn input_devices() -> Result<Vec<Device>, String> {
    cpal::default_host()
        .input_devices()
        .map(|devices| devices.collect())
        .map_err(|e| format!("cannot list input devices: {e}"))
}

/// Picks a device by its number in the `devices` listing or by part of its name.
pub fn find_device(devices: Vec<Device>, query: &str, kind: &str) -> Result<Device, String> {
    let names: Vec<String> = devices.iter().map(device_name).collect();
    let index = pick_by_query(&names, query, kind)?;
    Ok(devices
        .into_iter()
        .nth(index)
        .expect("pick_by_query returns a position inside the list"))
}

fn describe_format(config: &SupportedStreamConfig) -> String {
    format!(
        "{} ch, {} Hz, {}",
        config.channels(),
        config.sample_rate(),
        config.sample_format()
    )
}

fn print_device(
    index: usize,
    device: &Device,
    configs: &[SupportedStreamConfigRange],
    default: String,
) {
    let max_channels = configs.iter().map(|c| c.channels()).max().unwrap_or(0);
    let rates: Vec<String> = COMMON_SAMPLE_RATES
        .iter()
        .filter(|rate| {
            configs
                .iter()
                .any(|c| c.min_sample_rate() <= **rate && **rate <= c.max_sample_rate())
        })
        .map(|rate| rate.to_string())
        .collect();
    println!("  {index}: {}", device_name(device));
    println!("       max channels: {max_channels}");
    println!("       sample rates: {}", rates.join(", "));
    println!("       default:      {default}");
}

/// Prints every output and input device of the default host.
pub fn list() -> Result<(), String> {
    println!("host: {}", cpal::default_host().id().name());

    let outputs = output_devices()?;
    if outputs.is_empty() {
        return Err("no output devices found".to_string());
    }
    println!("output devices:");
    for (index, device) in outputs.iter().enumerate() {
        let configs: Vec<_> = device
            .supported_output_configs()
            .map(|c| c.collect())
            .unwrap_or_default();
        let default = device
            .default_output_config()
            .map(|c| describe_format(&c))
            .unwrap_or_else(|e| format!("unavailable ({e})"));
        print_device(index, device, &configs, default);
    }

    let inputs = input_devices()?;
    if inputs.is_empty() {
        println!("input devices: none");
        return Ok(());
    }
    println!("input devices:");
    for (index, device) in inputs.iter().enumerate() {
        let configs: Vec<_> = device
            .supported_input_configs()
            .map(|c| c.collect())
            .unwrap_or_default();
        let default = device
            .default_input_config()
            .map(|c| describe_format(&c))
            .unwrap_or_else(|e| format!("unavailable ({e})"));
        print_device(index, device, &configs, default);
    }
    Ok(())
}
