use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use cuebo_engine::SlotLevels;
use serde::Serialize;
use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{AppHandle, Emitter, Manager, State, Webview, Window, WindowEvent};

use crate::audio::AudioHost;
use crate::commands::CommandError;
use crate::menu::MAIN_LABEL;
use crate::post::post;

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

/// Gives false once the main window is gone, which ends the thread; a send that failed once
/// is not a reason.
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
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives whether a thread was started: never a second one while the first runs.
    pub fn start(&self, source: Arc<dyn LevelSource>, emit: Emit) -> std::io::Result<bool> {
        let mut running = self.lock();
        if running
            .as_ref()
            .is_some_and(|running| !running.thread.is_finished())
        {
            return Ok(false);
        }
        let (stop, stopped) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("cuebo-meters".into())
            .spawn(move || {
                let mut quiet = false;
                loop {
                    match stopped.recv_timeout(TICK) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => return,
                    }
                    let payload = levels_payload(source.take_levels());
                    // No slot to show: said once, not thirty times a second.
                    let empty = payload.slots.is_empty();
                    if empty && quiet {
                        continue;
                    }
                    quiet = empty;
                    if !emit(payload) {
                        return;
                    }
                }
            })?;
        *running = Some(Running { stop, thread });
        Ok(true)
    }

    /// Returns once the thread has ended, so no level is sent after it. The lock is held
    /// throughout, so a start meanwhile waits rather than finds the old thread still there.
    pub fn stop(&self) {
        let mut running = self.lock();
        if let Some(Running { stop, thread }) = running.take() {
            drop(stop);
            let _ = thread.join();
        }
    }

    /// Tells the thread to end without waiting for it.
    pub fn release(&self) {
        if let Some(Running { stop, .. }) = self.lock().take() {
            drop(stop);
        }
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    // On the main thread, which the meter thread's send may be waiting for: no join here.
    if window.label() == MAIN_LABEL && matches!(event, WindowEvent::Destroyed) {
        if let Some(watch) = window.try_state::<MeterWatch>() {
            watch.release();
        }
    }
}

// A reloaded page has not asked for levels, so the old page's thread must not run on.
pub fn page_loading(watch: &MeterWatch, label: &str) {
    if label == MAIN_LABEL {
        watch.release();
    }
}

pub fn on_page_load(webview: &Webview, payload: &PageLoadPayload<'_>) {
    if payload.event() == PageLoadEvent::Started {
        if let Some(watch) = webview.try_state::<MeterWatch>() {
            page_loading(&watch, webview.label());
        }
    }
}

// Async: stopping waits for the thread, which must not hold up the main thread.
#[tauri::command(async)]
pub fn meter_watch(
    app: AppHandle,
    watch: State<'_, MeterWatch>,
    on: bool,
) -> Result<(), CommandError> {
    if !on {
        watch.stop();
        return Ok(());
    }
    let emitter = app.clone();
    let emit: Emit = Box::new(move |payload| {
        if emitter.get_webview_window(MAIN_LABEL).is_none() {
            return false;
        }
        let app = emitter.clone();
        post(move || {
            if let Err(error) = app.emit_to(MAIN_LABEL, EVENT, payload) {
                crate::log::line(format_args!("Cuebo could not send the levels: {error}"));
            }
        });
        true
    });
    watch
        .start(Arc::new(app), emit)
        .map(|_| ())
        .map_err(|error| CommandError::new("io", error))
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
        assert!(watch.start(source.clone(), emit).unwrap());
        let (again, other) = heard();
        assert!(!watch.start(source.clone(), again).unwrap());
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
        watch.start(source.clone(), emit).unwrap();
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
        assert!(watch.start(source, emit).unwrap());
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
    }

    #[test]
    fn a_start_while_a_stop_waits_for_the_thread_runs_after_it() {
        let watch = Arc::new(MeterWatch::default());
        let source = Arc::new(Fake::default());
        let (entered, inside) = mpsc::channel::<()>();
        let (open, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        // The first thread is held inside its send, as on a busy main thread.
        watch
            .start(
                source.clone(),
                Box::new(move |_| {
                    let _ = entered.send(());
                    let _ = gate.lock().unwrap().recv();
                    true
                }),
            )
            .unwrap();
        inside.recv_timeout(Duration::from_secs(2)).unwrap();
        let stopping = {
            let watch = watch.clone();
            std::thread::spawn(move || watch.stop())
        };
        std::thread::sleep(Duration::from_millis(50));
        let (emit, told) = heard();
        let (done, started) = mpsc::channel();
        let starting = {
            let watch = watch.clone();
            std::thread::spawn(move || {
                let _ = done.send(watch.start(source, emit).unwrap());
            })
        };
        // Neither found the old thread gone nor running on: it waits for the stop.
        std::thread::sleep(Duration::from_millis(50));
        assert!(started.try_recv().is_err());
        drop(open);
        stopping.join().unwrap();
        starting.join().unwrap();
        assert!(started.recv().unwrap());
        // The meters live on after the start that came last.
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
    }

    #[test]
    fn a_closing_window_ends_the_thread_without_waiting_for_it() {
        let watch = MeterWatch::default();
        let source = Arc::new(Fake::default());
        let (entered, inside) = mpsc::channel::<()>();
        let (open, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let (ended, gone) = mpsc::channel::<()>();
        watch
            .start(
                source.clone(),
                Box::new(move |_| {
                    let _ = entered.send(());
                    let _ = gate.lock().unwrap().recv();
                    let _ = ended.send(());
                    true
                }),
            )
            .unwrap();
        inside.recv_timeout(Duration::from_secs(2)).unwrap();
        let since = Instant::now();
        watch.release();
        assert!(since.elapsed() < Duration::from_millis(500));
        drop(open);
        gone.recv_timeout(Duration::from_secs(2)).unwrap();
        // Told to stop, it sends nothing more, and a new watch starts its own thread.
        let (emit, told) = heard();
        assert!(watch.start(source, emit).unwrap());
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
    }

    struct Quiet {
        levels: Mutex<Vec<Vec<f32>>>,
        reads: AtomicUsize,
    }

    impl LevelSource for Quiet {
        fn take_levels(&self) -> Vec<SlotLevels> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let mut levels = self.levels.lock().unwrap();
            let peaks = if levels.len() > 1 {
                levels.remove(0)
            } else {
                levels[0].clone()
            };
            if peaks.is_empty() {
                Vec::new()
            } else {
                vec![slot(1, true, &peaks)]
            }
        }
    }

    #[test]
    fn no_levels_are_sent_once_until_there_are_some_again() {
        let watch = MeterWatch::default();
        let source = Arc::new(Quiet {
            levels: Mutex::new(vec![vec![], vec![], vec![0.5], vec![0.25], vec![]]),
            reads: AtomicUsize::new(0),
        });
        let (emit, told) = heard();
        watch.start(source.clone(), emit).unwrap();
        // Counted in reads, not time: a loaded runner stretches each tick several times over.
        let until = Instant::now() + Duration::from_secs(10);
        while source.reads.load(Ordering::SeqCst) < 10 && Instant::now() < until {
            std::thread::sleep(TICK);
        }
        watch.stop();
        assert!(source.reads.load(Ordering::SeqCst) >= 10);
        let sent: Vec<usize> = told.try_iter().map(|payload| payload.slots.len()).collect();
        assert_eq!(sent, [0, 1, 1, 0]);
    }

    #[test]
    fn a_thread_with_nobody_to_hear_ends_and_a_new_watch_starts_one() {
        let watch = MeterWatch::default();
        let source = Arc::new(Fake::default());
        assert!(watch.start(source.clone(), Box::new(|_| false)).unwrap());
        let until = Instant::now() + Duration::from_secs(2);
        while source.reads.load(Ordering::SeqCst) == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(TICK);
        assert_eq!(source.reads.load(Ordering::SeqCst), 1);
        let (emit, told) = heard();
        assert!(watch.start(source, emit).unwrap());
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
        watch.stop();
    }

    #[test]
    fn the_main_page_loading_again_ends_the_thread_and_another_page_does_not() {
        let watch = MeterWatch::default();
        let source = Arc::new(Fake::default());
        let (emit, told) = heard();
        assert!(watch.start(source.clone(), emit).unwrap());
        page_loading(&watch, "video");
        let (again, _) = heard();
        assert!(!watch.start(source.clone(), again).unwrap());
        told.recv_timeout(Duration::from_secs(2)).unwrap();
        page_loading(&watch, MAIN_LABEL);
        // The reloaded page has not asked for levels, and its next ask starts a thread.
        let until = Instant::now() + Duration::from_secs(2);
        while told.recv_timeout(Duration::from_millis(100)).is_ok() {
            assert!(Instant::now() < until, "the thread kept sending");
        }
        let (emit, heard_again) = heard();
        assert!(watch.start(source, emit).unwrap());
        heard_again.recv_timeout(Duration::from_secs(2)).unwrap();
        watch.stop();
    }
}
