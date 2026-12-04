//! Health data as the dashboard reads it: enriched reports, batch summaries and
//! cached snapshots, mirrored from `crosshook-app` without its dependencies.

use std::sync::Arc;

/// Profile name the batch uses for a profile it could not identify. Classic hides it
/// from the table and the counts but reports it with an alert.
pub const UNKNOWN_PROFILE: &str = "<unknown>";

/// Overall health of one profile.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Status {
    /// Every check passed.
    #[default]
    Healthy,
    /// Something drifted (a warning) but the profile may still launch.
    Stale,
    /// A required path or setting is missing.
    Broken,
}

impl Status {
    /// Classic `STATUS_RANK`: broken 2, stale 1, healthy 0.
    pub fn rank(self) -> u8 {
        match self {
            Self::Healthy => 0,
            Self::Stale => 1,
            Self::Broken => 2,
        }
    }

    /// Parses the snake_case wire value; anything else is `None`.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "healthy" => Some(Self::Healthy),
            "stale" => Some(Self::Stale),
            "broken" => Some(Self::Broken),
            _ => None,
        }
    }

    /// The badge label ("Healthy", "Stale", "Broken").
    pub fn label(self) -> &'static str {
        match self {
            Self::Healthy => "Healthy",
            Self::Stale => "Stale",
            Self::Broken => "Broken",
        }
    }

    /// The badge glyph Classic draws before the label.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Healthy => "✓",
            Self::Stale => "⚠",
            Self::Broken => "✕",
        }
    }
}

/// How serious one issue is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Severity {
    /// Blocks a launch.
    #[default]
    Error,
    /// Worth fixing; may still launch.
    Warning,
    /// Informational only.
    Info,
}

/// One validation finding.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Issue {
    /// Dotted profile field, e.g. `game.executable_path`.
    pub field: String,
    /// Display path (home shortened to `~`), may be empty.
    pub path: String,
    /// What is wrong.
    pub message: String,
    /// How to fix it, may be empty.
    pub remediation: String,
    /// How serious it is.
    pub severity: Severity,
}

/// Launch history and version data that enrich one report. `None` on the
/// report when the metadata store is unavailable.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Metadata {
    /// Timestamp of the last successful launch.
    pub last_success: Option<String>,
    /// Failed launches in the last 30 days.
    pub failure_count_30d: i64,
    /// Exported launcher drift (`aligned`, `missing`, `moved`, `stale`, `unknown`).
    pub launcher_drift_state: Option<String>,
    /// The profile came from a community import.
    pub is_community_import: bool,
    /// The user marked the profile as a favorite.
    pub is_favorite: bool,
    /// Version correlation (`matched`, `game_updated`, …).
    pub version_status: Option<String>,
}

/// Compact offline readiness that travels with a report.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OfflineBrief {
    /// Readiness score, 0 to 100.
    pub score: u8,
    /// Readiness state label (e.g. `ready`, `unconfigured`).
    pub readiness_state: String,
    /// Trainer type the score was computed for.
    pub trainer_type: String,
    /// Reasons that cap or block offline readiness.
    pub blocking_reasons: Vec<String>,
    /// When the readiness was checked.
    pub checked_at: String,
    /// The trainer hash was checked without a usable cache.
    pub uncached: bool,
}

/// One profile's enriched health report.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    /// Profile name.
    pub name: String,
    /// Overall status.
    pub status: Status,
    /// Launch method (`steam_applaunch`, `proton_run`, `native`).
    pub launch_method: String,
    /// Validation findings.
    pub issues: Vec<Issue>,
    /// When the report was produced.
    pub checked_at: String,
    /// Launch history, when the metadata store is available.
    pub metadata: Option<Metadata>,
    /// Cached offline readiness, when one is stored.
    pub offline: Option<OfflineBrief>,
}

impl Report {
    /// Whether the user marked the profile as a favorite.
    pub fn is_favorite(&self) -> bool {
        self.metadata.as_ref().is_some_and(|m| m.is_favorite)
    }
}

/// A batch validation result.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Summary {
    /// Every report, in batch order (the sentinel included). Shared, so the table
    /// holds rows without copying them.
    pub profiles: Arc<Vec<Arc<Report>>>,
    /// Healthy profiles.
    pub healthy: usize,
    /// Stale profiles.
    pub stale: usize,
    /// Broken profiles.
    pub broken: usize,
    /// Profiles validated.
    pub total: usize,
    /// When the batch ran.
    pub validated_at: String,
}

impl Summary {
    /// Recounts the statuses (Classic `countProfileStatuses`), keeping `validated_at`.
    pub fn recount(&mut self) {
        let (mut healthy, mut stale, mut broken) = (0, 0, 0);
        for report in self.profiles.iter() {
            match report.status {
                Status::Healthy => healthy += 1,
                Status::Stale => stale += 1,
                Status::Broken => broken += 1,
            }
        }
        self.healthy = healthy;
        self.stale = stale;
        self.broken = broken;
        self.total = self.profiles.len();
    }
}

/// One row of the last batch validation, kept in the metadata store so the page can
/// paint before a fresh scan finishes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CachedSnapshot {
    /// Profile name.
    pub profile_name: String,
    /// Status recorded then.
    pub status: Status,
    /// Issues found then.
    pub issue_count: i64,
    /// When that scan ran.
    pub checked_at: String,
}

/// Where the startup version-correlation scan is, as the startup report holds it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupVersionScan {
    /// Not started yet.
    Pending,
    /// Comparing manifests and trainer hashes.
    Running,
    /// Finished.
    Complete {
        /// Profiles compared.
        scanned: u32,
        /// Profiles whose game or trainer changed since their snapshot.
        mismatches: u32,
    },
    /// Failed.
    Unavailable,
    /// Skipped (cancelled at shutdown, or a fixture): nothing to report.
    Skipped,
}

impl StartupVersionScan {
    /// The dashboard's status line; `None` shows nothing (a skipped scan).
    pub fn caption(self) -> Option<String> {
        Some(match self {
            Self::Pending | Self::Running => "Startup version scan running…".to_owned(),
            Self::Complete { scanned, mismatches: 0 } => {
                format!("Startup version scan: {scanned} checked, no version changes.")
            }
            Self::Complete { scanned, mismatches } => format!(
                "Startup version scan: {scanned} checked, {mismatches} with a game or trainer change."
            ),
            Self::Unavailable => "Startup version scan did not finish.".to_owned(),
            Self::Skipped => return None,
        })
    }
}

/// Where the startup health batch is, as the startup report holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartupHealth {
    /// Not started or still running: wait for its finished event.
    Pending,
    /// Finished with this summary.
    Complete(Summary),
    /// Failed or skipped: the page runs its own scan.
    Unavailable,
}
