//! The Offline sub-tab's data: an offline readiness report as the tab shows
//! it, and a verified trainer hash.
//!
//! Parity oracle: React `OfflineTabContent.tsx`, `OfflineReadinessPanel.tsx`
//! and `OfflineStatusBadge.tsx`, over the `check_offline_readiness` and
//! `verify_trainer_hash` results. Runtime-only: nothing persists.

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
}
