//! Conversions from `crosshook-core` offline types (`app` feature).
//!
//! Every enum `match` is exhaustive on purpose: a new core variant must fail
//! to compile here instead of silently mapping to something else.

use crosshook_core::offline::{HashVerifyResult, OfflineReadinessReport};
use crosshook_core::profile::health::{HealthIssue, HealthIssueSeverity};

use super::offline::{OfflineCheck, OfflineReport, OfflineSeverity, VerifiedTrainerHash};

fn optional(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

impl From<HealthIssueSeverity> for OfflineSeverity {
    fn from(severity: HealthIssueSeverity) -> Self {
        match severity {
            HealthIssueSeverity::Error => Self::Error,
            HealthIssueSeverity::Warning => Self::Warning,
            HealthIssueSeverity::Info => Self::Info,
        }
    }
}

impl From<HealthIssue> for OfflineCheck {
    fn from(issue: HealthIssue) -> Self {
        Self {
            field: issue.field,
            path: optional(issue.path),
            message: issue.message,
            severity: issue.severity.into(),
            remediation: optional(issue.remediation),
        }
    }
}

impl From<OfflineReadinessReport> for OfflineReport {
    fn from(report: OfflineReadinessReport) -> Self {
        Self {
            profile_name: report.profile_name,
            score: report.score,
            readiness_state: report.readiness_state,
            trainer_type: report.trainer_type,
            checks: report.checks.into_iter().map(Into::into).collect(),
            blocking_reasons: report.blocking_reasons,
            checked_at: report.checked_at,
            uncached: report.uncached,
        }
    }
}

impl From<HashVerifyResult> for VerifiedTrainerHash {
    fn from(result: HashVerifyResult) -> Self {
        Self {
            hash: result.hash,
            from_cache: result.from_cache,
            file_size: result.file_size,
            uncached: result.uncached,
        }
    }
}

impl From<crosshook_core::launch::command_arguments::CommandArgumentEntry>
    for super::command_args::CommandArgEntry
{
    fn from(entry: crosshook_core::launch::command_arguments::CommandArgumentEntry) -> Self {
        Self {
            id: entry.id,
            tokens: entry.tokens,
            label: entry.label,
            description: entry.description,
            help_text: entry.help_text,
            category: entry.category,
            advanced: entry.advanced,
            community: entry.community,
            applicable_methods: entry.applicable_methods,
            conflicts_with: entry.conflicts_with,
        }
    }
}

impl From<crosshook_core::launch::catalog::OptimizationEntry>
    for super::optimizations::OptimizationEntry
{
    fn from(entry: crosshook_core::launch::catalog::OptimizationEntry) -> Self {
        Self {
            id: entry.id,
            label: entry.label,
            description: entry.description,
            help_text: entry.help_text,
            category: entry.category,
            target_gpu_vendor: entry.target_gpu_vendor,
            advanced: entry.advanced,
            community: entry.community,
            applicable_methods: entry.applicable_methods,
            conflicts_with: entry.conflicts_with,
            required_binary: entry.required_binary,
        }
    }
}

impl From<&crosshook_core::onboarding::Capability> for super::capability::CapabilityStatus {
    fn from(capability: &crosshook_core::onboarding::Capability) -> Self {
        use crosshook_core::onboarding::CapabilityState;
        let missing = || {
            capability
                .missing_required
                .iter()
                .chain(&capability.missing_optional)
        };
        Self {
            id: capability.id.clone(),
            unavailable: match capability.state {
                CapabilityState::Unavailable => true,
                CapabilityState::Available | CapabilityState::Degraded => false,
            },
            rationale: capability.rationale.clone(),
            missing_tool_ids: missing().map(|tool| tool.tool_id.clone()).collect(),
            install_command: capability
                .install_hints
                .first()
                .map(|hint| hint.command.clone()),
            docs_url: missing()
                .map(|tool| tool.docs_url.trim())
                .find(|url| !url.is_empty())
                .map(str::to_owned),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(severity: HealthIssueSeverity, path: &str, remediation: &str) -> HealthIssue {
        HealthIssue {
            field: "trainer_present".into(),
            path: path.into(),
            message: "Trainer executable is present.".into(),
            remediation: remediation.into(),
            severity,
        }
    }

    #[test]
    fn a_report_converts_field_by_field_and_blank_optionals_become_none() {
        let report = OfflineReadinessReport {
            profile_name: "Game".into(),
            score: 70,
            readiness_state: "partial".into(),
            trainer_type: "fling".into(),
            checks: vec![
                issue(HealthIssueSeverity::Info, "", ""),
                issue(
                    HealthIssueSeverity::Warning,
                    "/pfx/drive_c",
                    "Run the game once through Steam.",
                ),
            ],
            blocking_reasons: vec!["Trainer missing.".into()],
            checked_at: "2026-12-02T00:00:00Z".into(),
            persist: Default::default(),
            uncached: true,
        };
        let converted = OfflineReport::from(report);
        assert_eq!(converted.score, 70);
        assert!(converted.uncached);
        assert_eq!(converted.readiness_state, "partial");
        assert_eq!(converted.checked_at, "2026-12-02T00:00:00Z");
        assert_eq!(converted.blocking_reasons, ["Trainer missing."]);
        assert_eq!(converted.checks[0].severity, OfflineSeverity::Info);
        assert_eq!(converted.checks[0].path, None);
        assert_eq!(converted.checks[0].remediation, None);
        assert_eq!(converted.checks[1].severity, OfflineSeverity::Warning);
        assert_eq!(converted.checks[1].path.as_deref(), Some("/pfx/drive_c"));
        assert_eq!(
            converted.checks[1].remediation.as_deref(),
            Some("Run the game once through Steam.")
        );
    }

    #[test]
    fn a_verified_hash_converts_field_by_field() {
        let converted = VerifiedTrainerHash::from(HashVerifyResult {
            hash: "abc".into(),
            from_cache: true,
            file_size: 42,
            uncached: true,
        });
        assert!(converted.uncached);
        assert_eq!(converted.hash, "abc");
        assert!(converted.from_cache);
        assert_eq!(converted.file_size, 42);
    }
}
