//! The wizard's stage model: order, skip rule, titles, step numbering and the
//! footer labels.
//!
//! Port of Classic `wizardSteps.ts`, the stage order and skip rule of
//! `useOnboarding.ts` (`STAGE_SEQUENCE`, `advanceOrSkip`, `goBack`) and the
//! footer labels of `OnboardingWizardFooter.tsx`. Pure data, runtime-only.

use crate::launch::LaunchMethod;
use crate::profile::editor::{EditorSection, ProfileField};

/// One stage of the onboarding wizard, in Classic's sequence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OnboardingStage {
    /// Profile name, game name and executable, and the runner method.
    #[default]
    IdentityGame,
    /// The runner method's runtime fields.
    Runtime,
    /// Trainer fields (skipped for `native`).
    Trainer,
    /// Art paths.
    Media,
    /// Required fields, readiness checks and the save.
    Review,
}

impl OnboardingStage {
    /// Every stage, in sequence order.
    pub const ALL: [Self; 5] = [
        Self::IdentityGame,
        Self::Runtime,
        Self::Trainer,
        Self::Media,
        Self::Review,
    ];

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|stage| *stage == self)
            .unwrap_or_default()
    }

    /// The stage after this one. A native launch has no trainer, so it skips
    /// [`Self::Trainer`]; [`Self::Review`] stays where it is.
    pub fn next(self, method: LaunchMethod) -> Self {
        let mut index = self.index() + 1;
        if Self::ALL.get(index) == Some(&Self::Trainer) && method == LaunchMethod::Native {
            index += 1;
        }
        Self::ALL.get(index).copied().unwrap_or(self)
    }

    /// Whether the stage exists for `method`: only the trainer stage is
    /// skipped (for `native`).
    pub fn available(self, method: LaunchMethod) -> bool {
        self != Self::Trainer || method != LaunchMethod::Native
    }

    /// The editing stage that shows `section`.
    pub fn for_section(section: EditorSection) -> Self {
        match section {
            EditorSection::Identity => Self::IdentityGame,
            EditorSection::Runtime => Self::Runtime,
            EditorSection::Trainer => Self::Trainer,
            EditorSection::Media => Self::Media,
        }
    }

    /// The editing stage that shows `field`.
    pub fn for_field(field: ProfileField) -> Self {
        Self::for_section(field.section())
    }

    /// The stage before this one, skipping [`Self::Trainer`] for a native
    /// launch; [`Self::IdentityGame`] stays where it is.
    pub fn back(self, method: LaunchMethod) -> Self {
        let Some(mut index) = self.index().checked_sub(1) else {
            return self;
        };
        if Self::ALL.get(index) == Some(&Self::Trainer) && method == LaunchMethod::Native {
            let Some(skipped) = index.checked_sub(1) else {
                return self;
            };
            index = skipped;
        }
        Self::ALL[index]
    }

    /// The heading shown for the stage.
    pub fn title(self) -> &'static str {
        match self {
            Self::IdentityGame => "Identity & Game",
            Self::Runtime => "Runtime",
            Self::Trainer => "Trainer",
            Self::Media => "Media",
            Self::Review => "Review & Save",
        }
    }

    /// The 1-based step number shown in the eyebrow. A native launch has no
    /// trainer step, which shifts the later stages down by one.
    pub fn step_number(self, method: LaunchMethod) -> u8 {
        let native = method == LaunchMethod::Native;
        match self {
            Self::IdentityGame => 1,
            Self::Runtime => 2,
            Self::Trainer => 3,
            Self::Media if native => 3,
            Self::Media => 4,
            Self::Review if native => 4,
            Self::Review => 5,
        }
    }

    /// The number of visible steps: 4 for `native`, 5 otherwise.
    pub fn step_count(method: LaunchMethod) -> u8 {
        if method == LaunchMethod::Native {
            4
        } else {
            5
        }
    }

    /// The eyebrow above the title: `Step N of M`.
    pub fn eyebrow(self, method: LaunchMethod) -> String {
        format!(
            "Step {} of {}",
            self.step_number(method),
            Self::step_count(method)
        )
    }

    /// The profile editor section whose fields the stage shows; the review
    /// stage shows none.
    pub fn editor_section(self) -> Option<EditorSection> {
        match self {
            Self::IdentityGame => Some(EditorSection::Identity),
            Self::Runtime => Some(EditorSection::Runtime),
            Self::Trainer => Some(EditorSection::Trainer),
            Self::Media => Some(EditorSection::Media),
            Self::Review => None,
        }
    }

    /// Whether the footer shows a Next button (the four editing stages).
    pub fn has_next(self) -> bool {
        self.editor_section().is_some()
    }

    /// Whether the footer shows a Back button (not on the first stage).
    pub fn has_back(self) -> bool {
        self != Self::IdentityGame
    }

    /// The confirm action's label (Classic's controller-prompt label).
    pub fn confirm_label(self) -> &'static str {
        match self {
            Self::Review => super::SAVE_PROFILE_LABEL,
            _ => "Next",
        }
    }

    /// The back action's label: the first stage skips the whole setup.
    pub fn back_label(self) -> &'static str {
        match self {
            Self::IdentityGame => "Skip Setup",
            _ => "Back",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LaunchMethod::{Native, ProtonRun, SteamApplaunch};
    use OnboardingStage as S;

    #[test]
    fn non_native_methods_walk_every_stage_both_ways() {
        for method in [ProtonRun, SteamApplaunch] {
            let mut forward = vec![S::IdentityGame];
            while forward.last() != Some(&S::Review) {
                forward.push(forward.last().unwrap().next(method));
            }
            assert_eq!(forward, S::ALL);
            let mut stage = S::Review;
            for expected in S::ALL.iter().rev().skip(1) {
                stage = stage.back(method);
                assert_eq!(stage, *expected);
            }
        }
    }

    #[test]
    fn native_skips_the_trainer_both_ways() {
        assert_eq!(S::Runtime.next(Native), S::Media);
        assert_eq!(S::Media.back(Native), S::Runtime);
        assert_eq!(S::IdentityGame.next(Native), S::Runtime);
        assert_eq!(S::Review.back(Native), S::Media);
    }

    #[test]
    fn the_ends_clamp() {
        for method in [ProtonRun, SteamApplaunch, Native] {
            assert_eq!(S::IdentityGame.back(method), S::IdentityGame);
            assert_eq!(S::Review.next(method), S::Review);
        }
    }

    #[test]
    fn titles_are_verbatim() {
        let titles: Vec<_> = S::ALL.iter().map(|stage| stage.title()).collect();
        assert_eq!(
            titles,
            [
                "Identity & Game",
                "Runtime",
                "Trainer",
                "Media",
                "Review & Save"
            ]
        );
    }

    #[test]
    fn step_numbers_and_counts_follow_the_method() {
        let numbers = |method| -> Vec<_> {
            S::ALL
                .iter()
                .map(|stage| stage.step_number(method))
                .collect()
        };
        assert_eq!(numbers(ProtonRun), [1, 2, 3, 4, 5]);
        assert_eq!(numbers(SteamApplaunch), [1, 2, 3, 4, 5]);
        assert_eq!(numbers(Native), [1, 2, 3, 3, 4]);
        assert_eq!(S::step_count(Native), 4);
        assert_eq!(S::step_count(ProtonRun), 5);
        assert_eq!(S::step_count(SteamApplaunch), 5);
    }

    #[test]
    fn eyebrows_match_classic() {
        assert_eq!(S::IdentityGame.eyebrow(ProtonRun), "Step 1 of 5");
        assert_eq!(S::Review.eyebrow(Native), "Step 4 of 4");
        assert_eq!(S::Media.eyebrow(Native), "Step 3 of 4");
        assert_eq!(S::Review.eyebrow(ProtonRun), "Step 5 of 5");
    }

    #[test]
    fn editor_sections_map_the_editing_stages() {
        let sections: Vec<_> = S::ALL.iter().map(|stage| stage.editor_section()).collect();
        assert_eq!(
            sections,
            [
                Some(EditorSection::Identity),
                Some(EditorSection::Runtime),
                Some(EditorSection::Trainer),
                Some(EditorSection::Media),
                None
            ]
        );
    }

    #[test]
    fn a_field_belongs_to_the_stage_of_its_section() {
        assert_eq!(S::for_field(ProfileField::ProfileName), S::IdentityGame);
        assert_eq!(S::for_field(ProfileField::ExecutablePath), S::IdentityGame);
        assert_eq!(S::for_field(ProfileField::LaunchMethod), S::Runtime);
        assert_eq!(S::for_field(ProfileField::RuntimeProtonPath), S::Runtime);
        assert_eq!(S::for_field(ProfileField::TrainerPath), S::Trainer);
        assert_eq!(S::for_field(ProfileField::CoverArtPath), S::Media);
        for section in EditorSection::ALL {
            assert_eq!(S::for_section(*section).editor_section(), Some(*section));
        }
    }

    #[test]
    fn only_the_trainer_stage_is_unavailable_and_only_for_native() {
        for stage in S::ALL {
            assert!(stage.available(ProtonRun) && stage.available(SteamApplaunch));
            assert_eq!(stage.available(Native), stage != S::Trainer);
        }
    }

    #[test]
    fn footer_labels_and_buttons_match_classic() {
        let confirm: Vec<_> = S::ALL.iter().map(|stage| stage.confirm_label()).collect();
        assert_eq!(confirm, ["Next", "Next", "Next", "Next", "Save Profile"]);
        assert_eq!(S::IdentityGame.back_label(), "Skip Setup");
        assert_eq!(S::Review.back_label(), "Back");
        assert!(!S::IdentityGame.has_back());
        assert!(S::Runtime.has_back() && S::Review.has_back());
        assert!(S::Media.has_next() && !S::Review.has_next());
    }
}
