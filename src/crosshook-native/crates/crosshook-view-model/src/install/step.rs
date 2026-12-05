//! The Install form's step sub-tabs (Classic `InstallGamePanel`'s
//! `INSTALL_FLOW_TAB_LABELS` and its `DashboardPanelSection` headers).
//!
//! Steps never gate each other: every step is selectable at any time and
//! the footer actions stay outside them. The Trainer step is hidden for a
//! native launch (Classic's `launchMethod !== 'native'`), and its
//! neighbours renumber. The selected step is runtime-only and not part of
//! navigation history (Classic keeps it in component state).

use super::validation::InstallField;

/// One step of the Install form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InstallStep {
    /// Profile name, game name and runner.
    #[default]
    Identity,
    /// Proton, prefix and the working directory.
    Runtime,
    /// The trainer executable.
    Trainer,
    /// Art and launcher icon.
    Media,
    /// Installer media, launch preset, environment and the final executable.
    InstallerReview,
}

impl InstallStep {
    /// Every step, in Classic's order.
    pub const ALL: [Self; 5] = [
        Self::Identity,
        Self::Runtime,
        Self::Trainer,
        Self::Media,
        Self::InstallerReview,
    ];

    /// The tab label (Classic `INSTALL_FLOW_TAB_LABELS`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Identity => "Identity & Game",
            Self::Runtime => "Runtime",
            Self::Trainer => "Trainer",
            Self::Media => "Media",
            Self::InstallerReview => "Installer & Review",
        }
    }

    /// The step header's summary line.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Identity => "Name the profile and set the game executable path.",
            Self::Runtime => "Choose the Proton version and Wine prefix for this install.",
            Self::Trainer => "Optionally attach a trainer executable to launch alongside the game.",
            Self::Media => "Set cover art and background images for the library card.",
            Self::InstallerReview => {
                "Pick the installer media, apply launch presets, and run the install."
            }
        }
    }

    /// Stable id (focus ids and tests).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Runtime => "runtime",
            Self::Trainer => "trainer",
            Self::Media => "media",
            Self::InstallerReview => "installer_review",
        }
    }

    /// The step that draws `field`.
    #[must_use]
    pub const fn of(field: InstallField) -> Self {
        match field {
            InstallField::ProfileName | InstallField::DisplayName | InstallField::RunnerMethod => {
                Self::Identity
            }
            InstallField::ProtonPath
            | InstallField::PrefixPath
            | InstallField::SteamAppId
            | InstallField::WorkingDirectory => Self::Runtime,
            InstallField::TrainerPath => Self::Trainer,
            InstallField::LauncherIconPath
            | InstallField::CustomCoverArtPath
            | InstallField::CustomPortraitArtPath
            | InstallField::CustomBackgroundArtPath => Self::Media,
            InstallField::InstallerPath | InstallField::InstalledGameExecutablePath => {
                Self::InstallerReview
            }
        }
    }

    /// The steps shown for a launch method: Trainer is left out for a
    /// native launch.
    #[must_use]
    pub fn visible(native: bool) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|step| !(native && *step == Self::Trainer))
            .collect()
    }

    /// The header eyebrow, `Step N`, numbered among `visible`.
    #[must_use]
    pub fn eyebrow(self, visible: &[Self]) -> String {
        let number = visible
            .iter()
            .position(|step| *step == self)
            .map_or(0, |i| i + 1);
        format!("Step {number}")
    }

    /// The step to show when `self` is no longer visible (Classic's
    /// fallback: Trainer goes to Media, anything else to Identity).
    #[must_use]
    pub fn shown(self, visible: &[Self]) -> Self {
        if visible.contains(&self) {
            self
        } else if self == Self::Trainer && visible.contains(&Self::Media) {
            Self::Media
        } else {
            Self::Identity
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_ordered_labelled_and_numbered_like_classic() {
        assert_eq!(InstallStep::default(), InstallStep::Identity);
        let labels: Vec<_> = InstallStep::ALL.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            [
                "Identity & Game",
                "Runtime",
                "Trainer",
                "Media",
                "Installer & Review"
            ]
        );
        let all = InstallStep::visible(false);
        assert_eq!(all, InstallStep::ALL);
        assert_eq!(InstallStep::InstallerReview.eyebrow(&all), "Step 5");
        assert!(InstallStep::Runtime
            .summary()
            .starts_with("Choose the Proton version"));
    }

    #[test]
    fn a_native_launch_hides_trainer_and_renumbers_and_falls_back() {
        let native = InstallStep::visible(true);
        assert!(!native.contains(&InstallStep::Trainer));
        assert_eq!(InstallStep::Media.eyebrow(&native), "Step 3");
        assert_eq!(InstallStep::InstallerReview.eyebrow(&native), "Step 4");
        assert_eq!(InstallStep::Trainer.shown(&native), InstallStep::Media);
        assert_eq!(InstallStep::Runtime.shown(&native), InstallStep::Runtime);
        assert_eq!(InstallStep::Trainer.shown(&[]), InstallStep::Identity);
        let ids: std::collections::HashSet<_> = InstallStep::ALL.iter().map(|s| s.id()).collect();
        // Every field has a step; Trainer holds only the trainer path.
        for field in InstallField::ALL {
            let step = InstallStep::of(field);
            assert_eq!(
                step == InstallStep::Trainer,
                field == InstallField::TrainerPath
            );
        }
        assert_eq!(
            InstallStep::of(InstallField::WorkingDirectory),
            InstallStep::Runtime
        );
        assert_eq!(
            InstallStep::of(InstallField::InstalledGameExecutablePath),
            InstallStep::InstallerReview
        );
        assert_eq!(ids.len(), 5);
    }
}
