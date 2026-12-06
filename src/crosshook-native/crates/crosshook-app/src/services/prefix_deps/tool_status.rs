//! The dependency tool the panels show: the same selection a check and an
//! install run with (YAN-2844, YAN-2845).

use super::messages::{fallback_message, tool_error};
use super::tools::ToolSelection;
use super::types::{DependencyToolStatus, ToolFallback};
use super::PrefixDepsService;

impl PrefixDepsService {
    /// The tool a check or install of `profile_name` on `prefix_path` runs
    /// with; `None` when the settings cannot be read. Blocking.
    pub(super) fn dependency_tool_status(
        &self,
        profile_name: &str,
        prefix_path: &str,
    ) -> Option<DependencyToolStatus> {
        let settings = self
            .settings
            .load()
            .inspect_err(|error| tracing::warn!(%error, "dependency tool status: settings"))
            .ok()?;
        Some(DependencyToolStatus::from_selection(
            &self.select_profile_tool(&settings, profile_name, prefix_path),
        ))
    }
}

impl DependencyToolStatus {
    /// What the panels report of `selection`: the tool that runs, the
    /// fallback that picked it, and fixed texts for the fallback or for why
    /// no tool can run.
    pub(super) fn from_selection(selection: &ToolSelection) -> Self {
        let mut notices = Vec::new();
        // Without any tool, "uses the tool it found on PATH" would be false.
        if selection.settings_path_unusable && selection.result.is_ok() {
            notices.push(fallback_message(ToolFallback::SettingsPathUnusable, false).to_string());
        }
        let tool = match &selection.result {
            Ok(resolved) => {
                if let Some(fallback) = resolved.fallback {
                    notices.push(fallback_message(fallback, selection.from_settings).to_string());
                }
                Some(resolved.tool)
            }
            Err(error) => {
                notices.push(tool_error(*error, true).message().to_string());
                None
            }
        };
        Self {
            tool,
            // A fallback runs another binary than the Settings one.
            from_settings: selection.from_settings
                && matches!(&selection.result, Ok(resolved) if resolved.fallback.is_none()),
            fallback: selection.fallback(),
            message: (!notices.is_empty()).then(|| notices.join(" ")),
        }
    }
}
