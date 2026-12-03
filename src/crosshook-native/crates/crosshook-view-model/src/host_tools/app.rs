//! Conversions from `crosshook-core` capability types (`app` feature).
//!
//! The state `match` is exhaustive on purpose: a new core variant must fail
//! to compile here instead of silently mapping to something else.

use crosshook_core::onboarding::{Capability, CapabilityState as CoreState};

use super::types::{CapabilityState, CapabilityTile, InstallHint};
use crate::onboarding::app::{https_url, non_blank, plain_command};

impl From<&CoreState> for CapabilityState {
    fn from(state: &CoreState) -> Self {
        match state {
            CoreState::Available => Self::Available,
            CoreState::Degraded => Self::Degraded,
            CoreState::Unavailable => Self::Unavailable,
        }
    }
}

/// The capability map and catalog can come from user override files, so the
/// rationale, hint and links are untrusted: the first hint is kept only with
/// a plain command (Classic shows Copy even for a blank one), and the docs
/// link is the first missing tool's well-formed `https://` link.
impl From<&Capability> for CapabilityTile {
    fn from(capability: &Capability) -> Self {
        let missing = || {
            capability
                .missing_required
                .iter()
                .chain(&capability.missing_optional)
        };
        Self {
            id: capability.id.clone(),
            label: capability.label.clone(),
            state: (&capability.state).into(),
            rationale: capability.rationale.as_deref().and_then(non_blank),
            required_total: capability.required_tool_ids.len(),
            required_missing: capability.missing_required.len(),
            optional_total: capability.optional_tool_ids.len(),
            optional_missing: capability.missing_optional.len(),
            install_hint: capability.install_hints.first().and_then(|hint| {
                Some(InstallHint {
                    distro_family: hint.distro_family.trim().to_owned(),
                    command: plain_command(&hint.command)?,
                })
            }),
            docs_url: missing().find_map(|tool| https_url(&tool.docs_url)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crosshook_core::onboarding::{HostToolCheckResult, HostToolInstallCommand};

    use super::*;

    fn tool(id: &str, docs: &str) -> HostToolCheckResult {
        HostToolCheckResult {
            tool_id: id.to_owned(),
            display_name: id.to_owned(),
            is_available: false,
            is_required: true,
            category: "overlay".to_owned(),
            docs_url: docs.to_owned(),
            tool_version: None,
            resolved_path: None,
            install_guidance: None,
        }
    }

    fn capability(hint: &str) -> Capability {
        Capability {
            id: "mangohud".to_owned(),
            label: "MangoHud".to_owned(),
            category: "overlay".to_owned(),
            state: CoreState::Unavailable,
            rationale: Some("MangoHud is unavailable.".to_owned()),
            required_tool_ids: vec!["mangohud".to_owned()],
            optional_tool_ids: vec!["extra".to_owned(), "more".to_owned()],
            missing_required: vec![tool("mangohud", "file:///etc/passwd")],
            missing_optional: vec![tool("extra", "https://github.com/flightlessmango/MangoHud")],
            install_hints: vec![HostToolInstallCommand {
                distro_family: "Arch".to_owned(),
                command: hint.to_owned(),
                alternatives: String::new(),
            }],
        }
    }

    #[test]
    fn a_capability_keeps_its_counts_first_plain_hint_and_first_https_docs_link() {
        let tile = CapabilityTile::from(&capability("sudo pacman -S mangohud"));
        assert_eq!(tile.state, CapabilityState::Unavailable);
        assert_eq!((tile.required_total, tile.required_missing), (1, 1));
        assert_eq!((tile.optional_total, tile.optional_missing), (2, 1));
        assert_eq!(
            tile.install_hint,
            Some(InstallHint {
                distro_family: "Arch".to_owned(),
                command: "sudo pacman -S mangohud".to_owned(),
            })
        );
        assert_eq!(
            tile.docs_url.as_deref(),
            Some("https://github.com/flightlessmango/MangoHud")
        );
        assert_eq!(tile.rationale.as_deref(), Some("MangoHud is unavailable."));
    }

    #[test]
    fn a_blank_or_multi_line_hint_offers_no_copy() {
        assert_eq!(CapabilityTile::from(&capability("")).install_hint, None);
        assert_eq!(
            CapabilityTile::from(&capability("true\nrm -rf ~")).install_hint,
            None
        );
    }
}
