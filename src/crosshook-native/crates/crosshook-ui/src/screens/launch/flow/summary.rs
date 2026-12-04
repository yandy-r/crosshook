//! The effective launch command for Hero Detail's Overview launch summary (Classic
//! `GameDetail.tsx`, which dry-runs the launch request whenever it changes).
//!
//! The flow builds a dry-run preview of the profile's full request every time the launch
//! target loads: on a profile switch and after every reload (a saved launch option fires
//! `profiles-changed`, which reloads the target). The summary is separate from Dry-run: it
//! opens no modal and never touches the pipeline detail. Like the other reports it neither
//! logs nor toasts the command, and a failure shows a fixed, path-free text.

use gpui::Context;

use super::{reports::PREVIEW_FAILED, LaunchFlow};
use crate::bridge::call;

/// The Overview's "Command" line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CommandSummary {
    /// No profile, a target without a buildable request, or a preview without a command.
    #[default]
    Unavailable,
    /// The dry-run is being built.
    Loading,
    /// The effective command of the latest dry-run.
    Ready(String),
    /// The dry-run failed (fixed, path-free text).
    Failed(&'static str),
}

impl LaunchFlow {
    /// The Overview's effective-command line.
    pub fn command_summary(&self) -> &CommandSummary {
        &self.summary
    }

    /// Rebuilds the summary for the loaded target; an older reply is ignored.
    pub(super) fn refresh_summary(&mut self, cx: &mut Context<Self>) {
        self.summary_generation += 1;
        let generation = self.summary_generation;
        let name = match (&self.profile, &self.target) {
            (Some(name), Some(target)) if target.context.has_request => name.clone(),
            _ => {
                self.summary = CommandSummary::Unavailable;
                return;
            }
        };
        self.summary = CommandSummary::Loading;
        call(
            cx,
            self.host.launch.preview(name),
            move |flow, result, cx| {
                if flow.summary_generation != generation {
                    return;
                }
                flow.summary = match result {
                    Ok(dry_run) => dry_run
                        .preview
                        .effective_command
                        .filter(|command| !command.trim().is_empty())
                        .map_or(CommandSummary::Unavailable, CommandSummary::Ready),
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind, "launch summary preview failed");
                        CommandSummary::Failed(PREVIEW_FAILED)
                    }
                };
                cx.notify();
            },
        )
        .detach();
    }

    /// Drops the summary and any dry-run building it (profile switch).
    pub(super) fn clear_summary(&mut self) {
        self.summary_generation += 1;
        self.summary = CommandSummary::Unavailable;
    }
}
