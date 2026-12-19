//! An LTC input whose device is unplugged opens again by itself when the name is back.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cuebo_engine::chase::{ChaseConfig, InputProblem, TimecodeSample, TimecodeSource};
use cuebo_engine::outputs::{DeviceRef, Devices, Opened, Renderer};
use cuebo_engine::{
    ChaseMode, DeviceInfo, Engine, InProblem, Loader, MediaError, Problem, StreamConfig,
};

/// The watch looks once a second; this is well past two looks on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(8);

/// No output at all, so the engine stays on the silent clock; inputs come and go.
#[derive(Default)]
struct Inputs {
    listed: Mutex<Vec<String>>,
    reads: AtomicUsize,
}

impl Devices for Inputs {
    fn list(&self) -> Vec<DeviceInfo> {
        Vec::new()
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let listed = self.listed.lock().unwrap();
        listed.iter().map(|name| (name.clone(), None)).collect()
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        _: Instant,
        _: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        Err(Problem::NoDevice)
    }
}

#[derive(Default)]
struct Plug {
    lost: AtomicBool,
    /// Whether a reopen works.
    opens: AtomicBool,
    reopens: AtomicUsize,
    reopened_as: Mutex<Vec<String>>,
}

struct Source {
    device: Option<String>,
    plug: Arc<Plug>,
}

impl TimecodeSource for Source {
    fn poll(&mut self, _: &mut Vec<TimecodeSample>) {}

    fn problem(&self) -> Option<InputProblem> {
        self.plug
            .lost
            .load(Ordering::SeqCst)
            .then_some(InputProblem::InputDevice)
    }

    fn input_device(&self) -> Option<String> {
        self.device.clone()
    }

    fn opened_device(&self) -> Option<String> {
        self.device.clone().filter(|_| self.problem().is_none())
    }

    fn reopen(&mut self, device: &str) -> bool {
        self.plug.reopens.fetch_add(1, Ordering::SeqCst);
        self.plug.reopened_as.lock().unwrap().push(device.into());
        let opens = self.plug.opens.load(Ordering::SeqCst);
        if opens {
            self.plug.lost.store(false, Ordering::SeqCst);
            self.device = Some(device.into());
        }
        opens
    }
}

fn never_loads() -> Loader {
    Arc::new(|_: &Path, _: &[u16], _: u32, _: &AtomicBool| Err(MediaError::Cancelled))
}

fn start(device: Option<&str>, lost: bool) -> (Engine, Arc<Inputs>, Arc<Plug>) {
    let inputs = Arc::new(Inputs::default());
    let devices: Arc<dyn Devices> = inputs.clone();
    let engine = Engine::start_with_devices(
        never_loads(),
        devices,
        StreamConfig::in_memory_only(),
        |_| {},
    );
    let plug = Arc::new(Plug::default());
    plug.lost.store(lost, Ordering::SeqCst);
    plug.opens.store(true, Ordering::SeqCst);
    let source = Box::new(Source {
        device: device.map(str::to_string),
        plug: plug.clone(),
    });
    engine.set_timecode_in(Some((source, ChaseConfig::default(), ChaseMode::Follow)));
    (engine, inputs, plug)
}

fn problem(engine: &Engine) -> Option<InProblem> {
    engine
        .status()
        .timecode_in
        .and_then(|status| status.problem)
}

fn opened(engine: &Engine) -> Option<String> {
    engine.status().timecode_in.and_then(|status| status.device)
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < until, "timed out waiting: {what}");
        sleep(Duration::from_millis(10));
    }
}

fn plug_in(inputs: &Inputs, name: &str) {
    inputs.listed.lock().unwrap().push(name.into());
}

#[test]
fn a_lost_ltc_input_opens_again_once_its_name_is_back() {
    let (engine, inputs, plug) = start(Some("Mic"), true);
    wait_until("the input problem", || {
        problem(&engine) == Some(InProblem::InputDevice)
    });
    wait_until("the watch looks for it", || {
        inputs.reads.load(Ordering::SeqCst) > 0
    });
    assert_eq!(plug.reopens.load(Ordering::SeqCst), 0, "not listed yet");
    plug_in(&inputs, "Other");
    plug_in(&inputs, "Mic");
    wait_until("heard again", || problem(&engine).is_none());
    sleep(Duration::from_millis(1_500));
    assert_eq!(plug.reopens.load(Ordering::SeqCst), 1);
}

#[test]
fn an_input_back_under_another_label_is_opened_under_that_label() {
    let (engine, inputs, plug) = start(Some("USB Audio #2"), true);
    wait_until("the watch looks for it", || {
        inputs.reads.load(Ordering::SeqCst) > 0
    });
    assert_eq!(opened(&engine), None);
    // Its twin is still unplugged, so the system no longer numbers it.
    plug_in(&inputs, "USB Audio");
    wait_until("heard again", || problem(&engine).is_none());
    assert_eq!(opened(&engine).as_deref(), Some("USB Audio"));
    sleep(Duration::from_millis(1_500));
    assert_eq!(*plug.reopened_as.lock().unwrap(), ["USB Audio"]);
}

#[test]
fn an_input_that_will_not_open_is_tried_about_once_a_second() {
    let (engine, inputs, plug) = start(Some("Mic"), true);
    plug.opens.store(false, Ordering::SeqCst);
    plug_in(&inputs, "Mic");
    wait_until("a first try", || plug.reopens.load(Ordering::SeqCst) > 0);
    sleep(Duration::from_millis(3_500));
    let tries = plug.reopens.load(Ordering::SeqCst);
    assert!((2..=6).contains(&tries), "{tries} tries in 3.5 s");
    assert_eq!(problem(&engine), Some(InProblem::InputDevice));
    plug.opens.store(true, Ordering::SeqCst);
    wait_until("heard again", || problem(&engine).is_none());
}

#[test]
fn a_working_input_is_not_looked_for() {
    let (engine, inputs, plug) = start(Some("Mic"), false);
    plug_in(&inputs, "Mic");
    sleep(Duration::from_millis(2_500));
    assert_eq!(inputs.reads.load(Ordering::SeqCst), 0);
    assert_eq!(plug.reopens.load(Ordering::SeqCst), 0);
    assert_eq!(problem(&engine), None);
}

#[test]
fn a_source_with_no_device_name_is_left_alone() {
    let (engine, inputs, plug) = start(None, true);
    plug_in(&inputs, "Mic");
    sleep(Duration::from_millis(2_500));
    assert_eq!(inputs.reads.load(Ordering::SeqCst), 0);
    assert_eq!(plug.reopens.load(Ordering::SeqCst), 0);
    assert_eq!(problem(&engine), Some(InProblem::InputDevice));
}

#[test]
fn closing_timecode_in_stops_looking_for_its_device() {
    let (engine, inputs, plug) = start(Some("Mic"), true);
    wait_until("the watch looks", || {
        inputs.reads.load(Ordering::SeqCst) > 0
    });
    engine.close_timecode_in();
    sleep(Duration::from_millis(1_200));
    let reads = inputs.reads.load(Ordering::SeqCst);
    plug_in(&inputs, "Mic");
    sleep(Duration::from_millis(2_500));
    assert!(inputs.reads.load(Ordering::SeqCst) <= reads + 1);
    assert_eq!(plug.reopens.load(Ordering::SeqCst), 0);
}
