//! The launch sub-tabs' autosave chip copy.
//!
//! The M2-12 autosave machine speaks the profile editor's labels ("Saving
//! profile...", "Profile saved"). Classic's launch sections announce their
//! own (`useProfileLaunchAutosaveEffects.ts`): "Saving..." while a section
//! writes and "Saved automatically" once it is on disk, naming the section
//! that was written where Classic does. Warnings and failures keep the
//! machine's label and detail. Runtime-only: nothing persists.

use crate::profile::autosave::{AutosaveStatus, AutosaveTone};

/// `status` with the launch sections' wording for `section`.
#[must_use]
pub fn launch_autosave_status(
    status: &AutosaveStatus,
    section: Option<AutosaveSectionLabel>,
) -> AutosaveStatus {
    match status.tone {
        AutosaveTone::Saving => AutosaveStatus {
            label: "Saving...",
            detail: None,
            ..status.clone()
        },
        AutosaveTone::Success => AutosaveStatus {
            label: "Saved automatically",
            detail: section.and_then(saved_detail),
            ..status.clone()
        },
        AutosaveTone::Idle | AutosaveTone::Warning | AutosaveTone::Error => status.clone(),
    }
}

/// A launch section whose save names itself in the chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutosaveSectionLabel {
    /// `profile_save_command_arguments`.
    CommandArguments,
    /// `profile_save_launch_optimizations`.
    LaunchOptimizations,
}

fn saved_detail(section: AutosaveSectionLabel) -> Option<String> {
    match section {
        AutosaveSectionLabel::CommandArguments => {
            Some("Only launch.command_arguments was written to disk.".to_owned())
        }
        AutosaveSectionLabel::LaunchOptimizations => {
            Some("Only the Launch Optimizations section was written to disk.".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_and_saved_take_the_launch_wording() {
        let saving = launch_autosave_status(&AutosaveStatus::saving(), None);
        assert_eq!(
            (saving.tone, saving.label),
            (AutosaveTone::Saving, "Saving...")
        );
        assert_eq!(saving.detail, None);

        let saved = launch_autosave_status(&AutosaveStatus::saved(), None);
        assert_eq!(
            (saved.tone, saved.label),
            (AutosaveTone::Success, "Saved automatically")
        );
        assert_eq!(saved.detail, None);
    }

    #[test]
    fn a_named_section_adds_its_saved_detail() {
        let saved = launch_autosave_status(
            &AutosaveStatus::saved(),
            Some(AutosaveSectionLabel::CommandArguments),
        );
        assert_eq!(
            saved.detail.as_deref(),
            Some("Only launch.command_arguments was written to disk.")
        );
        let saved = launch_autosave_status(
            &AutosaveStatus::saved(),
            Some(AutosaveSectionLabel::LaunchOptimizations),
        );
        assert_eq!(
            saved.detail.as_deref(),
            Some("Only the Launch Optimizations section was written to disk.")
        );
    }

    #[test]
    fn warnings_failures_and_idle_pass_through_unchanged() {
        for status in [
            AutosaveStatus::idle(),
            AutosaveStatus::warning("Save profile first", None),
            AutosaveStatus::conflict(),
            AutosaveStatus::error("Failed to save", Some("disk full".to_owned())),
        ] {
            assert_eq!(
                launch_autosave_status(&status, Some(AutosaveSectionLabel::CommandArguments)),
                status
            );
        }
    }
}
