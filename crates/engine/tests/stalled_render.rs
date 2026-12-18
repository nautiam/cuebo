//! Art-Net while the device's callbacks are held back past what it renders ahead.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use cuebo_engine::outputs::{Devices, Health, Opened, Renderer};
use cuebo_engine::{
    ArtnetConfig, ArtnetTarget, DeviceInfo, Engine, Loader, Media, MediaError, MediaInfo,
    OpenDevice, PacketSink, Problem, Status, StreamConfig, TrackSpec,
};
use timecode::FrameRate;

const SR: u32 = 48_000;
const BLOCK: u64 = 480;
/// Rendered this far before it is heard, as a device's latency is: past the senders' wait for a
/// stall.
const AHEAD: Duration = Duration::from_millis(40);

type Sent = Arc<Mutex<Vec<[u8; 19]>>>;

struct Recorder(Sent);

impl PacketSink for Recorder {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.0.lock().unwrap().push(*packet);
        Ok(())
    }
}

struct Stalling {
    stalled: Arc<AtomicBool>,
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Devices for Stalling {
    fn list(&self) -> Vec<DeviceInfo> {
        vec![DeviceInfo {
            name: "stalling".into(),
            channels: 2,
            is_default: true,
        }]
    }

    fn open(
        &self,
        _: Option<&str>,
        epoch: Instant,
        make: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        let mut renderer = make(SR, 2);
        let health = Arc::new(Health::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, beat, stalled) = (stop.clone(), health.clone(), self.stalled.clone());
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let ahead = AHEAD.as_nanos() as u64 * u64::from(SR) / 1_000_000_000;
            let mut clock = 0u64;
            let mut out = vec![0.0; BLOCK as usize * 2];
            while !stopping.load(Ordering::SeqCst) {
                if stalled.load(Ordering::SeqCst) {
                    sleep(Duration::from_millis(1));
                    continue;
                }
                let due = began.elapsed().as_nanos() as u64 * u64::from(SR) / 1_000_000_000;
                // As a device does after a stall: what it missed is dropped, not made up.
                clock = clock.max(due.saturating_sub(BLOCK) / BLOCK * BLOCK);
                while clock < due + ahead {
                    let at = began.duration_since(epoch).as_nanos() as u64
                        + clock * 1_000_000_000 / u64::from(SR);
                    beat.callback();
                    renderer.render(&mut out, at);
                    clock += BLOCK;
                }
                sleep(Duration::from_millis(1));
            }
        });
        Ok(Opened {
            info: OpenDevice {
                name: "stalling".into(),
                channels: 2,
                sample_rate: SR,
            },
            health,
            stream: Box::new(Running {
                stop,
                thread: Some(thread),
            }),
        })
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

#[test]
fn a_pause_while_the_device_is_held_back_never_sends_a_frame_behind_the_last() {
    let stalled = Arc::new(AtomicBool::new(false));
    let devices: Arc<dyn Devices> = Arc::new(Stalling {
        stalled: stalled.clone(),
    });
    let engine =
        Engine::start_with_devices(silence(), devices, StreamConfig::in_memory_only(), |_| {});
    engine.set_device(Some("stalling"));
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
    for round in 0..10u64 {
        seq += 1;
        engine.play(seq);
        wait_status(&engine, Status::Playing);
        sleep(Duration::from_millis(200 + round * 7));
        // Held back three frames past what it rendered ahead: the pause lands where it stopped.
        stalled.store(true, Ordering::SeqCst);
        sleep(AHEAD + Duration::from_millis(100));
        seq += 1;
        engine.pause(seq);
        stalled.store(false, Ordering::SeqCst);
        wait_status(&engine, Status::Paused);
        sleep(Duration::from_millis(60));
    }
    drop(engine);
    let frames: Vec<u32> = sent.lock().unwrap().iter().map(frame).collect();
    assert!(frames.len() > 60, "{}", frames.len());
    for pair in frames.windows(2) {
        assert!(
            pair[1] >= pair[0],
            "{} after {}: {frames:?}",
            pair[1],
            pair[0]
        );
    }
}
