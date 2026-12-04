//! The Offline sub-tab's state: the readiness check, the stored trainer-hash
//! update and the launch-path warnings (`useLaunchState.ts`, the readiness
//! effect, `updateStoredTrainerHash`, `dismissTrainerHashCommunityWarning`
//! and `reset`; `OfflineTabContent.tsx` shows them).
//!
//! Classic behaviour kept on purpose: a re-check of the same profile keeps
//! its report on screen while loading (so the badge shows the report, not
//! "Computing…"), and a `Clear` does not cancel a check in flight, so its
//! result still lands.
//!
//! Deviations from Classic: a change to another profile drops every result
//! in flight (Classic's effect cleanup did that for the readiness check
//! only; the hash update had no stale guard and its busy flag was reset
//! anyway), a `Clear` drops a hash update in flight, and the hash update is
//! refused while one runs (Classic disabled the button). A re-check of the
//! same profile leaves a running hash update alone.
//!
//! The bridge echoes the `generation` of each effect in the result intent;
//! a result of another generation is ignored. Readiness checks and hash
//! updates count their generations separately.

use crate::launch::preview::Severity;
use crate::launch::warnings::LaunchWarning;
use crate::launch::LaunchMethod;
use crate::{ServiceError, ViewModel};

use super::{OfflineBadge, OfflineReport, VerifiedTrainerHash, MIN_OFFLINE_READINESS_SCORE};

/// Warning code whose rows offer **Update stored hash**
/// (`trainer_hash_mismatch`).
pub const TRAINER_HASH_MISMATCH: &str = "trainer_hash_mismatch";
/// Warning code of a failed stored-hash update
/// (`trainer_hash_verify_failed`).
pub const TRAINER_HASH_VERIFY_FAILED: &str = "trainer_hash_verify_failed";
/// Warning code of a community trainer-hash advisory, which offers
/// **Dismiss** (`trainer_hash_community_mismatch`).
pub const TRAINER_HASH_COMMUNITY_MISMATCH: &str = "trainer_hash_community_mismatch";
/// Why an uncached stored-hash update failed: the hash was computed, but with
/// the metadata database unavailable or read-only the baseline was not saved.
pub const HASH_BASELINE_NOT_SAVED: &str =
    "the metadata database is unavailable, so the new baseline was not saved";
/// Help text of a failed stored-hash update.
pub const HASH_UPDATE_FAILED_HELP: &str =
    "Check that the trainer file exists, the profile is saved, and try again.";

/// Inputs of [`OfflineTabState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfflineIntent {
    /// The shown profile, its trainer host path (`request.trainer_host_path`)
    /// or the launch method changed. A readiness check runs only for a named
    /// profile with a trainer path under a non-native method; otherwise the
    /// readiness state clears. A different profile also clears the warnings
    /// and the hash-update state.
    ProfileChanged {
        /// Profile name, as the panel shows it.
        profile_name: String,
        /// Trainer host path of the launch request; blank when there is none.
        trainer_host_path: String,
        /// Launch method.
        method: LaunchMethod,
    },
    /// Result of [`OfflineEffect::CheckReadiness`].
    Loaded {
        /// Generation of the effect.
        generation: u64,
        /// The report.
        report: OfflineReport,
    },
    /// [`OfflineEffect::CheckReadiness`] failed; the report shown so far
    /// stays.
    Failed {
        /// Generation of the effect.
        generation: u64,
        /// Sanitized error.
        error: ServiceError,
    },
    /// The user chose **Update stored hash** (ignored without a profile or
    /// while an update runs).
    UpdateStoredHash,
    /// Result of [`OfflineEffect::VerifyTrainerHash`]: the trainer-hash
    /// warnings are resolved.
    HashVerified {
        /// Generation of the effect.
        generation: u64,
        /// The verified hash (kept for the caller; Classic discards it).
        hash: VerifiedTrainerHash,
    },
    /// [`OfflineEffect::VerifyTrainerHash`] failed; a warning is appended.
    HashUpdateFailed {
        /// Generation of the effect.
        generation: u64,
        /// Sanitized error message.
        message: String,
    },
    /// The user chose **Dismiss** on the community trainer-hash warning.
    DismissCommunityWarning,
    /// A launch returned these launch-path warnings; they replace the list.
    PathWarnings(Vec<LaunchWarning>),
    /// The sessions were reset: everything but the profile clears.
    Clear,
}

/// Service calls the bridge runs for [`OfflineTabState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfflineEffect {
    /// Read the profile's offline readiness; reply with
    /// [`OfflineIntent::Loaded`] or [`OfflineIntent::Failed`].
    CheckReadiness {
        /// Generation to echo.
        generation: u64,
        /// Profile to check, as the panel names it.
        profile_name: String,
    },
    /// Re-verify and store the profile's trainer hash; reply with
    /// [`OfflineIntent::HashVerified`] or [`OfflineIntent::HashUpdateFailed`].
    VerifyTrainerHash {
        /// Generation to echo.
        generation: u64,
        /// Profile whose trainer to hash.
        profile_name: String,
    },
}

/// The Offline sub-tab of one profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfflineTabState {
    profile_name: String,
    report: Option<OfflineReport>,
    error: Option<ServiceError>,
    loading: bool,
    warnings: Vec<LaunchWarning>,
    hash_busy: bool,
    generation: u64,
    hash_generation: u64,
}

impl OfflineTabState {
    /// A tab for no profile: nothing loaded, nothing running.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            profile_name: String::new(),
            report: None,
            error: None,
            loading: false,
            warnings: Vec::new(),
            hash_busy: false,
            generation: 0,
            hash_generation: 0,
        }
    }

    /// The profile whose readiness is shown (as named to the tab).
    #[must_use]
    pub fn profile_name(&self) -> &str {
        &self.profile_name
    }

    /// The latest readiness report, if any.
    #[must_use]
    pub fn report(&self) -> Option<&OfflineReport> {
        self.report.as_ref()
    }

    /// The latest readiness error, if any.
    #[must_use]
    pub fn error(&self) -> Option<&ServiceError> {
        self.error.as_ref()
    }

    /// Whether a readiness check is running.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        self.loading
    }

    /// The launch-path warnings, in list order.
    #[must_use]
    pub fn warnings(&self) -> &[LaunchWarning] {
        &self.warnings
    }

    /// Whether a stored-hash update is running (the button shows
    /// `Updating…` and is disabled).
    #[must_use]
    pub const fn is_hash_busy(&self) -> bool {
        self.hash_busy
    }

    /// The generation of the readiness check emitted now.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// The generation of the hash update emitted now.
    #[must_use]
    pub const fn hash_generation(&self) -> u64 {
        self.hash_generation
    }

    /// Classic `offlineWarning`: a report whose score is under
    /// [`MIN_OFFLINE_READINESS_SCORE`] or that has blocking reasons.
    #[must_use]
    pub fn offline_warning(&self) -> bool {
        self.report.as_ref().is_some_and(|report| {
            report.score < MIN_OFFLINE_READINESS_SCORE || !report.blocking_reasons.is_empty()
        })
    }

    /// Whether the tab has something to show: a readiness error, an
    /// [`Self::offline_warning`] or launch-path warnings. Feeds the strip's
    /// offline auto-switch.
    #[must_use]
    pub fn concern(&self) -> bool {
        self.error.is_some() || self.offline_warning() || !self.warnings.is_empty()
    }

    /// The readiness badge: "Computing…" only while a check runs with no
    /// report on screen.
    #[must_use]
    pub fn badge(&self) -> OfflineBadge {
        let (score, state) = match &self.report {
            Some(report) => (Some(report.score), Some(report.readiness_state.as_str())),
            None => (None, None),
        };
        OfflineBadge::derive(score, state, self.loading && self.report.is_none())
    }

    /// Classic's profile effects: the `[profileId]` reset (a different
    /// profile clears everything) followed by the readiness effect.
    fn profile_changed(
        &mut self,
        profile_name: String,
        trainer_host_path: String,
        method: LaunchMethod,
    ) -> Vec<OfflineEffect> {
        self.generation += 1;
        if profile_name != self.profile_name {
            self.hash_generation += 1;
            self.hash_busy = false;
            self.profile_name = profile_name.clone();
            self.report = None;
            self.error = None;
            self.warnings.clear();
        }
        if checks_readiness(&profile_name, &trainer_host_path, method) {
            self.loading = true;
            self.error = None;
            vec![OfflineEffect::CheckReadiness {
                generation: self.generation,
                profile_name,
            }]
        } else {
            self.report = None;
            self.error = None;
            self.loading = false;
            Vec::new()
        }
    }
}

/// Classic's readiness effect guard: a named profile, a trainer host path,
/// and a method that has a trainer step.
fn checks_readiness(profile_name: &str, trainer_host_path: &str, method: LaunchMethod) -> bool {
    !profile_name.trim().is_empty()
        && !trainer_host_path.trim().is_empty()
        && method != LaunchMethod::Native
}

impl ViewModel for OfflineTabState {
    type Intent = OfflineIntent;
    type Effect = OfflineEffect;

    fn reduce(&mut self, intent: OfflineIntent) -> Vec<OfflineEffect> {
        match intent {
            OfflineIntent::ProfileChanged {
                profile_name,
                trainer_host_path,
                method,
            } => return self.profile_changed(profile_name, trainer_host_path, method),
            OfflineIntent::Loaded { generation, report } => {
                if generation == self.generation {
                    self.report = Some(report);
                    self.loading = false;
                    self.error = None;
                }
            }
            OfflineIntent::Failed { generation, error } => {
                if generation == self.generation {
                    self.error = Some(error);
                    self.loading = false;
                }
            }
            OfflineIntent::UpdateStoredHash => {
                if self.profile_name.trim().is_empty() || self.hash_busy {
                    return Vec::new();
                }
                self.hash_busy = true;
                return vec![OfflineEffect::VerifyTrainerHash {
                    generation: self.hash_generation,
                    profile_name: self.profile_name.clone(),
                }];
            }
            OfflineIntent::HashVerified { generation, hash } if hash.uncached => {
                // Nothing was stored: keep the mismatch and say why.
                return self.reduce(OfflineIntent::HashUpdateFailed {
                    generation,
                    message: HASH_BASELINE_NOT_SAVED.to_owned(),
                });
            }
            OfflineIntent::HashVerified { generation, .. } => {
                if generation == self.hash_generation {
                    self.warnings.retain(|warning| {
                        !matches!(
                            warning.code.as_deref(),
                            Some(TRAINER_HASH_MISMATCH | TRAINER_HASH_VERIFY_FAILED)
                        )
                    });
                    self.hash_busy = false;
                }
            }
            OfflineIntent::HashUpdateFailed {
                generation,
                message,
            } => {
                if generation == self.hash_generation {
                    // Classic replaces an earlier failure instead of stacking.
                    self.warnings.retain(|warning| {
                        warning.code.as_deref() != Some(TRAINER_HASH_VERIFY_FAILED)
                    });
                    self.warnings.push(LaunchWarning {
                        message: format!("Could not update stored trainer hash: {message}"),
                        help: HASH_UPDATE_FAILED_HELP.to_owned(),
                        severity: Severity::Warning,
                        code: Some(TRAINER_HASH_VERIFY_FAILED.to_owned()),
                    });
                    self.hash_busy = false;
                }
            }
            OfflineIntent::DismissCommunityWarning => self
                .warnings
                .retain(|warning| warning.code.as_deref() != Some(TRAINER_HASH_COMMUNITY_MISMATCH)),
            OfflineIntent::PathWarnings(warnings) => self.warnings = warnings,
            OfflineIntent::Clear => {
                self.report = None;
                self.error = None;
                self.loading = false;
                self.warnings.clear();
                // A hash update in flight is dropped; a readiness check still lands.
                self.hash_generation += 1;
                self.hash_busy = false;
            }
        }
        Vec::new()
    }
}
