//! Conversions from `crosshook-app` / `crosshook-core` types (`app` feature).

use std::sync::Arc;

use crosshook_app::services::health::{
    CachedHealthSnapshot, EnrichedHealthSummary, EnrichedProfileHealthReport,
};
use crosshook_core::profile::{HealthIssueSeverity, HealthStatus};

use super::model::{
    CachedSnapshot, Issue, Metadata, OfflineBrief, Report, Severity, Status, Summary,
};

fn status(value: &HealthStatus) -> Status {
    match value {
        HealthStatus::Healthy => Status::Healthy,
        HealthStatus::Stale => Status::Stale,
        HealthStatus::Broken => Status::Broken,
    }
}

impl From<&EnrichedProfileHealthReport> for Report {
    fn from(report: &EnrichedProfileHealthReport) -> Self {
        let core = &report.core;
        Self {
            name: core.name.clone(),
            status: status(&core.status),
            launch_method: core.launch_method.clone(),
            issues: core
                .issues
                .iter()
                .map(|issue| Issue {
                    field: issue.field.clone(),
                    path: issue.path.clone(),
                    message: issue.message.clone(),
                    remediation: issue.remediation.clone(),
                    severity: match issue.severity {
                        HealthIssueSeverity::Error => Severity::Error,
                        HealthIssueSeverity::Warning => Severity::Warning,
                        HealthIssueSeverity::Info => Severity::Info,
                    },
                })
                .collect(),
            checked_at: core.checked_at.clone(),
            metadata: report.metadata.as_ref().map(|m| Metadata {
                last_success: m.last_success.clone(),
                failure_count_30d: m.failure_count_30d,
                launcher_drift_state: m.launcher_drift_state.map(|d| d.as_str().to_owned()),
                is_community_import: m.is_community_import,
                is_favorite: m.is_favorite,
                version_status: m.version_status.clone(),
            }),
            offline: report.offline_readiness.as_ref().map(|b| OfflineBrief {
                score: b.score,
                readiness_state: b.readiness_state.clone(),
                trainer_type: b.trainer_type.clone(),
                blocking_reasons: b.blocking_reasons.clone(),
                checked_at: b.checked_at.clone(),
            }),
        }
    }
}

impl From<&EnrichedHealthSummary> for Summary {
    fn from(summary: &EnrichedHealthSummary) -> Self {
        Self {
            profiles: Arc::new(
                summary
                    .profiles
                    .iter()
                    .map(|report| Arc::new(Report::from(report)))
                    .collect(),
            ),
            healthy: summary.healthy_count,
            stale: summary.stale_count,
            broken: summary.broken_count,
            total: summary.total_count,
            validated_at: summary.validated_at.clone(),
        }
    }
}

impl From<&CachedHealthSnapshot> for CachedSnapshot {
    fn from(row: &CachedHealthSnapshot) -> Self {
        Self {
            profile_name: row.profile_name.clone(),
            // Classic ranks an unrecognized status as healthy (rank 0).
            status: Status::parse(&row.status).unwrap_or_default(),
            issue_count: row.issue_count,
            checked_at: row.checked_at.clone(),
        }
    }
}
