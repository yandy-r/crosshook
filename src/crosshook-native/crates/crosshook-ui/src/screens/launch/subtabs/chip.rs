//! The one autosave chip of the launch sub-tabs (Classic `useAutoSaveChip`):
//! the autosaved sections' statuses merged by tone priority, which section
//! owns it (for Retry and Resolve), and what the polite region speaks.

use crosshook_view_model::launch::options::{
    launch_autosave_status, merge_launch_statuses, AutosaveSectionLabel,
};
use crosshook_view_model::profile::autosave::AutosaveStatus;
use gpui::App;

use super::{CommandArgsTab, EnvironmentTab};

/// The autosaved section a chip status belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChipOwner {
    /// The Environment tab.
    Environment,
    /// The Command Arguments tab.
    CommandArguments,
}

/// The merged chip: its status, its owner and whether that owner holds a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MergedChip {
    pub status: AutosaveStatus,
    pub owner: Option<ChipOwner>,
    pub conflict: bool,
}

/// The chip of `environment` and `command_args`, in Classic's launch wording.
pub(super) fn merged(environment: &EnvironmentTab, command_args: &CommandArgsTab) -> MergedChip {
    let statuses = [
        launch_autosave_status(environment.autosave_status(), None),
        launch_autosave_status(
            &command_args.autosave_status(),
            Some(AutosaveSectionLabel::CommandArguments),
        ),
    ];
    let (status, index) = merge_launch_statuses(&statuses);
    let owner = index.map(|index| {
        if index == 0 {
            ChipOwner::Environment
        } else {
            ChipOwner::CommandArguments
        }
    });
    let conflict = match owner {
        Some(ChipOwner::Environment) => environment.conflict(),
        Some(ChipOwner::CommandArguments) => command_args.conflict(),
        None => false,
    };
    MergedChip {
        status,
        owner,
        conflict,
    }
}

/// [`merged`] read from the entities.
pub(super) fn read(
    environment: &gpui::Entity<EnvironmentTab>,
    command_args: &gpui::Entity<CommandArgsTab>,
    cx: &App,
) -> MergedChip {
    merged(environment.read(cx), command_args.read(cx))
}
