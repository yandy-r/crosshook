//! The install review's profile handling: the generated profile the
//! installer produced (opaque to views), the review base Classic builds
//! from the form's draft and that result (`mergeInstallGameResultIntoDraft`),
//! the draft's two fields written back for the save, and the save itself
//! through the profile editor port (`ProfileWriter`, which validates and
//! trims the name and normalizes the profile — never `ProfileStore`).

use crosshook_core::install::InstallGameRequest;
use crosshook_core::profile::{GameProfile, LaunchOptimizationsSection};
use crosshook_view_model::install::launch_draft::InstallLaunch;
use crosshook_view_model::install::review::{
    apply_review_draft as write_draft, merge_install_game_result_into_draft as merge,
};
use crosshook_view_model::install::{InstallGameForm, ReviewDraft};
use crosshook_view_model::ServiceError;

use super::super::call::LocalFuture;
use super::super::{AppProfileEditor, ProfileEditorPort, Session};

/// The profile an installer generated ([`super::InstalledGame`]). Opaque to
/// views: only the bridge reads it, when the review is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewProfile(pub(super) GameProfile);

impl ReviewProfile {
    /// The profile being reviewed (test assertions).
    #[cfg(any(test, feature = "test-support"))]
    pub fn game_profile(&self) -> &GameProfile {
        &self.0
    }
}

/// The profile an installer generated. Opaque to views: only the bridge
/// reads it, when a review is opened.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedProfile(pub(super) GameProfile);

impl GeneratedProfile {
    /// A generated profile for a fake-port test: the defaults with the
    /// confirmed final executable and its working directory.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(executable_path: &str, working_directory: &str) -> Self {
        let mut profile = GameProfile::default();
        profile.game.name = "Installed Game".to_owned();
        profile.game.executable_path = executable_path.to_owned();
        profile.runtime.working_directory = working_directory.to_owned();
        profile.launch.method = "proton_run".to_owned();
        Self(profile)
    }
}

/// The review base: the form's draft (`current`) merged with the generated
/// profile (`next`), Classic's `mergeInstallGameResultIntoDraft`. The draft
/// is what the request would save (`reviewable_profile`), so the user's
/// edits to the form since the install — identity, art, trainer — win, and
/// the install's runtime, Steam and confirmed executable apply.
///
/// `launch` is the form's launch draft (preset and custom environment
/// variables, Classic's draft `launch` section); the merge keeps it.
pub fn review_base(
    form: &InstallGameForm,
    launch: &InstallLaunch,
    generated: &GeneratedProfile,
) -> ReviewProfile {
    let request = InstallGameRequest::from(form.clone());
    let prefix = if request.runner_method.trim() == "steam_applaunch" {
        generated.0.steam.compatdata_path.clone()
    } else {
        generated.0.runtime.prefix_path.clone()
    };
    let mut current = request.reviewable_profile(std::path::Path::new(&prefix));
    stamp_launch(&mut current, launch);
    ReviewProfile(merge(&current, &generated.0))
}

/// Writes the launch draft onto `profile`'s launch section.
fn stamp_launch(profile: &mut GameProfile, launch: &InstallLaunch) {
    let section = &mut profile.launch;
    section.active_preset = launch.active_preset.clone();
    section.optimizations.enabled_option_ids = launch.enabled_option_ids.clone();
    section.presets = launch
        .presets
        .iter()
        .map(|(key, ids)| {
            (
                key.clone(),
                LaunchOptimizationsSection {
                    enabled_option_ids: ids.clone(),
                    ..LaunchOptimizationsSection::default()
                },
            )
        })
        .collect();
    section.custom_env_vars = launch.custom_env_vars.clone();
}

/// `base` with the review draft's final executable and working directory
/// written back, for the save.
pub fn apply_review_draft(base: &ReviewProfile, draft: &ReviewDraft) -> ReviewProfile {
    ReviewProfile(write_draft(&base.0, draft))
}

/// The review's save.
pub trait InstallReviewPort: 'static {
    /// Saves `profile` under `name` through `ProfileWriter::save` (name
    /// validation and trimming, normalization, the write).
    fn save(&self, name: String, profile: ReviewProfile) -> LocalFuture<Result<(), ServiceError>>;
}

/// The production save over the profile editor port.
#[derive(Clone)]
pub struct AppInstallReview {
    editor: AppProfileEditor,
}

impl AppInstallReview {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            editor: AppProfileEditor::new(session),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::super::fixture::FixtureApp) -> Self {
        Self {
            editor: AppProfileEditor::for_fixture(fixture),
        }
    }
}

impl InstallReviewPort for AppInstallReview {
    fn save(&self, name: String, profile: ReviewProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.editor.save(name, profile.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_review_base_merges_the_form_over_the_generated_profile() {
        let generated =
            GeneratedProfile::for_test("/pfx/drive_c/Game/Game.exe", "/pfx/drive_c/Game");
        let mut form = InstallGameForm {
            profile_name: "game".to_owned(),
            display_name: "My Game".to_owned(),
            installer_path: "/media/setup.exe".to_owned(),
            runner_method: "proton_run".to_owned(),
            ..InstallGameForm::default()
        };
        form.custom_cover_art_path = "/art/cover.png".to_owned();
        let base = review_base(&form, &InstallLaunch::default(), &generated);
        // The install's executable and the user's identity and art.
        assert_eq!(base.0.game.executable_path, "/pfx/drive_c/Game/Game.exe");
        assert_eq!(base.0.game.name, "My Game");
        assert_eq!(base.0.game.custom_cover_art_path, "/art/cover.png");
        assert_eq!(base.0.runtime.working_directory, "/pfx/drive_c/Game");
        assert_eq!(base.0.launch.method, "proton_run");
        // The draft's two fields are written back for the save.
        let saved = apply_review_draft(
            &base,
            &ReviewDraft {
                executable_path: "/pfx/drive_c/Other/Play.exe".to_owned(),
                working_directory: "/pfx/drive_c/Other".to_owned(),
            },
        );
        assert_eq!(saved.0.game.executable_path, "/pfx/drive_c/Other/Play.exe");
        assert_eq!(saved.0.runtime.working_directory, "/pfx/drive_c/Other");
        assert_eq!(saved.0.game.name, "My Game");
        assert_eq!(base.0.game.executable_path, "/pfx/drive_c/Game/Game.exe");
    }

    #[test]
    fn the_launch_draft_lands_on_the_reviewed_profile() {
        let generated = GeneratedProfile::for_test("/pfx/Game.exe", "/pfx");
        let form = InstallGameForm {
            runner_method: "proton_run".to_owned(),
            ..InstallGameForm::default()
        };
        let launch = InstallLaunch {
            active_preset: "bundled/nvidia_perf".to_owned(),
            enabled_option_ids: vec!["nvapi".to_owned()],
            presets: [("bundled/nvidia_perf".to_owned(), vec!["nvapi".to_owned()])].into(),
            custom_env_vars: [("DXVK_HUD".to_owned(), "1".to_owned())].into(),
        };
        let base = review_base(&form, &launch, &generated);
        let saved = &base.0.launch;
        assert_eq!(saved.active_preset, "bundled/nvidia_perf");
        assert_eq!(saved.optimizations.enabled_option_ids, ["nvapi"]);
        assert_eq!(
            saved.presets["bundled/nvidia_perf"].enabled_option_ids,
            ["nvapi"]
        );
        assert_eq!(saved.custom_env_vars["DXVK_HUD"], "1");
        // The method still comes from the install.
        assert_eq!(saved.method, "proton_run");
    }

    #[test]
    fn a_steam_applaunch_review_uses_the_compatdata_path() {
        let mut generated = GeneratedProfile::for_test("/pfx/Game.exe", "/pfx");
        generated.0.launch.method = "steam_applaunch".to_owned();
        generated.0.steam.compatdata_path = "/steam/compatdata/123".to_owned();
        generated.0.steam.proton_path = "/steam/proton".to_owned();
        generated.0.steam.app_id = "123".to_owned();
        let form = InstallGameForm {
            runner_method: "steam_applaunch".to_owned(),
            ..InstallGameForm::default()
        };
        let base = review_base(&form, &InstallLaunch::default(), &generated);
        assert_eq!(base.0.steam.compatdata_path, "/steam/compatdata/123");
        assert_eq!(base.0.steam.proton_path, "/steam/proton");
        assert_eq!(base.0.steam.app_id, "123");
        assert!(base.0.runtime.prefix_path.is_empty());
    }
}
