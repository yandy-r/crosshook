//! The one autosave chip of the launch sub-tabs (Classic `useAutoSaveChip`):
//! the autosaved sections' statuses merged by tone priority, which section
//! owns it (for Retry and Resolve), and what the polite region speaks.

use crosshook_view_model::launch::options::{
    launch_autosave_status, merge_launch_statuses, AutosaveSectionLabel,
};
use crosshook_view_model::profile::autosave::AutosaveStatus;
use gpui::App;

use super::LaunchSubTabs;

/// The autosaved section a chip status belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChipOwner {
    /// The Environment tab.
    Environment,
    /// The Command Arguments tab.
    CommandArguments,
    /// The Optimizations tab.
    Optimizations,
    /// The MangoHud tab.
    MangoHud,
    /// The Gamescope tab.
    Gamescope,
}

/// One section's part of the chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChipPart {
    pub owner: ChipOwner,
    pub status: AutosaveStatus,
    pub conflict: bool,
}

/// The merged chip: its status, its owner and whether that owner holds a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MergedChip {
    pub status: AutosaveStatus,
    pub owner: Option<ChipOwner>,
    pub conflict: bool,
}

/// The chip of `parts`, in Classic's launch wording, in section order.
pub(super) fn merged(parts: &[ChipPart]) -> MergedChip {
    let statuses: Vec<AutosaveStatus> = parts.iter().map(|part| part.status.clone()).collect();
    let (status, index) = merge_launch_statuses(&statuses);
    let part = index.and_then(|index| parts.get(index));
    MergedChip {
        status,
        owner: part.map(|part| part.owner),
        conflict: part.is_some_and(|part| part.conflict),
    }
}

/// The merged chip of the sub-tabs' autosaved sections.
pub(super) fn read(tabs: &LaunchSubTabs, cx: &App) -> MergedChip {
    merged(&parts(tabs, cx))
}

/// Each autosaved section's part of the chip, in section order.
pub(super) fn parts(tabs: &LaunchSubTabs, cx: &App) -> [ChipPart; 5] {
    let environment = tabs.environment.read(cx);
    let command_args = tabs.command_args.read(cx);
    let optimizations = tabs.optimizations.read(cx);
    let mangohud = tabs.mangohud.read(cx);
    let gamescope = tabs.gamescope.read(cx);
    [
        ChipPart {
            owner: ChipOwner::Environment,
            status: launch_autosave_status(environment.autosave_status(), None),
            conflict: environment.conflict(),
        },
        ChipPart {
            owner: ChipOwner::CommandArguments,
            status: launch_autosave_status(
                &command_args.autosave_status(),
                Some(AutosaveSectionLabel::CommandArguments),
            ),
            conflict: command_args.conflict(),
        },
        ChipPart {
            owner: ChipOwner::Optimizations,
            status: launch_autosave_status(
                &optimizations.autosave_status(),
                Some(AutosaveSectionLabel::LaunchOptimizations),
            ),
            conflict: optimizations.conflict(),
        },
        ChipPart {
            owner: ChipOwner::MangoHud,
            // Classic's MangoHud save names no section.
            status: launch_autosave_status(&mangohud.autosave_status(), None),
            conflict: mangohud.conflict(),
        },
        ChipPart {
            owner: ChipOwner::Gamescope,
            // Classic's gamescope save names no section either.
            status: launch_autosave_status(&gamescope.autosave_status(), None),
            conflict: gamescope.conflict(),
        },
    ]
}
