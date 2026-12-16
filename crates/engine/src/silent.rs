//! The clock the engine runs on when no device is open: it renders in real time and throws
//! the sound away, so the transport, MTC and Art-Net keep going.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::engine::Renderer;

pub(crate) const SILENT_RATE: u32 = 48_000;
pub(crate) const SILENT_CHANNELS: usize = 2;
const TICK: Duration = Duration::from_millis(5);
const CHUNK: u64 = 1024;
/// After a longer stall (a laptop asleep) the time lost is skipped, as a device would.
const MAX_CATCH_UP: u64 = SILENT_RATE as u64;

pub(crate) struct Silent {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Renderer>,
}

impl Silent {
    pub(crate) fn start(mut renderer: Renderer, epoch: Instant) -> std::io::Result<Silent> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = thread::Builder::new()
            .name("cuebo-silent".into())
            .spawn(move || {
                let began = Instant::now();
                let began_nanos = began.duration_since(epoch).as_nanos();
                let mut out = vec![0.0; CHUNK as usize * SILENT_CHANNELS];
                let mut clock = 0u64;
                while !stopping.load(Ordering::Acquire) {
                    let due = (began.elapsed().as_nanos() * u128::from(SILENT_RATE) / 1_000_000_000)
                        as u64;
                    clock = clock.max(due.saturating_sub(MAX_CATCH_UP));
                    while clock < due {
                        let n = (due - clock).min(CHUNK) as usize;
                        let at = began_nanos
                            + u128::from(clock) * 1_000_000_000 / u128::from(SILENT_RATE);
                        renderer.render(&mut out[..n * SILENT_CHANNELS], at as u64);
                        clock += n as u64;
                    }
                    thread::sleep(TICK);
                }
                renderer
            })?;
        Ok(Silent { stop, thread })
    }

    pub(crate) fn stop(self) -> Renderer {
        self.stop.store(true, Ordering::Release);
        match self.thread.join() {
            Ok(renderer) => renderer,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}
