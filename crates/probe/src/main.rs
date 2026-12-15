//! tc-probe: phase 0 hardware probe. Throwaway code; the timecode crate is the keeper.

// Without the `audio` feature only `selftest` is built; the rest is still compiled and tested.
#![cfg_attr(not(feature = "audio"), allow(dead_code))]

mod channel_map;
#[cfg(feature = "audio")]
mod devices;
mod loopback;
#[cfg(feature = "audio")]
mod play;
mod render;
mod report;
mod select;
mod selftest;
mod signal;

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use timecode::FrameRate;

#[derive(Parser)]
#[command(
    name = "tc-probe",
    version,
    about = "Plays music plus LTC on chosen output channels and reports what happened"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render LTC and decode it back, without any audio device
    Selftest,
    /// List the audio devices that `play` can use
    #[cfg(feature = "audio")]
    Devices,
    /// Play music plus LTC on a device and write a report
    #[cfg(feature = "audio")]
    Play(PlayCommand),
}

#[cfg(feature = "audio")]
#[derive(clap::Args)]
struct PlayCommand {
    /// Output device: its number in `tc-probe devices`, or part of its name
    #[arg(long)]
    device: String,
    /// What each output channel carries, in order: MUTE, L, R, MONO or LTC, e.g. L,R,LTC
    #[arg(long)]
    map: String,
    /// How long to play
    #[arg(long, default_value_t = 600)]
    seconds: u32,
    /// Timecode frame rate: 24, 25, 29.97 (drop-frame) or 30
    #[arg(long, default_value = "30", value_parser = parse_fps)]
    fps: FrameRate,
    /// Timecode at the first sample, HH:MM:SS:FF
    #[arg(long, default_value = "01:00:00:00")]
    start: String,
    /// Sample rate in Hz; the device's default when left out
    #[arg(long)]
    sample_rate: Option<u32>,
    /// LTC level in dBFS
    #[arg(long, default_value_t = timecode::ltc::DEFAULT_LTC_LEVEL_DBFS, allow_negative_numbers = true)]
    level_dbfs: f32,
    /// WAV file to play as the music instead of the click track
    #[arg(long)]
    wav: Option<std::path::PathBuf>,
    /// Input device that hears the output through a cable: number or part of its name
    #[arg(long)]
    loopback_device: Option<String>,
    /// Input channel (from 1) wired to the LTC output
    #[arg(long, requires = "loopback_device")]
    loopback_ltc: Option<u16>,
    /// Input channel (from 1) wired to a music output, to measure click against timecode
    #[arg(long, requires = "loopback_device")]
    loopback_click: Option<u16>,
    /// Where to write the JSON report
    #[arg(long, default_value = "tc-probe.report.json")]
    report: std::path::PathBuf,
}

const SELFTEST_SAMPLE_RATES: [u32; 2] = [44_100, 48_000];
const SELFTEST_SECONDS: u32 = 60;

pub fn rate_label(rate: FrameRate) -> &'static str {
    match rate {
        FrameRate::F24 => "24",
        FrameRate::F25 => "25",
        FrameRate::F2997Df => "29.97",
        FrameRate::F30 => "30",
    }
}

/// Reads a frame rate as `rate_label` writes it.
pub fn parse_fps(text: &str) -> Result<FrameRate, String> {
    FrameRate::ALL
        .into_iter()
        .find(|rate| rate_label(*rate) == text.trim())
        .ok_or_else(|| format!("unknown frame rate '{text}': use one of 24, 25, 29.97, 30"))
}

fn selftest() -> ExitCode {
    let mut all_passed = true;
    for sample_rate in SELFTEST_SAMPLE_RATES {
        for rate in FrameRate::ALL {
            let result = selftest::run_selftest(sample_rate, rate, SELFTEST_SECONDS);
            let passed = result.passed();
            all_passed &= passed;
            println!(
                "{sample_rate} Hz, {} fps: {} frames decoded, {} frame errors, max offset {} samples: {}",
                rate_label(rate),
                result.frames_decoded,
                result.frame_errors,
                result.max_offset_samples,
                if passed { "PASS" } else { "FAIL" }
            );
        }
    }
    if all_passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(feature = "audio")]
fn devices() -> ExitCode {
    match devices::list() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(feature = "audio")]
fn play(command: PlayCommand) -> ExitCode {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let interrupted = Arc::new(AtomicBool::new(false));
    let flag = interrupted.clone();
    if let Err(e) = ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed)) {
        eprintln!("warning: Ctrl+C will not write a report ({e})");
    }
    let args = play::PlayArgs {
        device: command.device,
        map: command.map,
        seconds: command.seconds,
        rate: command.fps,
        start: command.start,
        sample_rate: command.sample_rate,
        level_dbfs: command.level_dbfs,
        wav: command.wav,
        loopback_device: command.loopback_device,
        loopback_ltc: command.loopback_ltc,
        loopback_click: command.loopback_click,
        report: command.report,
    };
    match play::run(args, interrupted) {
        Ok(report) => {
            println!("{}", report.verdict.line());
            if report.verdict.pass {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Selftest => selftest(),
        #[cfg(feature = "audio")]
        Command::Devices => devices(),
        #[cfg(feature = "audio")]
        Command::Play(command) => play(command),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_four_frame_rates() {
        assert_eq!(parse_fps("24"), Ok(FrameRate::F24));
        assert_eq!(parse_fps("25"), Ok(FrameRate::F25));
        assert_eq!(parse_fps("29.97"), Ok(FrameRate::F2997Df));
        assert_eq!(parse_fps("30"), Ok(FrameRate::F30));
    }

    #[test]
    fn every_rate_label_parses_back_to_its_rate() {
        for rate in FrameRate::ALL {
            assert_eq!(parse_fps(rate_label(rate)), Ok(rate));
        }
    }

    #[test]
    fn rejects_an_unknown_frame_rate_and_lists_the_valid_ones() {
        let error = parse_fps("23.976").unwrap_err();
        assert!(error.contains("23.976"), "{error}");
        assert!(error.contains("24, 25, 29.97, 30"), "{error}");
    }
}
