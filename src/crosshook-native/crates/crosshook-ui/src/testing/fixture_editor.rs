//! A deterministic profile editor for pixel snapshots and examples: the real
//! [`ProfileEditorView`] over a port that answers every call from fixed data
//! and writes nothing. No store, no Steam install and no network is read.

use std::future::ready;

use crate::bridge::{
    LocalFuture, ProfileEditorEffects, ProfileEditorPort, ProfileEditorTestProfile,
    UnavailableChooser,
};
use crate::screens::profiles::editor::ProfileEditorView;
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    empty_profile, ArtKind, AutoPopulateResult, EditorContext, OpenTarget, ProtonInstallOption,
    ProtonMatchStatus, ProtonSuggestion, SteamMetadataLookupResult, SteamMetadataLookupState,
    TrainerTypeOption, UmuPreference,
};
use crosshook_view_model::ServiceError;
use gpui::{App, AppContext as _, Entity, Window};
use std::rc::Rc;

/// The name of the profile [`fixture_editor`] opens.
pub const FIXTURE_PROFILE: &str = "Alpha Quest";

/// The fixed profile of [`fixture_editor`]: a saved `proton_run` game with a
/// trainer, as a user's library card would hold.
pub fn fixture_profile() -> ProfileEditorTestProfile {
    let mut profile = empty_profile();
    profile.game.name = "Alpha Quest".to_owned();
    profile.game.executable_path = "/home/gamer/Games/Alpha Quest/AlphaQuest.exe".to_owned();
    profile.runtime.working_directory = "/home/gamer/Games/Alpha Quest".to_owned();
    profile.runtime.prefix_path =
        "/home/gamer/.local/share/Steam/steamapps/compatdata/1245620/pfx".to_owned();
    profile.runtime.proton_path =
        "/home/gamer/.local/share/Steam/compatibilitytools.d/GE-Proton10-4".to_owned();
    profile.runtime.steam_app_id = "1245620".to_owned();
    profile.steam.launcher.display_name = "Alpha Quest".to_owned();
    profile.trainer.path = "/home/gamer/Trainers/AlphaQuest/trainer.exe".to_owned();
    profile
}

fn unused() -> ServiceError {
    ServiceError::new(
        crosshook_view_model::ServiceErrorKind::Internal,
        "the fixture editor does not run this call",
    )
}

/// Answers every effect at once from [`fixture_profile`].
struct FixedPort;

impl ProfileEditorPort for FixedPort {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        Box::pin(ready(Ok(EditorContext {
            configured_steam_client_install_path: String::new(),
            discovered_steam_client_path: "/home/gamer/.local/share/Steam".to_owned(),
            has_writable_proton_install_root: true,
            trainer_types: vec![TrainerTypeOption {
                id: "fling".to_owned(),
                display_name: "FLiNG Trainer".to_owned(),
                requires_network: false,
            }],
            trainer_types_error: None,
            global_umu_preference: UmuPreference::Auto,
            offline_mode: false,
            has_steamgriddb_api_key: false,
            profile_names: vec!["Alpha Quest".to_owned(), "Beta Racer".to_owned()],
        })))
    }

    fn load_profile(
        &self,
        name: String,
    ) -> LocalFuture<Result<ProfileEditorTestProfile, ServiceError>> {
        Box::pin(ready(if name == FIXTURE_PROFILE {
            Ok(fixture_profile())
        } else {
            Err(unused())
        }))
    }

    fn list_proton_installs(
        &self,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn auto_populate(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        Box::pin(ready(Err(unused())))
    }

    fn import_art(&self, _: String, _: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        Box::pin(ready(Err(unused())))
    }

    fn fetch_art(
        &self,
        _: String,
        _: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(ready(Ok(None)))
    }

    fn save(
        &self,
        _: String,
        _: ProfileEditorTestProfile,
    ) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Err(unused())))
    }

    fn check_umu_coverage(&self, _: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        Box::pin(ready(Ok(CsvCoverage::Found)))
    }

    fn fetch_game_metadata(
        &self,
        _: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        // No details, as an unreachable store: the metadata bar hides.
        Box::pin(ready(Ok(SteamMetadataLookupResult {
            state: SteamMetadataLookupState::Unavailable,
            ..Default::default()
        })))
    }

    fn proton_suggestion(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        Box::pin(ready(Ok(ProtonSuggestion {
            status: ProtonMatchStatus::Unknown,
            ..Default::default()
        })))
    }

    fn install_proton_version(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Err(unused())))
    }
}

/// Builds the real editor on [`fixture_profile`], already loading it. The
/// caller renders until the load settles (one `run_until_parked`).
pub fn fixture_editor() -> impl FnOnce(&mut Window, &mut App) -> Entity<ProfileEditorView> {
    |window, cx| {
        let runner = ProfileEditorEffects::runner(FixedPort, Rc::new(UnavailableChooser));
        cx.new(|cx| {
            let mut view = ProfileEditorView::new(runner, window, cx);
            view.open(OpenTarget::Existing(FIXTURE_PROFILE.to_owned()), cx);
            view
        })
    }
}
