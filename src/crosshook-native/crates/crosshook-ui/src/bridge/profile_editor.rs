//! Profile editor effects: loading, saving, Proton discovery, Steam
//! auto-populate and the file chooser.
//!
//! [`ProfileEditorEffects`] answers every `EditorEffect` through a
//! [`ProfileEditorPort`]; [`AppProfileEditor`] is the production port over
//! `crosshook-app`, and tests inject their own. Views hold a
//! [`ProfileEditorModel`] and never see the backend profile inside
//! [`ProfileBase`].
//!
//! - **Load** matches Classic's `profile_load` (no collection) followed by
//!   `normalizeProfileForEdit`, so the editor starts from the same profile
//!   Classic edits.
//! - **Save** applies the changed draft fields onto the loaded profile
//!   (`apply_draft`) and calls `ProfileWriter::save`, which validates the name
//!   and Steam App ID, normalizes and writes. Like Classic, a new profile
//!   saved under an existing name replaces it (`ProfileWriter::save` upserts);
//!   the overwrite review is YAN-887. Byte-identical with Classic for
//!   the same edits (see the `profile_editor` behavior tests). An editor
//!   that must never replace a profile (the onboarding wizard) is run by
//!   [`ProfileEditorEffects::creating_runner`], which saves a new profile
//!   through [`ProfileEditorPort::create`]: that refuses an existing name.
//!   A new profile saved with a launch draft (`EditorIntent::SaveWithLaunch`,
//!   the onboarding wizard's preset and custom environment variables) gets
//!   it stamped on its launch section first (`launch_draft::stamp_launch_draft`,
//!   shared with the install review).
//! - **File chooser.** The shared [`FileChooser`] returns host-normalized
//!   paths from the desktop portal, for existing fields and art imports. A
//!   missing portal leaves typed-path editing available.
//! - **Hints** (YAN-2690, `extras`): the umu coverage check, the Steam
//!   metadata lookup, the community runtime suggestion and its install run
//!   on the app runtime like every other call, never per keystroke (the
//!   view-model asks on load, on blur and on commit-style edits, memoized).
//!   Core's answers convert here through the view-model's `From`
//!   implementations; a failed suggestion lookup goes back as `Err`, which
//!   the view-model hides, and a failed install as the error its banner
//!   shows. The editor context also lists the profile names once for the
//!   Profile Name suggestions; a failed listing only costs the suggestions.

mod app;
mod art;
mod extras;

pub(super) use app::load_for_edit;
use app::resolve_steam_client_path;
pub use app::AppProfileEditor;
pub use art::{ProfileEditorArtHost, ProfileEditorRuntime};

use std::rc::Rc;

use crosshook_core::profile::GameProfile;
use crosshook_view_model::launch::options::CapabilityStatus;
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    apply_draft, empty_profile, ArtKind, AutoPopulateResult, EditorContext, EditorEffect,
    EditorIntent, LoadedProfile, ProfileDraft, ProfileEditor, ProtonInstallOption,
    ProtonSuggestion, SteamClientPathInput, SteamMetadataLookupResult, TrainerGamescopeDisplay,
};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::launch_draft::stamp_launch_draft;
use super::FileChooser;
use crate::platform::links::ExternalLinks;

/// The loaded backend profile the editor carries from load to save. Opaque
/// to views.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileBase(pub(super) GameProfile);

impl ProfileBase {
    /// Creates the opaque backend carrier for an editor fixture.
    #[cfg(feature = "test-support")]
    pub fn new_for_test(profile: GameProfile) -> Self {
        Self(profile)
    }
}

/// Type-only profile fixture input for the editor's bridge-port fake. This
/// alias exists only with test-support and exposes no app/core operation.
#[cfg(feature = "test-support")]
pub type ProfileEditorTestProfile = GameProfile;

/// The trainer gamescope config the editor's panel shows and whether it is
/// generated from the game config: core's
/// `LaunchSection::resolved_trainer_gamescope` over the draft's trainer and
/// game configs (Classic `resolveTrainerGamescopeForDisplay`). Pure; runs on
/// the UI thread.
pub fn trainer_gamescope_display(draft: &ProfileDraft) -> TrainerGamescopeDisplay {
    crosshook_view_model::profile::editor::trainer_gamescope_display(&draft.trainer)
}

/// The editor view-model as views hold it.
pub type ProfileEditorModel = ProfileEditor<ProfileBase>;
/// An editor intent as views send it.
pub type ProfileEditorIntent = EditorIntent<ProfileBase>;

/// The service calls the editor needs. Every future resolves off the
/// foreground thread's critical path.
pub trait ProfileEditorPort: 'static {
    /// Steam client availability, trainer catalog and global umu default.
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>>;
    /// `name` as Classic's editor loads it.
    fn load_profile(&self, name: String) -> LocalFuture<Result<GameProfile, ServiceError>>;
    /// Detected Proton installs under the backend-resolved Steam client path.
    fn list_proton_installs(
        &self,
        path: SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>>;
    /// Steam auto-populate scan.
    fn auto_populate(
        &self,
        game_path: String,
        steam_client_path: SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>>;
    /// Imports one picked image into the managed media directory.
    fn import_art(
        &self,
        source_path: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<String, ServiceError>>;
    /// Cache-first art lookup; offline/keyless policy stays in the service.
    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>>;
    /// Full save through `ProfileWriter`.
    fn save(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>>;
    /// Like [`Self::save`] for a profile that has never been saved, but
    /// refuses a name a saved profile already has (a `Validation` error on
    /// the `profile` field) instead of replacing it. Used by
    /// [`ProfileEditorEffects::creating_runner`]. A port with no store to
    /// check keeps this default, which is [`Self::save`].
    fn create(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.save(name, profile)
    }
    /// Whether the umu database lists `app_id` (a local CSV read).
    fn check_umu_coverage(&self, app_id: String) -> LocalFuture<Result<CsvCoverage, ServiceError>>;
    /// Steam Store details of `app_id`, cache first as the service decides.
    fn fetch_game_metadata(
        &self,
        app_id: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>>;
    /// The community Proton suggestion for `game_name` under the resolved path.
    fn proton_suggestion(
        &self,
        game_name: String,
        steam_client_path: SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>>;
    /// Installs Proton `version` into the backend's trusted install root
    /// through the legacy supervised install (waits for it to finish).
    fn install_proton_version(&self, version: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Production art adapters; path-only test ports may use the default.
    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        None
    }
    /// The host capabilities from the cached readiness snapshot; a port
    /// without a backend has none.
    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        art::no_capabilities()
    }
    /// The portal links "Open docs" goes through; `None` hides the action.
    fn external_links(&self) -> Option<Rc<dyn ExternalLinks>> {
        None
    }
}

/// Runs editor effects through a port and a file chooser.
pub struct ProfileEditorEffects<P> {
    port: Rc<P>,
    chooser: Rc<dyn FileChooser>,
    art: Option<ProfileEditorArtHost>,
    /// A new profile's save goes through [`ProfileEditorPort::create`].
    refuse_overwrite: bool,
    reviewed_seed: Option<Box<LoadedProfile<ProfileBase>>>,
}

impl<P: ProfileEditorPort> ProfileEditorEffects<P> {
    /// Wraps `port` and `chooser`, ready for [`super::dispatch`].
    pub fn runner(port: P, chooser: Rc<dyn FileChooser>) -> Rc<dyn ProfileEditorRuntime> {
        Self::build(port, chooser, false)
    }

    /// Like [`Self::runner`] for an editor that only creates profiles (the
    /// onboarding wizard): saving a new profile under the name of a saved one
    /// is refused instead of replacing it. Saves of an opened profile are
    /// unchanged. The Profiles screen keeps [`Self::runner`], whose overwrite
    /// review (YAN-887) lets the user confirm a replacement.
    pub fn creating_runner(port: P, chooser: Rc<dyn FileChooser>) -> Rc<dyn ProfileEditorRuntime> {
        Self::build(port, chooser, true)
    }

    pub(crate) fn reviewing_runner(
        port: P,
        chooser: Rc<dyn FileChooser>,
        seed: LoadedProfile<ProfileBase>,
    ) -> Rc<dyn ProfileEditorRuntime> {
        let art = port.art_host();
        Rc::new(Self {
            port: Rc::new(port),
            chooser,
            art,
            refuse_overwrite: true,
            reviewed_seed: Some(Box::new(seed)),
        })
    }

    fn build(
        port: P,
        chooser: Rc<dyn FileChooser>,
        refuse_overwrite: bool,
    ) -> Rc<dyn ProfileEditorRuntime> {
        let port = Rc::new(port);
        let art = port.art_host();
        Rc::new(Self {
            port,
            chooser,
            art,
            refuse_overwrite,
            reviewed_seed: None,
        })
    }
}

pub(super) fn loaded(
    name: Option<String>,
    profile: GameProfile,
) -> Box<LoadedProfile<ProfileBase>> {
    let draft = ProfileDraft::from_profile(&profile, name.as_deref().unwrap_or_default());
    Box::new(LoadedProfile {
        name,
        base: ProfileBase(profile),
        draft,
    })
}

impl<P: ProfileEditorPort> EffectRunner<ProfileEditorModel> for ProfileEditorEffects<P> {
    fn run(&self, effect: EditorEffect<ProfileBase>) -> LocalFuture<Option<ProfileEditorIntent>> {
        use EditorEffect as E;
        use EditorIntent as I;
        match effect {
            E::LoadContext => {
                let load = self.port.load_context();
                Box::pin(async move { Some(I::ContextLoaded(load.await)) })
            }
            E::LoadProfile { request, name } => {
                let load = self.port.load_profile(name.clone());
                Box::pin(async move {
                    let result = load.await.map(|profile| loaded(Some(name), profile));
                    Some(I::Loaded { request, result })
                })
            }
            E::CreateProfile { request } => Box::pin(std::future::ready(Some(I::Loaded {
                request,
                result: Ok(self
                    .reviewed_seed
                    .clone()
                    .unwrap_or_else(|| loaded(None, empty_profile()))),
            }))),
            E::ListProtonInstalls {
                request,
                steam_client_path,
            } => {
                let list = self.port.list_proton_installs(steam_client_path);
                Box::pin(async move {
                    Some(I::ProtonInstallsLoaded {
                        request,
                        result: list.await,
                    })
                })
            }
            E::AutoPopulate {
                request,
                game_path,
                steam_client_path,
            } => {
                let scan = self.port.auto_populate(game_path, steam_client_path);
                Box::pin(async move {
                    Some(I::AutoPopulated {
                        request,
                        result: scan.await,
                    })
                })
            }
            E::PickPath {
                request,
                field,
                spec,
            } => {
                let chosen = self.chooser.choose(spec);
                Box::pin(async move {
                    Some(I::PathPicked {
                        request,
                        field,
                        result: chosen.await,
                    })
                })
            }
            E::ImportArt {
                request,
                field,
                spec,
            } => {
                let chosen = self.chooser.choose(spec);
                let port = self.port.clone();
                Box::pin(async move {
                    let result = match chosen.await {
                        Ok(Some(path)) => {
                            let kind = field.art_kind().expect("media import field");
                            port.import_art(path, kind).await.map(Some)
                        }
                        Ok(None) => Ok(None),
                        Err(error) => Err(error),
                    };
                    Some(I::ArtImported {
                        request,
                        field,
                        result,
                    })
                })
            }
            E::FetchArt {
                request,
                field,
                app_id,
            } => {
                let kind = field.art_kind().expect("media fetch field");
                let fetch = self.port.fetch_art(app_id, kind);
                Box::pin(async move {
                    Some(I::ArtFetched {
                        request,
                        field,
                        result: fetch.await,
                    })
                })
            }
            E::Save { id, request } => {
                let request = *request;
                let mut profile = apply_draft(&request.base.0, &request.draft);
                if let Some(launch) = request.launch.as_ref().filter(|_| request.is_new) {
                    stamp_launch_draft(&mut profile, launch);
                }
                let save = if request.is_new && self.refuse_overwrite {
                    self.port.create(request.name, profile)
                } else {
                    self.port.save(request.name, profile)
                };
                Box::pin(async move {
                    Some(I::SaveFinished {
                        id,
                        result: save.await,
                    })
                })
            }
            E::CheckUmuCoverage { request, app_id } => {
                let check = self.port.check_umu_coverage(app_id);
                Box::pin(async move {
                    Some(I::UmuCoverageLoaded {
                        request,
                        result: check.await,
                    })
                })
            }
            E::FetchGameMetadata { request, app_id } => {
                let lookup = self.port.fetch_game_metadata(app_id);
                Box::pin(async move {
                    Some(I::GameMetadataLoaded {
                        request,
                        result: lookup.await,
                    })
                })
            }
            E::LoadProtonSuggestion {
                request,
                game_name,
                steam_client_path,
            } => {
                let lookup = self.port.proton_suggestion(game_name, steam_client_path);
                Box::pin(async move {
                    Some(I::ProtonSuggestionLoaded {
                        request,
                        result: lookup.await,
                    })
                })
            }
            E::InstallProtonVersion { request, version } => {
                let install = self.port.install_proton_version(version);
                Box::pin(async move {
                    Some(I::ProtonVersionInstalled {
                        request,
                        result: install.await,
                    })
                })
            }
        }
    }
}

impl<P: ProfileEditorPort> ProfileEditorRuntime for ProfileEditorEffects<P> {
    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        self.art.clone()
    }

    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        self.port.capabilities()
    }

    fn external_links(&self) -> Option<Rc<dyn ExternalLinks>> {
        self.port.external_links()
    }
}

#[cfg(test)]
mod tests;
