//! Offline readiness on the Health dashboard, ported from Classic
//! `useOfflineReadiness.ts`, `OfflineStatusBadge.tsx` and the dashboard's
//! `mergeOfflineReadinessForRow`.

use std::collections::HashMap;

use super::model::{Issue, Report};

/// Field prefix of the offline checks a health report carries (Classic strips it).
const CHECK_PREFIX: &str = "offline_readiness.";

/// Shown with a report or hash computed without the metadata database.
/// Classic mirrors it as `OFFLINE_UNCACHED_NOTE` in `OfflineReadinessPanel.tsx`.
pub const UNCACHED_NOTE: &str =
    "Trainer hash not cached: the metadata database is unavailable, so no baseline was stored.";

/// How a [`HashCheck`] result describes the stored baseline.
pub fn hash_baseline_text(check: &HashCheck) -> &'static str {
    if check.uncached {
        "not stored (metadata database unavailable)"
    } else if check.from_cache {
        "unchanged since the last check"
    } else {
        "recorded now"
    }
}

/// One profile's offline readiness.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OfflineReport {
    /// Profile name.
    pub profile_name: String,
    /// Readiness score, 0 to 100.
    pub score: u8,
    /// Readiness state (`ready`, `unconfigured`, …).
    pub readiness_state: String,
    /// Trainer type id the score was computed for.
    pub trainer_type: String,
    /// What caps or blocks offline use.
    pub blocking_reasons: Vec<String>,
    /// The individual checks.
    pub checks: Vec<Issue>,
    /// When it was checked (shown raw, like Classic).
    pub checked_at: String,
    /// Computed without the metadata database: the trainer hash was not
    /// cached. Snapshots are never uncached.
    pub uncached: bool,
}

impl OfflineReport {
    /// Classic `snapshotToReport`: a cached snapshot row as a report (score clamped,
    /// reasons split on `;`, no checks).
    pub fn from_snapshot(
        profile_name: &str,
        readiness_state: &str,
        score: i64,
        trainer_type: &str,
        blocking_reasons: Option<&str>,
        checked_at: &str,
    ) -> Self {
        Self {
            profile_name: profile_name.to_owned(),
            score: score.clamp(0, 100) as u8,
            readiness_state: readiness_state.to_owned(),
            trainer_type: trainer_type.to_owned(),
            blocking_reasons: blocking_reasons
                .unwrap_or_default()
                .split(';')
                .map(str::trim)
                .filter(|reason| !reason.is_empty())
                .map(str::to_owned)
                .collect(),
            checks: Vec::new(),
            checked_at: checked_at.to_owned(),
            uncached: false,
        }
    }
}

/// The badge band of a readiness (Classic `badgeStyle`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Band {
    /// Score 80 or more.
    Ready,
    /// Score 50 to 79.
    Partial,
    /// Below 50.
    NotReady,
    /// No score, or the trainer is unconfigured.
    Unknown,
}

impl Band {
    /// The band of `report`.
    pub fn of(report: Option<&OfflineReport>) -> Self {
        match report {
            None => Self::Unknown,
            Some(report) if report.readiness_state == "unconfigured" => Self::Unknown,
            Some(report) if report.score >= 80 => Self::Ready,
            Some(report) if report.score >= 50 => Self::Partial,
            Some(_) => Self::NotReady,
        }
    }

    /// The full badge label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Offline Ready",
            Self::Partial => "Partial",
            Self::NotReady => "Not Ready",
            Self::Unknown => "Unknown",
        }
    }

    /// The compact badge label (the table column).
    pub fn compact(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Partial => "Partial",
            Self::NotReady => "Low",
            Self::Unknown => "?",
        }
    }
}

/// Classic's badge text: the label, then the score when there is one.
pub fn badge_text(report: Option<&OfflineReport>, compact: bool) -> String {
    let band = Band::of(report);
    let label = if compact {
        band.compact()
    } else {
        band.label()
    };
    match report {
        Some(report) => format!("{label} {}", report.score),
        None => label.to_owned(),
    }
}

/// Classic's badge accessible name.
pub fn badge_aria(report: Option<&OfflineReport>) -> String {
    match (Band::of(report), report) {
        (Band::Unknown, Some(report)) if !report.readiness_state.is_empty() => format!(
            "Offline readiness: unknown, state {}",
            report.readiness_state
        ),
        (Band::Unknown, _) => "Offline readiness: unknown".to_owned(),
        (band, Some(report)) => format!(
            "Offline readiness: {}, score {} of 100",
            match band {
                Band::Ready => "ready",
                Band::Partial => "partial",
                _ => "not ready",
            },
            report.score
        ),
        (_, None) => "Offline readiness: unknown".to_owned(),
    }
}

/// Classic `mergeOfflineReadinessForRow`: the report's own brief (with its offline
/// checks) wins, then the scanned or cached report, then a placeholder when the report
/// only carries offline checks.
pub fn merged(report: &Report, scanned: Option<&OfflineReport>) -> Option<OfflineReport> {
    let checks: Vec<Issue> = report
        .issues
        .iter()
        .filter_map(|issue| {
            let field = issue.field.strip_prefix(CHECK_PREFIX)?;
            Some(Issue {
                field: field.to_owned(),
                ..issue.clone()
            })
        })
        .collect();
    if let Some(brief) = &report.offline {
        return Some(OfflineReport {
            profile_name: report.name.clone(),
            score: brief.score,
            readiness_state: brief.readiness_state.clone(),
            trainer_type: brief.trainer_type.clone(),
            blocking_reasons: brief.blocking_reasons.clone(),
            checks,
            checked_at: brief.checked_at.clone(),
            uncached: brief.uncached,
        });
    }
    if let Some(scanned) = scanned {
        return Some(scanned.clone());
    }
    (!checks.is_empty()).then(|| OfflineReport {
        profile_name: report.name.clone(),
        score: 0,
        readiness_state: "unknown".to_owned(),
        trainer_type: "unknown".to_owned(),
        blocking_reasons: Vec::new(),
        checks,
        checked_at: report.checked_at.clone(),
        uncached: false,
    })
}

/// Classic `offlineSortScore`: the merged score, or -1 without one.
pub fn sort_score(report: &Report, scanned: &HashMap<String, OfflineReport>) -> i16 {
    merged(report, scanned.get(&report.name)).map_or(-1, |r| i16::from(r.score))
}

/// One trainer type from the catalog (`default_trainer_type_catalog.toml`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TrainerType {
    /// Catalog id (`aurora`, `wemod`, …).
    pub id: String,
    /// Display name.
    pub display_name: String,
    /// Offline capability (`full`, `conditional_key`, …).
    pub offline_capability: String,
    /// Whether the trainer needs the network.
    pub requires_network: bool,
    /// Classic's offline help key (`aurora_offline_setup`, `wemod_offline_info`).
    pub info_modal: Option<String>,
}

impl TrainerType {
    /// What the capability means for offline play.
    pub fn capability_text(&self) -> &'static str {
        match self.offline_capability.as_str() {
            "full" => "Works fully offline.",
            "full_with_runtime" => "Works offline once its runtime is installed.",
            "conditional_key" => "Works offline after offline keys are activated.",
            "conditional_session" => "Works offline only within a recently signed-in session.",
            "online_only" => "Needs a network connection.",
            _ => "Offline support is unknown.",
        }
    }
}

/// The trainer type catalog and where it is shown.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TrainerCatalog {
    /// Every trainer type.
    pub types: Vec<TrainerType>,
    /// Running on a Steam Deck (Aurora's offline keys need Windows there).
    pub steam_deck: bool,
}

/// A trainer hash verification result.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HashCheck {
    /// The trainer file's SHA-256.
    pub hash: String,
    /// Whether the stored hash was reused (the file did not change).
    pub from_cache: bool,
    /// File size in bytes.
    pub file_size: u64,
    /// No hash cache was available: the hash was neither compared with nor
    /// stored as a baseline.
    pub uncached: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::model::OfflineBrief;

    #[test]
    fn snapshots_clamp_and_split_like_classic() {
        let r = OfflineReport::from_snapshot("p", "ready", 140, "aurora", Some(" a ; ;b"), "t");
        assert_eq!(r.score, 100);
        assert_eq!(r.blocking_reasons, ["a", "b"]);
        assert_eq!(
            OfflineReport::from_snapshot("p", "x", -3, "", None, "").score,
            0
        );
    }

    #[test]
    fn badges_follow_classic_thresholds() {
        let at = |score, state: &str| OfflineReport {
            score,
            readiness_state: state.to_owned(),
            ..OfflineReport::default()
        };
        assert_eq!(
            badge_text(Some(&at(80, "ready")), false),
            "Offline Ready 80"
        );
        assert_eq!(badge_text(Some(&at(79, "x")), true), "Partial 79");
        assert_eq!(badge_text(Some(&at(49, "x")), true), "Low 49");
        assert_eq!(badge_text(Some(&at(90, "unconfigured")), true), "? 90");
        assert_eq!(badge_text(None, true), "?");
        assert_eq!(
            badge_aria(Some(&at(55, "x"))),
            "Offline readiness: partial, score 55 of 100"
        );
        assert_eq!(
            badge_aria(Some(&at(55, "unconfigured"))),
            "Offline readiness: unknown, state unconfigured"
        );
    }

    #[test]
    fn the_brief_wins_then_the_scan_then_offline_checks() {
        let check = Issue {
            field: "offline_readiness.trainer_hash".into(),
            ..Issue::default()
        };
        let mut report = Report {
            name: "p".into(),
            issues: vec![check, Issue::default()],
            checked_at: "c".into(),
            ..Report::default()
        };
        let scanned = OfflineReport {
            score: 40,
            ..OfflineReport::default()
        };
        let placeholder = merged(&report, None).expect("checks only");
        assert_eq!(
            (placeholder.score, placeholder.readiness_state.as_str()),
            (0, "unknown")
        );
        assert_eq!(placeholder.checks[0].field, "trainer_hash");
        assert_eq!(merged(&report, Some(&scanned)).map(|r| r.score), Some(40));
        report.offline = Some(OfflineBrief {
            score: 90,
            ..OfflineBrief::default()
        });
        let brief = merged(&report, Some(&scanned)).expect("brief");
        assert_eq!((brief.score, brief.checks.len()), (90, 1));
        assert!(!brief.uncached);
        report.offline = Some(OfflineBrief {
            score: 90,
            uncached: true,
            ..OfflineBrief::default()
        });
        assert!(merged(&report, Some(&scanned)).expect("brief").uncached);
        report.issues.clear();
        report.offline = None;
        assert_eq!(merged(&report, None), None);
        assert_eq!(sort_score(&report, &HashMap::new()), -1);
    }
}
