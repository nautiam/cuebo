//! The device watch on a made-up host: devices come and go, and the lists it reads are counted.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cuebo_engine::device_watch::{DeviceNames, DeviceWatch, Found, Kind, Wanted};

const EVERY: Duration = Duration::from_millis(20);

#[derive(Default)]
struct Host {
    outputs: Mutex<Vec<(String, Option<String>)>>,
    inputs: Mutex<Vec<(String, Option<String>)>>,
    output_reads: AtomicUsize,
    input_reads: AtomicUsize,
}

impl Host {
    fn plug(&self, name: &str, id: Option<&str>) {
        let device = (name.to_string(), id.map(str::to_string));
        self.outputs.lock().unwrap().push(device);
    }

    fn reads(&self) -> usize {
        self.output_reads.load(Ordering::SeqCst) + self.input_reads.load(Ordering::SeqCst)
    }
}

impl DeviceNames for Host {
    fn outputs(&self) -> Vec<(String, Option<String>)> {
        self.output_reads.fetch_add(1, Ordering::SeqCst);
        self.outputs.lock().unwrap().clone()
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        self.input_reads.fetch_add(1, Ordering::SeqCst);
        self.inputs.lock().unwrap().clone()
    }
}

fn start(host: &Arc<Host>) -> (DeviceWatch, Receiver<Found>) {
    let (send, found) = channel();
    let names: Arc<dyn DeviceNames> = host.clone();
    let watch = DeviceWatch::start(names, EVERY, move |item| {
        let _ = send.send(item);
    })
    .unwrap();
    (watch, found)
}

fn outputs(names: &[&str]) -> Wanted {
    Wanted {
        outputs: names.iter().map(|name| name.to_string()).collect(),
        ..Wanted::default()
    }
}

fn output(wanted: &str, device: &str) -> Found {
    Found {
        kind: Kind::Output,
        wanted: wanted.into(),
        device: device.into(),
    }
}

fn wait_reads(host: &Host, at_least: usize) {
    let until = Instant::now() + Duration::from_secs(5);
    while host.reads() < at_least {
        assert!(Instant::now() < until, "only {} reads", host.reads());
        sleep(EVERY);
    }
}

fn settled_reads(host: &Host) -> usize {
    let mut last = host.reads();
    loop {
        sleep(EVERY * 3);
        let now = host.reads();
        if now == last {
            return now;
        }
        last = now;
    }
}

#[test]
fn nothing_missing_reads_no_list() {
    let host = Arc::new(Host::default());
    let (_watch, found) = start(&host);
    sleep(EVERY * 10);
    assert_eq!(host.reads(), 0);
    assert!(found.try_recv().is_err());
}

#[test]
fn a_device_plugged_back_is_told_once_then_no_longer_looked_for() {
    let host = Arc::new(Host::default());
    host.plug("Other", None);
    let (watch, found) = start(&host);
    watch.want(outputs(&["USB Audio"]));
    wait_reads(&host, 2);
    assert_eq!(host.input_reads.load(Ordering::SeqCst), 0);
    assert!(found.try_recv().is_err());

    host.plug("USB Audio", None);
    let back = found.recv_timeout(EVERY * 20).expect("never found");
    assert_eq!(back, output("USB Audio", "USB Audio"));
    let reads = settled_reads(&host);
    sleep(EVERY * 5);
    assert_eq!(host.reads(), reads, "still looking");
    assert!(found.try_recv().is_err());

    // It would not open: wanted again, it is found again.
    watch.want(outputs(&["USB Audio"]));
    assert_eq!(
        found.recv_timeout(EVERY * 20).expect("never found again"),
        output("USB Audio", "USB Audio")
    );
}

#[test]
fn looking_stops_when_nothing_is_wanted() {
    let host = Arc::new(Host::default());
    let (watch, _found) = start(&host);
    watch.want(outputs(&["USB Audio"]));
    wait_reads(&host, 1);
    watch.want(Wanted::default());
    let reads = settled_reads(&host);
    sleep(EVERY * 5);
    assert_eq!(host.reads(), reads);
}

#[test]
fn the_first_look_waits_a_period_and_wanting_more_keeps_its_time() {
    let host = Arc::new(Host::default());
    let every = Duration::from_millis(300);
    let (send, found) = channel();
    let names: Arc<dyn DeviceNames> = host.clone();
    let watch = DeviceWatch::start(names, every, move |item| {
        let _ = send.send(item);
    })
    .unwrap();
    host.plug("A", None);
    host.plug("B", None);
    let asked = Instant::now();
    watch.want(outputs(&["A"]));
    sleep(every / 2);
    watch.want(outputs(&["A", "B"]));
    let first = found.recv_timeout(every * 4).unwrap();
    let after = asked.elapsed();
    assert!(after >= every && after < every * 3, "{after:?}");
    let second = found.recv_timeout(every).unwrap();
    assert_eq!([first, second], [output("A", "A"), output("B", "B")]);
}

#[test]
fn a_changed_suffix_is_found_and_twins_are_not() {
    let host = Arc::new(Host::default());
    host.plug("USB Audio", Some("id3"));
    let (watch, found) = start(&host);
    watch.want(outputs(&["USB Audio (id1)"]));
    assert_eq!(
        found.recv_timeout(EVERY * 20).unwrap(),
        output("USB Audio (id1)", "USB Audio")
    );

    host.plug("USB Audio", Some("id4"));
    watch.want(outputs(&["USB Audio (id1)"]));
    sleep(EVERY * 6);
    assert!(found.try_recv().is_err(), "took one of two alike");
}

#[test]
fn input_devices_are_looked_for_on_their_own_list() {
    let host = Arc::new(Host::default());
    host.inputs
        .lock()
        .unwrap()
        .push(("LTC In".to_string(), None));
    let (watch, found) = start(&host);
    watch.want(Wanted {
        inputs: vec!["LTC In".into()],
        ..Wanted::default()
    });
    assert_eq!(
        found.recv_timeout(EVERY * 20).unwrap(),
        Found {
            kind: Kind::Input,
            wanted: "LTC In".into(),
            device: "LTC In".into(),
        }
    );
    assert_eq!(host.output_reads.load(Ordering::SeqCst), 0);
}

#[test]
fn drop_stops_the_thread_at_once() {
    let host = Arc::new(Host::default());
    let names: Arc<dyn DeviceNames> = host.clone();
    let watch = DeviceWatch::start(names, Duration::from_secs(10), |_| {}).unwrap();
    watch.want(outputs(&["USB Audio"]));
    sleep(EVERY);
    let asked = Instant::now();
    drop(watch);
    assert!(asked.elapsed() < Duration::from_millis(500));
    assert_eq!(host.reads(), 0);
    // The thread held the host; with it gone only this one is left.
    assert_eq!(Arc::strong_count(&host), 1);

    let names: Arc<dyn DeviceNames> = host.clone();
    let idle = DeviceWatch::start(names, EVERY, |_| {}).unwrap();
    let asked = Instant::now();
    drop(idle);
    assert!(asked.elapsed() < Duration::from_millis(500));
    assert_eq!(Arc::strong_count(&host), 1);
}

#[test]
fn a_device_just_told_is_not_given_to_its_twin_before_it_is_opened() {
    let host = Arc::new(Host::default());
    // Slot 1's twin is back, bare now that it is alone; slot 2's is still out.
    host.plug("X", Some("id1"));
    let (watch, found) = start(&host);
    watch.want(outputs(&["X (id1)", "X (id2)"]));
    assert_eq!(
        found.recv_timeout(EVERY * 20).unwrap(),
        output("X (id1)", "X")
    );
    let reads = host.reads();
    wait_reads(&host, reads + 3);
    assert!(found.try_recv().is_err(), "given to the other slot");
}
