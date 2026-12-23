//! What a timing test can see of the machine holding its threads back.

use std::io::Write;
use std::ops::Range;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Held back this long, a sender with a cue each few ms may miss one, or see too few renders to
/// learn how far ahead its device is.
pub(crate) const HELD: Duration = Duration::from_millis(2);

/// Time this thread was ready but not running, which the scheduler alone decides; Linux alone
/// reports it.
pub(crate) fn waited_to_run() -> Option<Duration> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    let nanos = stat.split_whitespace().nth(1)?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

pub(crate) fn overslept_1_ms() -> Duration {
    let asked = Instant::now();
    spin_sleep::sleep(Duration::from_millis(1));
    asked.elapsed().saturating_sub(Duration::from_millis(1))
}

/// The most a run was held back near what a test times: a sleep woken late, or a wait to run.
pub(crate) struct Stalls {
    near: Range<Duration>,
    /// From here on the sender may idle, untold, with nothing due.
    idles_from: Duration,
    /// When the sender was last seen running, and how long it had waited to run by then.
    seen: Option<(Duration, Option<Duration>)>,
    worst: Duration,
}

impl Stalls {
    pub(crate) fn new(near: Range<Duration>) -> Self {
        Stalls {
            near,
            idles_from: Duration::MAX,
            seen: None,
            worst: Duration::ZERO,
        }
    }

    pub(crate) fn worst(&self) -> Duration {
        self.worst
    }

    pub(crate) fn most(&mut self, late: Duration) {
        self.worst = self.worst.max(late);
    }

    /// The first render is told: the sender, idle until then, is to run within 3 ms.
    pub(crate) fn starts(&mut self, now: Duration) {
        self.seen = Some((now + Duration::from_millis(3), None));
    }

    /// Nothing more may be due from `at`, in ns: the last packet is up to a frame before it.
    pub(crate) fn idles_from(&mut self, at: u64) {
        let last = Duration::from_nanos(at).saturating_sub(Duration::from_millis(35));
        self.idles_from = self.idles_from.min(last);
    }

    pub(crate) fn awake(&mut self, now: Duration) {
        let queued = waited_to_run();
        if let Some((last, before)) = self.seen.replace((now, queued)) {
            if last < self.near.end && now > self.near.start {
                // Untold, all the time since: more than it was held back if it idled.
                let since = now.min(self.idles_from).saturating_sub(last);
                self.most(queued.zip(before).map_or(since, |(now, last)| now - last));
            }
        }
    }

    fn slept(&mut self, asked: Duration, woke: Duration, queued: Option<Duration>) {
        if asked < self.near.end && woke > self.near.start {
            self.most(woke.saturating_sub(asked));
        }
        self.seen = Some((woke, queued));
    }
}

/// The sender's sleep.
pub(crate) fn sleep_watched(stalls: &Mutex<Stalls>, epoch: Instant, wait: Duration) {
    let start = epoch.elapsed();
    stalls.lock().unwrap().awake(start);
    spin_sleep::sleep(wait);
    let queued = waited_to_run();
    // Read last: what holds it back from the sleep's end on is counted as late.
    let woke = epoch.elapsed();
    stalls.lock().unwrap().slept(start + wait, woke, queued);
}

/// `run`: whether it was good, what it saw, and the most the machine held it back. A bad run held
/// back less than `least` fails; not checked when none of three was good or that free.
pub(crate) fn not_held_back(least: Duration, run: impl Fn() -> (bool, String, Duration)) {
    for k in 1..=3 {
        let (good, seen, held) = run();
        if good {
            return;
        }
        assert!(held >= least, "held back {held:?} only: {seen}");
        eprintln!("run {k}: held back {held:?}: {seen}");
    }
    not_checked();
}

/// Past libtest's capture, which shows only what failing tests print.
pub(crate) fn not_checked() {
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let _ = writeln!(
        std::io::stderr(),
        "{test} not checked: the machine held every run back"
    );
}
