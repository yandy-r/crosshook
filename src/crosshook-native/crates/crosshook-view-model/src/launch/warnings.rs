//! Launch warnings (`launchPathWarnings` in `useLaunchState.ts`): the
//! non-blocking advisories a started launch returns (low disk, offline
//! readiness, trainer hash, mod coexistence), shown as a list the user
//! confirms.
//!
//! The service collects them before the spawn and returns them with the
//! started session, so they describe the launch that is already running. Each
//! launch replaces the list (Classic parity); confirming clears it, and so
//! does a profile switch or a reset. A list carrying an older launch
//! generation than the one shown never replaces it.
//!
//! Runtime-only: nothing persists.

use super::preview::Severity;
use crate::ViewModel;

/// One advisory of a started launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchWarning {
    /// User-facing message.
    pub message: String,
    /// What to do about it; may be empty.
    pub help: String,
    /// Severity (warnings are `Warning` or `Info`).
    pub severity: Severity,
    /// Machine-readable kind (`trainer_hash_mismatch`, `low_disk_space`, …).
    pub code: Option<String>,
}

/// Inputs of [`LaunchWarnings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarningsIntent {
    /// A launch of `generation` started with `warnings` (possibly none).
    Received {
        /// Launch generation ([`super::LaunchState::generation`]).
        generation: u64,
        /// The advisories, in service order.
        warnings: Vec<LaunchWarning>,
    },
    /// The user confirmed the list.
    Confirm,
    /// The profile changed or the launch was reset.
    Clear,
}

/// The warnings shown for the latest launch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchWarnings {
    generation: u64,
    warnings: Vec<LaunchWarning>,
}

impl LaunchWarnings {
    /// The advisories waiting for confirmation; empty when none.
    #[must_use]
    pub fn shown(&self) -> &[LaunchWarning] {
        &self.warnings
    }

    /// Whether a list waits for confirmation.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        !self.warnings.is_empty()
    }
}

impl ViewModel for LaunchWarnings {
    type Intent = WarningsIntent;
    type Effect = ();

    fn reduce(&mut self, intent: WarningsIntent) -> Vec<()> {
        match intent {
            WarningsIntent::Received {
                generation,
                warnings,
            } => {
                if generation >= self.generation {
                    self.generation = generation;
                    self.warnings = warnings;
                }
            }
            WarningsIntent::Confirm | WarningsIntent::Clear => self.warnings.clear(),
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Script;

    fn warning(code: &str) -> LaunchWarning {
        LaunchWarning {
            message: format!("{code} message"),
            help: "Do something.".into(),
            severity: Severity::Warning,
            code: Some(code.into()),
        }
    }

    fn received(generation: u64, codes: &[&str]) -> WarningsIntent {
        WarningsIntent::Received {
            generation,
            warnings: codes.iter().map(|c| warning(c)).collect(),
        }
    }

    #[test]
    fn a_launch_shows_its_warnings_until_confirmed() {
        Script::new(LaunchWarnings::default())
            .step(received(1, &["low_disk_space", "offline_readiness"]), [])
            .assert_state(|w| {
                assert!(w.is_pending());
                assert_eq!(w.shown().len(), 2);
                assert_eq!(w.shown()[0].code.as_deref(), Some("low_disk_space"));
            })
            .step(WarningsIntent::Confirm, [])
            .assert_state(|w| assert!(!w.is_pending()))
            .into_inner();
    }

    #[test]
    fn each_launch_replaces_the_list() {
        Script::new(LaunchWarnings::default())
            .step(received(1, &["low_disk_space"]), [])
            .step(received(2, &["trainer_hash_mismatch"]), [])
            .assert_state(|w| {
                assert_eq!(w.shown(), &[warning("trainer_hash_mismatch")]);
            })
            .step(received(3, &[]), [])
            .assert_state(|w| assert!(!w.is_pending(), "a clean launch clears the list"))
            .into_inner();
    }

    #[test]
    fn a_late_list_of_an_older_launch_is_ignored() {
        Script::new(LaunchWarnings::default())
            .step(received(4, &["mod_coexistence"]), [])
            .step(received(3, &["low_disk_space"]), [])
            .assert_state(|w| assert_eq!(w.shown(), &[warning("mod_coexistence")]))
            .into_inner();
    }

    #[test]
    fn a_profile_switch_or_reset_clears_the_list() {
        Script::new(LaunchWarnings::default())
            .step(received(1, &["low_disk_space"]), [])
            .step(WarningsIntent::Clear, [])
            .assert_state(|w| assert!(w.shown().is_empty()))
            .into_inner();
    }
}
