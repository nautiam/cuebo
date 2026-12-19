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

/// For a thread woken every `period`; `numer / denom` nanoseconds make one absolute unit.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn time_constraint(_period: Duration, _numer: u32, _denom: u32) -> TimeConstraint {
    TimeConstraint {
        period: 0,
        computation: 0,
        constraint: 0,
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
