//! The production profile editor port over a fixture app, with the lookups that would read the
//! developer's machine (the Steam install, Proton discovery, the network) answered locally.
//! Profile loads, art and **saves** go to the fixture stores, so a test sees the real
//! `ProfileWriter` result without depending on the host it runs on.

use std::future::ready;
use std::rc::Rc;

use crate::bridge::fixture::FixtureApp;
use crate::bridge::{
    AppProfileEditor, LocalFuture, ProfileEditorEffects, ProfileEditorPort, ProfileEditorRuntime,
    ProfileEditorTestProfile as GameProfile, UnavailableChooser,
};
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    ArtKind, AutoPopulateResult, EditorContext, ProtonInstallOption, ProtonMatchStatus,
    ProtonSuggestion, SteamMetadataLookupResult, SteamMetadataLookupState, UmuPreference,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

/// A creating editor runner (as the onboarding wizard's host builds) whose saves reach
/// `fixture`'s stores and whose advisory lookups need nothing from the host.
pub fn isolated_editor_runner(fixture: &FixtureApp) -> Rc<dyn ProfileEditorRuntime> {
    ProfileEditorEffects::creating_runner(
        Isolated(AppProfileEditor::for_fixture(fixture)),
        Rc::new(UnavailableChooser),
    )
}

/// The install review's editor factory over `fixture`: a reviewing editor
/// seeded with the review base, with the same local lookups.
pub fn isolated_review_factory(fixture: &FixtureApp) -> crate::bridge::ReviewEditorFactory {
    let editor = AppProfileEditor::for_fixture(fixture);
    Rc::new(move |profile, name, _| {
        crate::bridge::seeded_review_editor(
            Isolated(editor.clone()),
            Rc::new(UnavailableChooser),
            profile,
            name,
        )
    })
}

struct Isolated(AppProfileEditor);

impl ProfileEditorPort for Isolated {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        Box::pin(ready(Ok(EditorContext {
            configured_steam_client_install_path: String::new(),
            discovered_steam_client_path: "/fixture/steam".to_owned(),
            has_writable_proton_install_root: true,
            trainer_types: Vec::new(),
            trainer_types_error: None,
            global_umu_preference: UmuPreference::Auto,
            offline_mode: true,
            has_steamgriddb_api_key: false,
            profile_names: Vec::new(),
        })))
    }

    fn load_profile(&self, name: String) -> LocalFuture<Result<GameProfile, ServiceError>> {
        self.0.load_profile(name)
    }

    fn list_proton_installs(
        &self,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn auto_populate(
        &self,
        game_path: String,
        root: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        self.0.auto_populate(game_path, root)
    }

    fn import_art(&self, path: String, kind: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        self.0.import_art(path, kind)
    }

    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.0.fetch_art(app_id, kind)
    }

    fn save(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.0.save(name, profile)
    }

    fn create(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.0.create(name, profile)
    }

    fn check_umu_coverage(&self, _: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        Box::pin(ready(Ok(CsvCoverage::Found)))
    }

    fn fetch_game_metadata(
        &self,
        _: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        Box::pin(ready(Ok(SteamMetadataLookupResult {
            state: SteamMetadataLookupState::Unavailable,
            ..SteamMetadataLookupResult::default()
        })))
    }

    fn proton_suggestion(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        Box::pin(ready(Ok(ProtonSuggestion {
            status: ProtonMatchStatus::Unknown,
            ..ProtonSuggestion::default()
        })))
    }

    fn install_proton_version(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "unused",
        ))))
    }
}
