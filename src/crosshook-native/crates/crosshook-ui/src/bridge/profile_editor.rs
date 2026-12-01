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
//!   the same edits (see the `profile_editor` behavior tests).
//! - **File chooser.** The shared [`FileChooser`] returns host-normalized
//!   paths from the desktop portal, for existing fields and art imports. A
//!   missing portal leaves typed-path editing available.

mod art;

pub use art::{ProfileEditorArtHost, ProfileEditorRuntime};

use std::rc::Rc;

use crosshook_core::profile::{normalize_profile_for_edit, GameProfile};
use crosshook_core::steam::SteamAutoPopulateRequest;
use crosshook_view_model::profile::editor::{
    apply_draft, empty_profile, ArtKind, AutoPopulateResult, EditorContext, EditorEffect,
    EditorIntent, LoadedProfile, ProfileDraft, ProfileEditor, ProtonInstallOption,
    TrainerTypeOption,
};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::session::run_on;
use super::{FileChooser, Session};
use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::{AppErrorKind, AppEvent};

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

/// The editor view-model as views hold it.
pub type ProfileEditorModel = ProfileEditor<ProfileBase>;
/// An editor intent as views send it.
pub type ProfileEditorIntent = EditorIntent<ProfileBase>;

/// The service calls the editor needs. Every future resolves off the
/// foreground thread's critical path.
pub trait ProfileEditorPort: 'static {
    /// Default Steam client root, trainer catalog and global umu default.
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>>;
    /// `name` as Classic's editor loads it.
    fn load_profile(&self, name: String) -> LocalFuture<Result<GameProfile, ServiceError>>;
    /// Detected Proton installs under `root` (`None`: backend default).
    fn list_proton_installs(
        &self,
        root: Option<String>,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>>;
    /// Steam auto-populate scan.
    fn auto_populate(
        &self,
        game_path: String,
        steam_client_install_path: String,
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
    /// Production art adapters; path-only test ports may use the default.
    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        None
    }
}

/// Runs editor effects through a port and a file chooser.
pub struct ProfileEditorEffects<P> {
    port: Rc<P>,
    chooser: Rc<dyn FileChooser>,
    art: Option<ProfileEditorArtHost>,
}

impl<P: ProfileEditorPort> ProfileEditorEffects<P> {
    /// Wraps `port` and `chooser`, ready for [`super::dispatch`].
    pub fn runner(port: P, chooser: Rc<dyn FileChooser>) -> Rc<dyn ProfileEditorRuntime> {
        let port = Rc::new(port);
        let art = port.art_host();
        Rc::new(Self { port, chooser, art })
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
                result: Ok(loaded(None, empty_profile())),
            }))),
            E::ListProtonInstalls {
                request,
                steam_client_install_path,
            } => {
                let list = self.port.list_proton_installs(steam_client_install_path);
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
                steam_client_install_path,
            } => {
                let scan = self
                    .port
                    .auto_populate(game_path, steam_client_install_path);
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
                let profile = apply_draft(&request.base.0, &request.draft);
                let save = self.port.save(request.name, profile);
                Box::pin(async move {
                    Some(I::SaveFinished {
                        id,
                        result: save.await,
                    })
                })
            }
        }
    }
}

/// `name` as Classic's editor loads it: `profile_load` (no collection
/// layer), unknown keys cleared, `normalizeProfileForEdit`. Runs on the app
/// runtime.
pub(super) async fn load_for_edit(
    app: &BootstrappedApp,
    name: String,
) -> Result<GameProfile, crosshook_app::AppError> {
    let services = app.services();
    let profile = services.profiles.load(name).await?;
    let mut profile = services.collections.apply_defaults(profile, None).await?;
    profile.clear_extra();
    Ok(normalize_profile_for_edit(profile))
}

impl<P: ProfileEditorPort> ProfileEditorRuntime for ProfileEditorEffects<P> {
    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        self.art.clone()
    }
}

/// The production editor port over `crosshook-app`.
#[derive(Clone)]
pub struct AppProfileEditor {
    app: BootstrappedApp,
    art: Option<ProfileEditorArtHost>,
}

impl AppProfileEditor {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
            art: Some(ProfileEditorArtHost::production(session)),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
            art: None,
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = T> + Send + 'static,
    ) -> impl std::future::Future<Output = Result<T, ServiceError>> + 'static {
        run_on(&self.app, work)
    }
}

impl ProfileEditorPort for AppProfileEditor {
    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        self.art.clone()
    }

    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            let services = app.services();
            let default_steam_client_install_path =
                services.steam.default_client_install_path().await;
            let trainer_types: Vec<TrainerTypeOption> = services
                .offline
                .trainer_type_catalog()
                .iter()
                .map(Into::into)
                .collect();
            let (global_umu_preference, offline_mode, has_steamgriddb_api_key) =
                match services.settings.load().await {
                    Ok(snapshot) => {
                        let has_key = snapshot
                            .data
                            .steamgriddb_api_key
                            .as_deref()
                            .is_some_and(|key| !key.trim().is_empty());
                        (
                            snapshot.data.umu_preference.into(),
                            snapshot.data.offline_mode,
                            has_key,
                        )
                    }
                    Err(error) => {
                        tracing::warn!(%error, "settings unavailable for the profile editor");
                        (
                            crosshook_view_model::profile::editor::UmuPreference::Auto,
                            false,
                            false,
                        )
                    }
                };
            EditorContext {
                default_steam_client_install_path,
                trainer_types_error: None,
                trainer_types,
                global_umu_preference,
                offline_mode,
                has_steamgriddb_api_key,
            }
        });
        Box::pin(work)
    }

    fn load_profile(&self, name: String) -> LocalFuture<Result<GameProfile, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move { load_for_edit(&app, name).await });
        Box::pin(async move { Ok(work.await??) })
    }

    fn list_proton_installs(
        &self,
        root: Option<String>,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            let installs = app.services().steam.list_proton_installs(root).await?;
            Ok::<_, crosshook_app::AppError>(installs.iter().map(Into::into).collect())
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn auto_populate(
        &self,
        game_path: String,
        steam_client_install_path: String,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            let request = SteamAutoPopulateRequest {
                game_path: game_path.into(),
                steam_client_install_path: steam_client_install_path.into(),
            };
            app.services().steam.auto_populate(request).await
        });
        Box::pin(async move { Ok(work.await??.into()) })
    }

    fn import_art(
        &self,
        source_path: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<String, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            // Imports are content-addressed, and the normal profile save emits
            // ProfilesChanged for other surfaces. The editor's own ArtChanged
            // refreshes its draft preview without an app-wide no-op eviction.
            app.services()
                .steam
                .import_custom_art(source_path, Some(kind.as_str().to_owned()))
                .await
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            let result = app
                .services()
                .steam
                .fetch_profile_art(app_id, Some(kind.as_str().to_owned()))
                .await;
            if matches!(result, Ok(Some(_))) {
                // Fetch is an explicit user refresh, including a cache hit:
                // it also retries a previously undecodable/missing surface.
                // No background task or profile write publishes this event.
                app.events().publish(AppEvent::GameArtChanged);
            }
            result
        });
        Box::pin(async move {
            match work.await {
                Err(error) => Err(error),
                Ok(Ok(path)) => Ok(path),
                // No usable art is a normal empty state, not an exceptional
                // error. The view-model adds the online/offline/keyless note.
                Ok(Err(error)) if error.kind() == AppErrorKind::Unavailable => Ok(None),
                Ok(Err(error)) => {
                    let kind = ServiceError::from(&error).kind;
                    Err(ServiceError::new(kind, "Game art could not be fetched."))
                }
            }
        })
    }

    fn save(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            app.services()
                .profiles
                .save(name, profile)
                .await
                .map(|_| ())
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

#[cfg(test)]
mod tests;
