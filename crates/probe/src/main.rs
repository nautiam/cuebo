//! tc-probe: phase 0 hardware probe. Throwaway code; the timecode crate is the keeper.

// Used by the `play` command, which arrives in the next commit.
#[allow(dead_code)]
mod channel_map;
#[allow(dead_code)]
mod loopback;
#[allow(dead_code)]
mod report;
mod selftest;
#[allow(dead_code)]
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

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Selftest => selftest(),
    }
}
