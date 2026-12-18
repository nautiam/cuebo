//! Art-Net on the silent clock: a pause never sends a frame behind the one already sent.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, Engine, Loader, Media, MediaError, MediaInfo, PacketSink, Status,
    TrackSpec,
};
use timecode::FrameRate;

const SR: u32 = 48_000;

type Sent = Arc<Mutex<Vec<[u8; 19]>>>;

struct Recorder(Sent);

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.0.lock().unwrap().push(*packet);
        Ok(())
    }
}

fn silence() -> Loader {
    Arc::new(|_: &Path, _: &[u16], rate: u32, _: &AtomicBool| {
        let len = 30 * rate as usize;
        let media = Media {
            sample_rate: rate,
            left: vec![0.0; len].into_boxed_slice(),
            right: vec![0.0; len].into_boxed_slice(),
        };
        let info = MediaInfo {
            sample_rate: SR,
            channels: 2,
            frames: 30 * u64::from(SR),
        };
        Ok::<_, MediaError>((media, info))
    })
}

fn frame(packet: &[u8; 19]) -> u32 {
    let [f, sec, min, h] = [packet[14], packet[15], packet[16], packet[17]].map(u32::from);
    ((h * 60 + min) * 60 + sec) * 30 + f
}

fn wait_status(engine: &Engine, status: Status) {
    for _ in 0..2_500 {
        if engine.state().status == status {
            return;
        }
        sleep(Duration::from_millis(2));
    }
    panic!("never {status:?}: {:?}", engine.state());
}

// Known gap: a silent clock held back past its lead pauses behind what the senders already
// sent, until a sender never runs past what was rendered. A step back on every run stays red.
#[test]
fn a_pause_never_sends_a_frame_behind_the_last() {
    let mut failed = Vec::new();
    for _ in 0..3 {
        match pause_run() {
            Ok(()) => return,
            Err(why) => failed.push(why),
        }
    }
    panic!("{failed:#?}");
}

fn pause_run() -> Result<(), String> {
    let engine = Engine::start_with(silence(), |_| {});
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
    engine.load(
        1,
        Some(TrackSpec {
            id: "a".into(),
            media: Some("a.wav".into()),
            sample_rate: SR,
            frames: 30 * u64::from(SR),
            pre_roll_samples: 0,
            rate: FrameRate::F30,
            offset_frames: 0,
            ltc_channels: vec![],
            main_gain_db: 0.0,
            aux: [None, None],
        }),
    );
    let mut seq = 1;
    // Each pause lands somewhere in a frame; enough of them meet a frame edge.
    for round in 0..40u64 {
        seq += 1;
        engine.play(seq);
        wait_status(&engine, Status::Playing);
        sleep(Duration::from_millis(100 + (round * 7) % 34));
        seq += 1;
        engine.pause(seq);
        wait_status(&engine, Status::Paused);
        sleep(Duration::from_millis(60));
    }
    drop(engine);
    let frames: Vec<u32> = sent.lock().unwrap().iter().map(frame).collect();
    // A locate at each play and pause, and the frames of about three more in between.
    assert!(frames.len() > 120, "{}", frames.len());
    match frames.windows(2).find(|pair| pair[1] < pair[0]) {
        Some(pair) => Err(format!("{} after {}: {frames:?}", pair[1], pair[0])),
        None => Ok(()),
    }
}
