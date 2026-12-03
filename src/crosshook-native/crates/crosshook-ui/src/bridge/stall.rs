//! Debug-build stall detector for work on gpui's foreground thread.
//!
//! Every view-model reduce the bridge runs goes through [`time_update`]; a
//! screen wraps its own update handlers the same way. Debug builds log a
//! warning above [`WARN_BUDGET`], and this crate's tests panic above
//! [`TEST_BUDGET`] (one 60 Hz frame). Release builds skip the timing, except in a bench process
//! with the G6 stall log armed ([`super::bench::stall_log`]): then every update is timed and
//! each one above [`TEST_BUDGET`] is logged. Unarmed, that costs one cached check.

use std::time::Duration;

/// An update slower than this logs a warning (debug builds).
pub const WARN_BUDGET: Duration = Duration::from_millis(4);
/// An update slower than this fails the test that ran it.
pub const TEST_BUDGET: Duration = Duration::from_millis(16);

/// How an update's duration compares with the budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StallLevel {
    /// Within [`WARN_BUDGET`].
    Ok,
    /// Above [`WARN_BUDGET`], within [`TEST_BUDGET`].
    Warn,
    /// Above [`TEST_BUDGET`].
    Fail,
}

/// Classifies one update's duration.
pub fn classify(elapsed: Duration) -> StallLevel {
    if elapsed > TEST_BUDGET {
        StallLevel::Fail
    } else if elapsed > WARN_BUDGET {
        StallLevel::Warn
    } else {
        StallLevel::Ok
    }
}

/// Runs `update` and, in debug builds, reports it when it overran a budget.
/// `label` names the update in the warning (e.g. the view-model type). With the bench stall
/// log armed it is also timed in release builds and logged above [`TEST_BUDGET`].
pub fn time_update<R>(label: &str, update: impl FnOnce() -> R) -> R {
    if let Some(log) = super::bench::stall_log::armed() {
        // A view's update can run a view-model reduce that is timed again: only the outermost
        // scope is one UI-thread stall, so nested scopes are not logged a second time.
        let scope = Outermost::enter();
        let start = std::time::Instant::now();
        if scope.0 {
            log.inject();
        }
        let result = update();
        let elapsed = start.elapsed();
        if scope.0 {
            log.record(label, elapsed);
        }
        drop(scope);
        #[cfg(debug_assertions)]
        report(label, elapsed);
        return result;
    }
    #[cfg(debug_assertions)]
    {
        let start = std::time::Instant::now();
        let result = update();
        report(label, start.elapsed());
        result
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = label;
        update()
    }
}

thread_local! {
    /// Whether no timed update is running on this thread (the next one is the outermost).
    static OUTERMOST: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether this timed update is the outermost one; dropping it frees the slot again when it is,
/// also when the update panics.
struct Outermost(bool);

impl Outermost {
    fn enter() -> Self {
        Self(OUTERMOST.with(|free| free.replace(false)))
    }
}

impl Drop for Outermost {
    fn drop(&mut self) {
        if self.0 {
            OUTERMOST.with(|free| free.set(true));
        }
    }
}

#[cfg(debug_assertions)]
fn report(label: &str, elapsed: Duration) {
    match classify(elapsed) {
        StallLevel::Ok => {}
        StallLevel::Warn | StallLevel::Fail => {
            tracing::warn!(
                update = label,
                ?elapsed,
                "UI update overran its 4 ms budget"
            );
            #[cfg(test)]
            assert!(
                elapsed <= TEST_BUDGET,
                "UI update `{label}` took {elapsed:?}, above the {TEST_BUDGET:?} test budget"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_outermost_timed_update_is_a_stall() {
        let outer = Outermost::enter();
        assert!(outer.0);
        {
            let inner = Outermost::enter();
            assert!(!inner.0, "a reduce inside a view update is the same stall");
        }
        assert!(!Outermost::enter().0, "the outer update still runs");
        drop(outer);
        assert!(Outermost::enter().0, "the next update is outermost again");
    }

    #[test]
    fn budgets_classify_durations() {
        assert_eq!(classify(Duration::from_millis(1)), StallLevel::Ok);
        assert_eq!(classify(WARN_BUDGET), StallLevel::Ok);
        assert_eq!(classify(Duration::from_millis(5)), StallLevel::Warn);
        assert_eq!(classify(TEST_BUDGET), StallLevel::Warn);
        assert_eq!(classify(Duration::from_millis(17)), StallLevel::Fail);
    }

    #[test]
    fn a_fast_update_returns_its_value() {
        assert_eq!(time_update("fast", || 7), 7);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn an_update_above_the_test_budget_fails_the_test() {
        let overran = std::panic::catch_unwind(|| report("slow", Duration::from_millis(20)));
        assert!(overran.is_err());
        // A warning-level update logs but passes.
        report("warn", Duration::from_millis(6));
    }
}
