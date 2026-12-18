//! What a timing test can see of the machine holding its threads back.

use std::time::{Duration, Instant};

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
