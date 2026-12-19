//! The clock the engine runs on when no device is open: it renders in real time and throws
//! the sound away, so the transport, MTC and Art-Net keep going.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use thread_priority::{set_current_thread_priority, ThreadPriority};

use crate::engine::Renderer;

pub(crate) const SILENT_RATE: u32 = 48_000;
pub(crate) const SILENT_CHANNELS: usize = 2;
const TICK_MS: u64 = 5;
const TICK: Duration = Duration::from_millis(TICK_MS);
const TICK_SAMPLES: u64 = SILENT_RATE as u64 * TICK_MS / 1000;
const CHUNK: u64 = 1024;
/// After a longer stall (a laptop asleep) the time lost is skipped, as a device would.
const MAX_CATCH_UP: u64 = SILENT_RATE as u64;
/// Rendered this far ahead of now, as a device is: a pause is then never behind the timecode
/// the senders have already sent, and a switch is known before it is heard.
const LEAD_MS: u64 = 50;
const LEAD: u64 = SILENT_RATE as u64 * LEAD_MS / 1000;
/// From a command sent to the first sound it changes, the output delay aside.
pub(crate) const HEARD_AFTER: Duration = Duration::from_millis(LEAD_MS + TICK_MS);

/// What the clock drives: the audio side, or a stand-in in tests.
pub(crate) trait Render: Send + 'static {
    fn render(&mut self, out: &mut [f32], heard_at: u64);
}

impl Render for Renderer {
    fn render(&mut self, out: &mut [f32], heard_at: u64) {
        Renderer::render(self, out, heard_at);
    }
}

pub(crate) struct Silent<R = Renderer> {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<R>,
}

impl<R: Render> Silent<R> {
    /// `late`: the longest it woke past its tick, kept at its worst.
    pub(crate) fn start(
        mut renderer: R,
        epoch: Instant,
        late: Arc<AtomicU64>,
    ) -> std::io::Result<Silent<R>> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = thread::Builder::new()
            .name("cuebo-silent".into())
            .spawn(move || {
                // It stands in for a device's realtime callback: held back past LEAD, a pause
                // lands behind what the senders, at this priority too, already sent.
                if let Err(why) = set_current_thread_priority(ThreadPriority::Max) {
                    static TOLD: Once = Once::new();
                    TOLD.call_once(|| {
                        eprintln!("silent clock: raising its priority was refused ({why}), it runs at normal priority");
                    });
                }
                let began = Instant::now();
                let began_nanos = began.duration_since(epoch).as_nanos();
                let mut out = vec![0.0; CHUNK as usize * SILENT_CHANNELS];
                let mut clock = LEAD;
                let mut worst = 0;
                while !stopping.load(Ordering::Acquire) {
                    let due = (began.elapsed().as_nanos() * u128::from(SILENT_RATE) / 1_000_000_000)
                        as u64
                        + LEAD;
                    clock = clock.max(due.saturating_sub(MAX_CATCH_UP));
                    // More than a tick to render: it woke late, and what it renders first is
                    // heard as much earlier than a device would have it.
                    let over = due.saturating_sub(clock).saturating_sub(TICK_SAMPLES);
                    if over > worst {
                        worst = over;
                        // Shared with the silent clocks before this one, of the same engine.
                        late.fetch_max(
                            over * 1_000_000_000 / u64::from(SILENT_RATE),
                            Ordering::Relaxed,
                        );
                    }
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

    pub(crate) fn stop(self) -> R {
        self.stop.store(true, Ordering::Release);
        match self.thread.join() {
            Ok(renderer) => renderer,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When each chunk was due to be heard, when it was rendered, and how many samples it held.
    #[derive(Default)]
    struct Times {
        epoch: Option<Instant>,
        seen: Vec<(u64, u64, usize)>,
    }

    impl Render for Times {
        fn render(&mut self, out: &mut [f32], heard_at: u64) {
            let now = self.epoch.unwrap().elapsed().as_nanos() as u64;
            self.seen.push((heard_at, now, out.len() / SILENT_CHANNELS));
        }
    }

    #[test]
    fn the_silent_clock_is_heard_ahead_of_now() {
        let epoch = Instant::now();
        let times = Times {
            epoch: Some(epoch),
            ..Times::default()
        };
        let silent = Silent::start(times, epoch, Arc::default()).unwrap();
        thread::sleep(Duration::from_millis(1_000));
        let times = silent.stop();
        let samples = |ahead: bool| -> usize {
            let rendered = times
                .seen
                .iter()
                .filter(|(heard, now, _)| !ahead || heard > now);
            rendered.map(|(_, _, samples)| samples).sum()
        };
        assert!(
            samples(false) > SILENT_RATE as usize / 2,
            "{}",
            samples(false)
        );
        // Like a device, it renders what is heard later: the timecode sent meanwhile never runs
        // ahead of the transport. Stalls longer than the lead on a slow machine are let off.
        assert!(
            samples(true) * 5 >= samples(false) * 4,
            "{} of {} samples ahead",
            samples(true),
            samples(false)
        );
    }
}
