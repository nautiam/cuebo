use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use cuebo_engine::SlotLevels;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, Window, WindowEvent};

use crate::audio::AudioHost;
use crate::menu::MAIN_LABEL;

pub const EVENT: &str = "meter://levels";
const TICK: Duration = Duration::from_millis(33);
// JSON has no infinity; a peak this high still reads as clipped.
const LOUDEST: f32 = 1.0e4;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SlotPayload {
    pub slot: u8,
    pub live: bool,
    pub peaks: Vec<f32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LevelsPayload {
    pub slots: Vec<SlotPayload>,
}

/// Where the meters read from: the engine, or a fake in the tests.
pub trait LevelSource: Send + Sync {
    fn take_levels(&self) -> Vec<SlotLevels>;
}

impl LevelSource for AppHandle {
    fn take_levels(&self) -> Vec<SlotLevels> {
        self.try_state::<AudioHost>()
            .map(|host| host.take_levels())
            .unwrap_or_default()
    }
}

fn rounded(peak: f32) -> f32 {
    if peak.is_nan() || peak <= 0.0 {
        return 0.0;
    }
    if peak >= LOUDEST {
        return LOUDEST;
    }
    (peak * 1.0e4).round() / 1.0e4
}

pub fn levels_payload(levels: Vec<SlotLevels>) -> LevelsPayload {
    LevelsPayload {
        slots: levels
            .into_iter()
            .map(|slot| SlotPayload {
                slot: slot.slot,
                live: slot.live,
                peaks: slot.peaks.into_iter().map(rounded).collect(),
            })
            .collect(),
    }
}

/// Gives false once nobody is left to hear, which ends the thread.
pub type Emit = Box<dyn Fn(LevelsPayload) -> bool + Send>;

struct Running {
    // Dropped to stop the thread at once rather than at its next tick.
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

/// The one thread that reads the levels while the page watches them.
#[derive(Default)]
pub struct MeterWatch {
    running: Mutex<Option<Running>>,
}

impl MeterWatch {
    /// Gives whether a thread was started: never a second one while the first runs.
    pub fn start(&self, source: Arc<dyn LevelSource>, emit: Emit) -> bool {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if running
            .as_ref()
            .is_some_and(|running| !running.thread.is_finished())
        {
            return false;
        }
        let (stop, stopped) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("cuebo-meters".into())
            .spawn(move || loop {
                match stopped.recv_timeout(TICK) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => return,
                }
                if !emit(levels_payload(source.take_levels())) {
                    return;
                }
            });
        match thread {
            Ok(thread) => {
                *running = Some(Running { stop, thread });
                true
            }
            Err(_) => false,
        }
    }

    /// Returns once the thread has ended, so no level is sent after it.
    pub fn stop(&self) {
        let running = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(Running { stop, thread }) = running {
            drop(stop);
            let _ = thread.join();
        }
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() == MAIN_LABEL && matches!(event, WindowEvent::Destroyed) {
        if let Some(watch) = window.try_state::<MeterWatch>() {
            watch.stop();
        }
    }
}

// Async: stopping waits for the thread, which must not hold up the main thread.
#[tauri::command(async)]
pub fn meter_watch(app: AppHandle, watch: State<'_, MeterWatch>, on: bool) {
    if !on {
        watch.stop();
        return;
    }
    let emitter = app.clone();
    watch.start(
        Arc::new(app),
        Box::new(move |payload| {
            emitter.get_webview_window(MAIN_LABEL).is_some()
                && emitter.emit_to(MAIN_LABEL, EVENT, payload).is_ok()
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    fn slot(slot: u8, live: bool, peaks: &[f32]) -> SlotLevels {
        SlotLevels {
            slot,
            live,
            peaks: peaks.to_vec(),
        }
    }

    #[derive(Default)]
    struct Fake {
        reads: AtomicUsize,
    }

    impl LevelSource for Fake {
        fn take_levels(&self) -> Vec<SlotLevels> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            vec![slot(1, true, &[0.5, 0.25])]
        }
    }

    fn heard() -> (Emit, mpsc::Receiver<LevelsPayload>) {
        let (tell, told) = mpsc::channel();
        (Box::new(move |payload| tell.send(payload).is_ok()), told)
    }

    #[test]
    fn peaks_are_sent_to_four_places() {
        let payload = levels_payload(vec![
            slot(1, true, &[0.123_456, 1.0, 0.000_04, 0.0]),
            slot(3, false, &[f32::NAN, f32::INFINITY, -0.5, 2.5]),
        ]);
        assert_eq!(
            payload,
            LevelsPayload {
                slots: vec![
                    SlotPayload {
                        slot: 1,
                        live: true,
                        peaks: vec![0.1235, 1.0, 0.0, 0.0],
                    },
                    SlotPayload {
                        slot: 3,
                        live: false,
                        peaks: vec![0.0, LOUDEST, 0.0, 2.5],
                    },
                ],
            }
        );
        assert_eq!(
            serde_json::to_string(&payload.slots[0]).unwrap(),
            r#"{"slot":1,"live":true,"peaks":[0.1235,1.0,0.0,0.0]}"#
        );
        assert_eq!(
            serde_json::to_string(&levels_payload(Vec::new())).unwrap(),
            r#"{"slots":[]}"#
        );
    }

    #[test]
    fn watching_twice_starts_one_thread() {
        let watch = MeterWatch::default();
        let source = Arc::new(Fake::default());
        let (emit, told) = heard();
        assert!(watch.start(source.clone(), emit));
        let (again, other) = heard();
        assert!(!watch.start(source.clone(), again));
        let first = told.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(first.slots[0].peaks, [0.5, 0.25]);
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        // The second call's listener was dropped with it, not run.
        assert!(other.try_recv().is_err());
        watch.stop();
    }

    #[test]
    fn levels_come_about_every_33_ms_and_stop_with_the_watch() {
        let watch = MeterWatch::default();
        let source = Arc::new(Fake::default());
        let (emit, told) = heard();
        let since = Instant::now();
        watch.start(source.clone(), emit);
        for _ in 0..3 {
            told.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        assert!(since.elapsed() >= TICK * 3);
        watch.stop();
        let reads = source.reads.load(Ordering::SeqCst);
        while told.try_recv().is_ok() {}
        std::thread::sleep(TICK * 3);
        assert!(told.try_recv().is_err());
        assert_eq!(source.reads.load(Ordering::SeqCst), reads);
        // Stopped, it may watch again.
        let (emit, told) = heard();
        assert!(watch.start(source, emit));
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
    }

    #[test]
    fn a_thread_with_nobody_to_hear_ends_and_a_new_watch_starts_one() {
        let watch = MeterWatch::default();
        let source = Arc::new(Fake::default());
        assert!(watch.start(source.clone(), Box::new(|_| false)));
        let until = Instant::now() + Duration::from_secs(2);
        while source.reads.load(Ordering::SeqCst) == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(TICK);
        assert_eq!(source.reads.load(Ordering::SeqCst), 1);
        let (emit, told) = heard();
        assert!(watch.start(source, emit));
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
        watch.stop();
    }
}
