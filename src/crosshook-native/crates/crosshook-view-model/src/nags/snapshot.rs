//! The registry's readiness input as a filtered view of the wizard's
//! [`ReadinessSnapshot`] (YAN-2814): one set of plain readiness types and
//! one conversion from `crosshook-core` (`onboarding::app`, which keeps only
//! `https://` links and drops commands with an unsafe character).
//!
//! What a banner can show verbatim depends on the widgets text renderer,
//! which the view-model cannot reach, so the conversion takes a
//! [`GuidanceText`]: the bridge passes the banner's own renderer, and
//! `From<&ReadinessSnapshot>` keeps the text as the snapshot has it.

use super::{InstallGuidance, Readiness, ToolNag};
use crate::onboarding::{CheckSeverity, HostToolRow, ReadinessSnapshot, UmuGuidance};

/// The check row that reports a Steam installation.
const STEAM_INSTALLED: &str = "steam_installed";
/// The check row that reports umu-run on the host.
const UMU_RUN_AVAILABLE: &str = "umu_run_available";

/// How untrusted catalog text is fitted to a nag banner.
pub trait GuidanceText {
    /// Prose a banner shows (a description).
    fn prose(&self, text: &str) -> String;
    /// An install command, or `None` when the banner could not show it
    /// verbatim (so no Copy button offers it).
    fn command(&self, command: &str) -> Option<String>;
}

/// Keeps the text as the snapshot has it.
#[derive(Debug, Clone, Copy, Default)]
pub struct AsGiven;

impl GuidanceText for AsGiven {
    fn prose(&self, text: &str) -> String {
        text.to_owned()
    }

    fn command(&self, command: &str) -> Option<String> {
        Some(command.to_owned())
    }
}

impl Readiness {
    /// The registry's view of a probe: the umu guidance and Steam Deck
    /// caveats as given (the service already removed dismissed ones), the
    /// missing tools in catalog order, and whether the Steam and umu-run
    /// check rows reported found (an `Info` row; `Warning` or `Error` means
    /// missing).
    #[must_use]
    pub fn from_snapshot(snapshot: &ReadinessSnapshot, text: &impl GuidanceText) -> Self {
        Self {
            checked_at: snapshot.checked_at.clone(),
            umu: snapshot
                .umu_guidance
                .as_ref()
                .map(|guidance| InstallGuidance::from_umu(guidance, text)),
            deck_caveats: snapshot.deck_caveats.clone(),
            tools: snapshot
                .tools
                .iter()
                .filter(|tool| !tool.is_available)
                .map(|tool| ToolNag::from_row(tool, text))
                .collect(),
            steam_client: found(snapshot, STEAM_INSTALLED),
            umu_available: found(snapshot, UMU_RUN_AVAILABLE),
        }
    }
}

impl From<&ReadinessSnapshot> for Readiness {
    fn from(snapshot: &ReadinessSnapshot) -> Self {
        Self::from_snapshot(snapshot, &AsGiven)
    }
}

impl InstallGuidance {
    /// The umu nag's guidance.
    #[must_use]
    pub fn from_umu(guidance: &UmuGuidance, text: &impl GuidanceText) -> Self {
        Self {
            description: text.prose(&guidance.description),
            install_command: guidance
                .install_command
                .as_deref()
                .and_then(|command| text.command(command)),
            docs_url: guidance.docs_url.clone(),
        }
    }
}

impl ToolNag {
    /// A missing tool's nag. It has guidance when the catalog gave an
    /// install hint for the host's distro family: the catalog's own
    /// alternatives text, else a fixed sentence naming the tool. The docs
    /// link is kept either way.
    #[must_use]
    pub fn from_row(row: &HostToolRow, text: &impl GuidanceText) -> Self {
        let has_hint = row.install_distro_family.is_some()
            || row.install_command.is_some()
            || row.alternatives.is_some();
        Self {
            tool_id: row.tool_id.clone(),
            display_name: row.display_name.clone(),
            is_required: row.is_required,
            guidance: has_hint.then(|| InstallGuidance {
                description: row.alternatives.as_deref().map_or_else(
                    || format!("Install {} on the host.", text.prose(&row.display_name)),
                    |alternatives| text.prose(alternatives),
                ),
                install_command: row
                    .install_command
                    .as_deref()
                    .and_then(|command| text.command(command)),
                docs_url: row.docs_url.clone(),
            }),
            docs_url: row.docs_url.clone(),
        }
    }
}

/// Whether the probe reported `field` found.
fn found(snapshot: &ReadinessSnapshot, field: &str) -> bool {
    snapshot
        .checks
        .iter()
        .any(|check| check.field == field && check.severity == CheckSeverity::Info)
}

#[cfg(test)]
mod tests;
