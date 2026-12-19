//! Priority for a thread that stands in for a device's realtime callback.

use std::time::Duration;

/// A Mach time-constraint policy, in the absolute units of the Mach clock.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TimeConstraint {
    pub period: u32,
    pub computation: u32,
    pub constraint: u32,
}

/// xnu runs a realtime thread for at most this long before it may preempt it.
#[cfg(any(target_os = "macos", test))]
const MAX_COMPUTATION: Duration = Duration::from_millis(50);

/// For a thread woken every `period`; `numer / denom` nanoseconds make one absolute unit.
/// Half the period to compute in, as macOS 12 and later raise a smaller one to that anyway.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn time_constraint(period: Duration, numer: u32, denom: u32) -> TimeConstraint {
    let units = |span: Duration| {
        let units = span.as_nanos() * u128::from(denom) / u128::from(numer.max(1));
        u32::try_from(units).unwrap_or(u32::MAX)
    };
    TimeConstraint {
        period: units(period),
        computation: units((period / 2).min(MAX_COMPUTATION)),
        constraint: units(period),
    }
}

/// As high as the system lets this thread go, woken every `period`; the error says why, if
/// the system refuses.
pub(crate) fn raise_current_thread(period: Duration) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mach::raise(period)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = period;
        thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Max)
            .map_err(|why| why.to_string())
    }
}

#[cfg(target_os = "macos")]
mod mach {
    use std::time::Duration;

    use super::time_constraint;

    // libc points to mach2 for these, which would be one more dependency for two calls.
    #[allow(deprecated)]
    fn timebase() -> Result<(u32, u32), String> {
        let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: `info` is a live struct on this stack, of the type the call fills in.
        let told = unsafe { libc::mach_timebase_info(&mut info) };
        if told != libc::KERN_SUCCESS || info.numer == 0 || info.denom == 0 {
            return Err(format!("mach_timebase_info returned {told}"));
        }
        Ok((info.numer, info.denom))
    }

    pub(super) fn raise(period: Duration) -> Result<(), String> {
        let (numer, denom) = timebase()?;
        let wanted = time_constraint(period, numer, denom);
        let mut policy = libc::thread_time_constraint_policy {
            period: wanted.period,
            computation: wanted.computation,
            constraint: wanted.constraint,
            preemptible: 1,
        };
        // SAFETY: the calling thread's own handle; this port takes no reference, so none leaks.
        let thread = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        let flavor = libc::THREAD_TIME_CONSTRAINT_POLICY as libc::thread_policy_flavor_t;
        let info = (&mut policy as *mut libc::thread_time_constraint_policy).cast();
        // SAFETY: `info` points to the policy struct on this stack, and the count is its size in
        // integers, as the flavor asks.
        let set = unsafe {
            libc::thread_policy_set(
                thread,
                flavor,
                info,
                libc::THREAD_TIME_CONSTRAINT_POLICY_COUNT,
            )
        };
        if set == libc::KERN_SUCCESS {
            Ok(())
        } else {
            Err(format!("thread_policy_set returned {set}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(5);

    #[test]
    fn on_intel_an_absolute_unit_is_a_nanosecond() {
        assert_eq!(
            time_constraint(TICK, 1, 1),
            TimeConstraint {
                period: 5_000_000,
                computation: 2_500_000,
                constraint: 5_000_000,
            }
        );
    }

    #[test]
    fn on_apple_silicon_an_absolute_unit_is_125_thirds_of_a_nanosecond() {
        assert_eq!(
            time_constraint(TICK, 125, 3),
            TimeConstraint {
                period: 120_000,
                computation: 60_000,
                constraint: 120_000,
            }
        );
    }

    #[test]
    fn the_computation_stays_within_the_realtime_quantum() {
        let long = time_constraint(Duration::from_millis(500), 1, 1);
        assert_eq!(
            (long.period, long.computation, long.constraint),
            (500_000_000, 50_000_000, 500_000_000)
        );
    }

    #[test]
    fn a_period_past_the_units_saturates() {
        let huge = time_constraint(Duration::from_secs(10), 1, 1);
        assert_eq!((huge.period, huge.constraint), (u32::MAX, u32::MAX));
        assert_eq!(huge.computation, 50_000_000);
    }
}
