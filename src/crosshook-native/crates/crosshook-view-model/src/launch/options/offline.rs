//! The Offline sub-tab's data and view state: an offline readiness report as
//! the tab shows it, the readiness badge, the verified trainer hash, and the
//! tab's state machine ([`OfflineTabState`]).
//!
//! Parity oracle: React `OfflineStatusBadge.tsx` (`badgeStyle`),
//! `OfflineTabContent.tsx`, `OfflineReadinessPanel.tsx` and `useLaunchState.ts`
//! (the readiness effect, the stored-hash update and the launch-path
//! warnings), over the `check_offline_readiness` and `verify_trainer_hash`
//! results. Runtime-only: nothing persists.

mod tab;

#[cfg(all(test, feature = "app"))]
mod app_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod warnings_tests;

pub use crate::health::offline::UNCACHED_NOTE;
pub use tab::{
    OfflineEffect, OfflineIntent, OfflineTabState, HASH_BASELINE_NOT_SAVED,
    HASH_UPDATE_FAILED_HELP, TRAINER_HASH_COMMUNITY_MISMATCH, TRAINER_HASH_MISMATCH,
    TRAINER_HASH_VERIFY_FAILED,
};

/// Readiness score under which a profile is flagged
/// (`MIN_OFFLINE_READINESS_SCORE`; Classic `constants/offline.ts`).
///
/// Mirrors `crosshook_core::offline::readiness::MIN_OFFLINE_READINESS_SCORE`;
/// a test under the `app` feature checks both are equal.
pub const MIN_OFFLINE_READINESS_SCORE: u8 = 60;

/// Severity of one readiness check (`HealthIssue.severity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(serde::Deserialize), serde(rename_all = "lowercase"))]
pub enum OfflineSeverity {
    /// Fails the check.
    Error,
    /// Lowers the score.
    Warning,
    /// Informational.
    Info,
}

impl OfflineSeverity {
    /// The label shown next to the check's mark (`Error`, `Warning`, `Info`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Warning => "Warning",
            Self::Info => "Info",
        }
    }
}

/// One readiness check (`HealthIssue`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineCheck {
    /// The profile field the check ran against.
    pub field: String,
    /// The path the check looked at, when one applies.
    pub path: Option<String>,
    /// What the check found.
    pub message: String,
    /// How much the finding matters.
    pub severity: OfflineSeverity,
    /// What to do about it; may be absent.
    pub remediation: Option<String>,
}

/// An offline readiness report (`OfflineReadinessReport`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineReport {
    /// The profile the report describes.
    pub profile_name: String,
    /// Readiness score, 0 to 100.
    pub score: u8,
    /// Machine-readable state (`ready`, `blocked_missing_trainer`, …).
    pub readiness_state: String,
    /// The trainer type the score assumes.
    pub trainer_type: String,
    /// Every check, in service order.
    pub checks: Vec<OfflineCheck>,
    /// Reasons a trainer launch is blocked.
    pub blocking_reasons: Vec<String>,
    /// When the check ran, as the service formats it.
    pub checked_at: String,
    /// Computed without the metadata database: the trainer hash was not
    /// cached.
    pub uncached: bool,
}

/// A verified trainer hash (`HashVerifyResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedTrainerHash {
    /// The SHA-256 of the trainer file.
    pub hash: String,
    /// Whether the hash came from the cache instead of the file.
    pub from_cache: bool,
    /// Size of the trainer file in bytes.
    pub file_size: u64,
    /// No hash cache was available: the hash was not stored as a baseline.
    pub uncached: bool,
}

/// Which readiness state the badge shows (Classic `classSuffix`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfflineBadgeKind {
    /// A check is running and no report is shown yet.
    Computing,
    /// No score, or the profile is `unconfigured`.
    Unknown,
    /// Score of 80 or more.
    Ready,
    /// Score from 50 to 79.
    Partial,
    /// Score under 50.
    NotReady,
}

/// The readiness badge (`badgeStyle`), derived from the report's score and
/// state and whether a check is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineBadge {
    kind: OfflineBadgeKind,
    score: Option<u8>,
    /// The state the badge was derived from, when non-empty; only the
    /// `Unknown` text names it.
    readiness_state: Option<String>,
}

impl OfflineBadge {
    /// Classic `badgeStyle`: a running check wins, then no score or the
    /// `unconfigured` state, then 80, then 50. While computing, no score is
    /// shown.
    #[must_use]
    pub fn derive(score: Option<u8>, readiness_state: Option<&str>, loading: bool) -> Self {
        let state = readiness_state.unwrap_or("");
        let kind = if loading {
            OfflineBadgeKind::Computing
        } else if score.is_none() || state == "unconfigured" {
            OfflineBadgeKind::Unknown
        } else if score.is_some_and(|score| score >= 80) {
            OfflineBadgeKind::Ready
        } else if score.is_some_and(|score| score >= 50) {
            OfflineBadgeKind::Partial
        } else {
            OfflineBadgeKind::NotReady
        };
        Self {
            kind,
            score: (!loading).then_some(score).flatten(),
            readiness_state: (!state.is_empty()).then(|| state.to_owned()),
        }
    }

    /// Which readiness state the badge shows.
    #[must_use]
    pub const fn kind(&self) -> OfflineBadgeKind {
        self.kind
    }

    /// The score shown next to the label; `None` while computing or unknown
    /// without a score (the `unconfigured` state still shows its score).
    #[must_use]
    pub const fn score(&self) -> Option<u8> {
        self.score
    }

    /// The badge label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self.kind {
            OfflineBadgeKind::Computing => "Computing…",
            OfflineBadgeKind::Unknown => "Unknown",
            OfflineBadgeKind::Ready => "Offline Ready",
            OfflineBadgeKind::Partial => "Partial",
            OfflineBadgeKind::NotReady => "Not Ready",
        }
    }

    /// The badge label in dense tables.
    #[must_use]
    pub const fn compact_label(&self) -> &'static str {
        match self.kind {
            OfflineBadgeKind::Computing => "…",
            OfflineBadgeKind::Unknown => "?",
            OfflineBadgeKind::Ready => "Ready",
            OfflineBadgeKind::Partial => "Partial",
            OfflineBadgeKind::NotReady => "Low",
        }
    }

    /// The accessible label (Classic `aria`, also the badge's tooltip).
    #[must_use]
    pub fn a11y_label(&self) -> String {
        let score = self.score.unwrap_or_default();
        match self.kind {
            OfflineBadgeKind::Computing => "Offline readiness: computing".to_owned(),
            OfflineBadgeKind::Unknown => match &self.readiness_state {
                Some(state) => format!("Offline readiness: unknown, state {state}"),
                None => "Offline readiness: unknown".to_owned(),
            },
            OfflineBadgeKind::Ready => format!("Offline readiness: ready, score {score} of 100"),
            OfflineBadgeKind::Partial => {
                format!("Offline readiness: partial, score {score} of 100")
            }
            OfflineBadgeKind::NotReady => {
                format!("Offline readiness: not ready, score {score} of 100")
            }
        }
    }
}

/// The report's `readiness_state` for display: underscores become spaces
/// (`blocked_missing_trainer` → `blocked missing trainer`).
#[must_use]
pub fn readiness_state_text(state: &str) -> String {
    state.replace('_', " ")
}
