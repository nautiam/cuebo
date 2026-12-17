//! Plays a file through the engine, to try it on a real machine.
//!
//! cargo run -p cuebo-engine --release --example play -- <file> [--device <name>]
//!     [--route L,R,LTC] [--seconds N] [--offset 01:00:00:00] [--rate 30] [--mtc [port]]
//!
//! Without a file it lists the output devices.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::thread::sleep;
use std::time::Duration;

use cuebo_engine::{load_media, ChannelSource, Engine, EngineEvent, MtcConfig, TrackSpec};
use timecode::{FrameRate, Timecode};

struct Args {
    file: Option<PathBuf>,
    device: Option<String>,
    route: Option<Vec<ChannelSource>>,
    seconds: u32,
    offset: String,
    rate: FrameRate,
    /// `Some(None)`: MTC to the virtual port.
    mtc: Option<Option<String>>,
}

fn parse_route(text: &str) -> Result<Vec<ChannelSource>, String> {
    text.split(',')
        .map(|part| match part.trim().to_ascii_uppercase().as_str() {
            "L" | "LEFT" => Ok(ChannelSource::Left),
            "R" | "RIGHT" => Ok(ChannelSource::Right),
            "M" | "MONO" => Ok(ChannelSource::Mono),
            "LTC" => Ok(ChannelSource::Ltc),
            "-" | "MUTE" => Ok(ChannelSource::Mute),
            other => Err(format!("unknown channel source {other:?}")),
        })
        .collect()
}

fn parse_rate(text: &str) -> Result<FrameRate, String> {
    match text {
        "24" => Ok(FrameRate::F24),
        "25" => Ok(FrameRate::F25),
        "29.97" => Ok(FrameRate::F2997Df),
        "30" => Ok(FrameRate::F30),
        other => Err(format!("unknown frame rate {other:?}: 24, 25, 29.97 or 30")),
    }
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        file: None,
        device: None,
        route: None,
        seconds: 5,
        offset: "01:00:00:00".into(),
        rate: FrameRate::F30,
        mtc: None,
    };
    let mut words = std::env::args().skip(1).peekable();
    while let Some(word) = words.next() {
        if word == "--mtc" {
            let port = words.next_if(|next| !next.starts_with("--") && args.file.is_some());
            args.mtc = Some(port);
            continue;
        }
        let mut value = || words.next().ok_or(format!("{word} needs a value"));
        match word.as_str() {
            "--device" => args.device = Some(value()?),
            "--route" => args.route = Some(parse_route(&value()?)?),
            "--seconds" => {
                args.seconds = value()?.parse().map_err(|e| format!("--seconds: {e}"))?
            }
            "--offset" => args.offset = value()?,
            "--rate" => args.rate = parse_rate(&value()?)?,
            _ if args.file.is_none() && !word.starts_with("--") => args.file = Some(word.into()),
            _ => return Err(format!("unexpected argument {word:?}")),
        }
    }
    Ok(args)
}

fn main() -> Result<(), String> {
    let args = parse_args()?;
    let engine = Engine::start(|event| {
        if let EngineEvent::Status(status) = event {
            println!("status: {status:?}");
        }
    });
    let Some(file) = args.file else {
        let devices = engine.devices();
        if devices.is_empty() {
            println!("no output devices");
        }
        for device in devices {
            let default = if device.is_default { ", default" } else { "" };
            println!("{} ({} channels{default})", device.name, device.channels);
        }
        return Ok(());
    };

    // Decoded once here only to learn the file's rate and length, as the app knows them.
    let (_, info) =
        load_media(&file, &[], 48_000, &AtomicBool::new(false)).map_err(|e| e.to_string())?;
    let offset_frames = Timecode::parse(&args.offset, args.rate)
        .and_then(|tc| tc.to_frame_number(args.rate))
        .map_err(|e| format!("--offset: {e:?}"))?;

    engine.set_device(args.device.as_deref());
    println!("opened: {:?}", engine.status());
    if let Some(port) = &args.mtc {
        engine.set_mtc(MtcConfig {
            enabled: true,
            port: port.clone(),
            offset_frames: 0,
        });
    }
    if let Some(route) = &args.route {
        engine.set_routing(route);
    }
    engine.load(
        1,
        Some(TrackSpec {
            id: "play".into(),
            media: Some(file),
            sample_rate: info.sample_rate,
            frames: info.frames,
            pre_roll_samples: 0,
            rate: args.rate,
            offset_frames,
            ltc_channels: vec![],
            main_gain_db: 0.0,
            aux: [None, None],
        }),
    );
    engine.play(2);
    for _ in 0..args.seconds {
        sleep(Duration::from_secs(1));
        let state = engine.state();
        let seconds = state.position_samples as f64 / f64::from(state.sample_rate.max(1));
        println!("{:?} at {seconds:.3} s", state.status);
    }
    engine.pause(3);
    sleep(Duration::from_millis(50));
    println!("end: {:?}, {:?}", engine.state(), engine.status());
    Ok(())
}
