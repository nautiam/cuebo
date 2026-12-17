//! The device watch on a made-up host: devices come and go, and the lists it reads are counted.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    default: Mutex<Option<String>>,
    output_reads: AtomicUsize,
    input_reads: AtomicUsize,
    default_reads: AtomicUsize,
    /// While set, a look that lists the outputs waits, with the list as it was when it asked.
    hold: AtomicBool,
    held: AtomicUsize,
}

impl Host {
    fn plug(&self, name: &str, id: Option<&str>) {
        let device = (name.to_string(), id.map(str::to_string));
        self.outputs.lock().unwrap().push(device);
    }

    fn reads(&self) -> usize {
        self.output_reads.load(Ordering::SeqCst)
            + self.input_reads.load(Ordering::SeqCst)
            + self.default_reads.load(Ordering::SeqCst)
    }
}

impl DeviceNames for Host {
    fn outputs(&self) -> Vec<(String, Option<String>)> {
        self.output_reads.fetch_add(1, Ordering::SeqCst);
        let listed = self.outputs.lock().unwrap().clone();
        if self.hold.load(Ordering::SeqCst) {
            self.held.fetch_add(1, Ordering::SeqCst);
            while self.hold.load(Ordering::SeqCst) {
                sleep(Duration::from_millis(1));
            }
        }
        listed
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        self.input_reads.fetch_add(1, Ordering::SeqCst);
        self.inputs.lock().unwrap().clone()
    }

    fn default_output(&self) -> Option<String> {
        self.default_reads.fetch_add(1, Ordering::SeqCst);
        self.default.lock().unwrap().clone()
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

fn system_default() -> Wanted {
    Wanted {
        default_output: true,
        ..Wanted::default()
    }
}

fn default_found() -> Found {
    Found {
        kind: Kind::DefaultOutput,
        wanted: String::new(),
        device: String::new(),
    }
}

#[test]
fn system_default_is_told_once_when_the_system_has_a_default_again() {
    let host = Arc::new(Host::default());
    let (watch, found) = start(&host);
    watch.want(system_default());
    wait_reads(&host, 4);
    assert!(found.try_recv().is_err(), "no device yet");

    // Asked, not seen in the list: the list does not change.
    *host.default.lock().unwrap() = Some("Speakers".into());
    assert_eq!(
        found.recv_timeout(EVERY * 20).expect("never told"),
        default_found()
    );
    let reads = settled_reads(&host);
    sleep(EVERY * 5);
    assert_eq!(host.reads(), reads, "still looking");
    assert!(found.try_recv().is_err());

    // It would not open: wanted again, it is told again.
    watch.want(system_default());
    assert_eq!(
        found.recv_timeout(EVERY * 20).expect("not told again"),
        default_found()
    );
}

/// ALSA always has a "default" device: only a change of the list says one was plugged in.
#[test]
fn with_no_default_to_ask_a_changed_list_is_told() {
    let host = Arc::new(Host::default());
    host.plug("default", None);
    let (watch, found) = start(&host);
    watch.want(system_default());
    wait_reads(&host, 6);
    assert!(found.try_recv().is_err(), "told with nothing new");

    host.plug("USB Audio", None);
    assert_eq!(
        found.recv_timeout(EVERY * 20).expect("never told"),
        default_found()
    );

    // Wanted again after a failed open: the first look only learns the list.
    watch.want(system_default());
    let reads = host.reads();
    wait_reads(&host, reads + 6);
    assert!(found.try_recv().is_err(), "told for the same list");
}

#[test]
fn names_and_system_default_share_one_look_at_the_outputs() {
    let host = Arc::new(Host::default());
    let (watch, found) = start(&host);
    watch.want(Wanted {
        outputs: vec!["USB Audio".into()],
        default_output: true,
        ..Wanted::default()
    });
    wait_reads(&host, 6);
    let outputs = host.output_reads.load(Ordering::SeqCst);
    let defaults = host.default_reads.load(Ordering::SeqCst);
    assert!(
        outputs.abs_diff(defaults) <= 1,
        "{outputs} lists for {defaults} looks"
    );

    host.plug("USB Audio", None);
    // Told for its name; the default is told too, as the list changed.
    let mut told = vec![
        found.recv_timeout(EVERY * 50).unwrap(),
        found.recv_timeout(EVERY * 50).unwrap(),
    ];
    told.sort_by_key(|item| item.kind == Kind::DefaultOutput);
    assert_eq!(told, [output("USB Audio", "USB Audio"), default_found()]);
}

#[test]
fn a_list_seen_before_system_default_went_missing_again_is_no_news() {
    let host = Arc::new(Host::default());
    host.plug("USB Audio", None);
    let (watch, found) = start(&host);
    watch.want(system_default());
    wait_reads(&host, 4);
    // Opened by other means: no longer missing, then unplugged and missing again.
    watch.want(Wanted::default());
    host.outputs.lock().unwrap().clear();
    watch.want(system_default());
    let reads = host.reads();
    wait_reads(&host, reads + 6);
    assert!(found.try_recv().is_err(), "told for a device that went");
}

#[test]
fn a_look_under_way_does_not_bring_back_a_list_from_before_wanting_afresh() {
    let host = Arc::new(Host::default());
    host.plug("USB Audio", None);
    let (watch, found) = start(&host);
    watch.want(system_default());
    wait_reads(&host, 4);
    host.hold.store(true, Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(5);
    while host.held.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < until, "no look");
        sleep(Duration::from_millis(1));
    }
    // The look has the list with the device; meanwhile it goes and is missing afresh.
    watch.want(Wanted::default());
    host.outputs.lock().unwrap().clear();
    watch.want(system_default());
    host.hold.store(false, Ordering::SeqCst);
    let reads = host.reads();
    wait_reads(&host, reads + 6);
    assert!(found.try_recv().is_err(), "told for a device that went");
}
