//! Conversions from `crosshook-core` / `crosshook-app` readiness types
//! (`app` feature).
//!
//! The severity `match` is exhaustive on purpose: a new core variant must
//! fail to compile here instead of silently mapping to something else.

use crosshook_app::services::onboarding::CachedHostReadinessSnapshot;
use crosshook_core::onboarding::{
    HostToolCheckResult, ReadinessCheckResult, SteamDeckCaveats, UmuInstallGuidance,
};
use crosshook_core::profile::health::{HealthIssue, HealthIssueSeverity};

use super::readiness::{
    CheckSeverity, DeckCaveats, HostToolRow, ReadinessCheck, ReadinessSnapshot, UmuGuidance,
};

/// The scheme a documentation link must have to be kept.
const HTTPS_SCHEME: &str = "https://";

/// `Some(text)` unless the backend sent an empty or blank string for an
/// optional value (Classic tests these with a truthy or trimmed check).
fn non_blank(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_owned())
}

/// The catalog can come from a user override file, so its text is untrusted.
/// A documentation URL is kept only with an `https://` scheme (any case), so
/// a view never offers a `file://` or `http://` link.
fn https_url(url: &str) -> Option<String> {
    let url = url.trim();
    url.get(..HTTPS_SCHEME.len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(HTTPS_SCHEME))
        .then(|| url.to_owned())
}

/// A command or an alternatives text is kept only when it is non-blank and
/// has no control character (a newline would run a second command when the
/// text is pasted into a shell).
fn plain_command(text: &str) -> Option<String> {
    non_blank(text).filter(|text| !text.chars().any(char::is_control))
}

impl From<&HealthIssueSeverity> for CheckSeverity {
    fn from(severity: &HealthIssueSeverity) -> Self {
        match severity {
            HealthIssueSeverity::Error => Self::Error,
            HealthIssueSeverity::Warning => Self::Warning,
            HealthIssueSeverity::Info => Self::Info,
        }
    }
}

impl From<&HealthIssue> for ReadinessCheck {
    fn from(issue: &HealthIssue) -> Self {
        Self {
            field: issue.field.clone(),
            path: issue.path.clone(),
            message: issue.message.clone(),
            severity: (&issue.severity).into(),
            remediation: non_blank(&issue.remediation),
        }
    }
}

impl From<&HostToolCheckResult> for HostToolRow {
    fn from(tool: &HostToolCheckResult) -> Self {
        let guidance = tool.install_guidance.as_ref();
        Self {
            tool_id: tool.tool_id.clone(),
            display_name: tool.display_name.clone(),
            category: tool.category.clone(),
            is_available: tool.is_available,
            is_required: tool.is_required,
            install_distro_family: guidance.and_then(|guidance| non_blank(&guidance.distro_family)),
            install_command: guidance.and_then(|guidance| plain_command(&guidance.command)),
            alternatives: guidance.and_then(|guidance| plain_command(&guidance.alternatives)),
            docs_url: https_url(&tool.docs_url),
        }
    }
}

impl From<&UmuInstallGuidance> for UmuGuidance {
    fn from(guidance: &UmuInstallGuidance) -> Self {
        Self {
            install_command: plain_command(&guidance.install_command),
            docs_url: https_url(&guidance.docs_url),
            description: guidance.description.clone(),
        }
    }
}

impl From<&SteamDeckCaveats> for DeckCaveats {
    fn from(caveats: &SteamDeckCaveats) -> Self {
        Self {
            description: caveats.description.clone(),
            items: caveats.items.clone(),
            docs_url: https_url(&caveats.docs_url),
        }
    }
}

/// A live probe result. `checked_at` stays `None`: the bridge stamps it with
/// the finish time's display label before the answer reaches the wizard
/// ([`super::OnboardingIntent::ChecksFinished`]).
impl From<&ReadinessCheckResult> for ReadinessSnapshot {
    fn from(result: &ReadinessCheckResult) -> Self {
        Self {
            checks: result.checks.iter().map(Into::into).collect(),
            tools: result.tool_checks.iter().map(Into::into).collect(),
            detected_distro_family: result.detected_distro_family.clone(),
            all_passed: result.all_passed,
            critical_failures: result.critical_failures,
            warnings: result.warnings,
            umu_guidance: result.umu_install_guidance.as_ref().map(Into::into),
            deck_caveats: result.steam_deck_caveats.as_ref().map(Into::into),
            checked_at: None,
        }
    }
}

/// The last persisted probe. It carries no check rows, umu guidance or Deck
/// caveats. `checked_at` stays `None`: the stored RFC3339 stamp is not a
/// display label, so the bridge formats it for the user's locale and time
/// zone and sets it.
impl From<&CachedHostReadinessSnapshot> for ReadinessSnapshot {
    fn from(cached: &CachedHostReadinessSnapshot) -> Self {
        Self {
            checks: Vec::new(),
            tools: cached.tool_checks.iter().map(Into::into).collect(),
            detected_distro_family: cached.detected_distro_family.clone(),
            all_passed: cached.all_passed,
            critical_failures: cached.critical_failures,
            warnings: cached.warnings,
            umu_guidance: None,
            deck_caveats: None,
            checked_at: None,
        }
    }
}
