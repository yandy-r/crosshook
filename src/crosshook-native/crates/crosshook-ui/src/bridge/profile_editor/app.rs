//! Production profile editor port over the app services.

use std::rc::Rc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::{AppError, AppErrorKind, AppEvent};
use crosshook_core::profile::GameProfile;
use crosshook_core::steam::{
    resolve_steam_client_install_path, steam_library_root_from_compatdata, SteamAutoPopulateRequest,
};
use crosshook_view_model::launch::options::CapabilityStatus;
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::onboarding::duplicate_name_message;
use crosshook_view_model::profile::editor::{
    ArtKind, AutoPopulateResult, EditorContext, ProtonInstallOption, ProtonSuggestion,
    SteamClientPathInput, SteamMetadataLookupResult, TrainerTypeOption,
};
use crosshook_view_model::ServiceError;

use super::{extras, LocalFuture, ProfileEditorArtHost, ProfileEditorPort};
use crate::bridge::session::run_on;
use crate::bridge::{external_links, launch_options, Session};
use crate::platform::links::ExternalLinks;

pub(super) async fn resolve_steam_client_path(
    input: SteamClientPathInput,
) -> Result<Option<String>, AppError> {
    let path = tokio::task::spawn_blocking(move || {
        resolve_steam_client_install_path(&input.compatdata_path, &input.configured_default)
    })
    .await
    .map_err(AppError::from)?;
    Ok((!path.as_os_str().is_empty()).then(|| path.to_string_lossy().into_owned()))
}

/// `name` as the editor loads it: the saved profile without the collection
/// layer, unknown keys cleared, normalized for editing. Runs on the app
/// runtime.
pub(in crate::bridge) async fn load_for_edit(
    app: &BootstrappedApp,
    name: String,
) -> Result<GameProfile, crosshook_app::AppError> {
    app.services().profiles.load_for_edit(name).await
}

/// The production editor port over `crosshook-app`.
#[derive(Clone)]
pub struct AppProfileEditor {
    pub(super) app: BootstrappedApp,
    art: Option<ProfileEditorArtHost>,
    links: Option<Rc<dyn ExternalLinks>>,
}

impl AppProfileEditor {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
            art: Some(ProfileEditorArtHost::production(session)),
            links: Some(external_links(session)),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &crate::bridge::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
            art: None,
            links: None,
        }
    }

    pub(super) fn run<T: Send + 'static>(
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

    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move { launch_options::host_capabilities(&app).await });
        Box::pin(async move { work.await? })
    }

    fn external_links(&self) -> Option<Rc<dyn ExternalLinks>> {
        self.links.clone()
    }

    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            let services = app.services();
            let discovered_steam_client_path = services.steam.default_client_install_path().await;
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
            let profile_names = extras::profile_names(services).await;
            let has_writable_proton_install_root = extras::has_writable_proton_install_root(
                services.protonup.resolve_install_roots(None).await,
            );
            EditorContext {
                configured_steam_client_install_path: String::new(),
                discovered_steam_client_path,
                has_writable_proton_install_root,
                trainer_types_error: None,
                trainer_types,
                global_umu_preference,
                offline_mode,
                has_steamgriddb_api_key,
                profile_names,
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
        path: SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            let root = resolve_steam_client_path(path).await?;
            let installs = app.services().steam.list_proton_installs(root).await?;
            Ok::<_, crosshook_app::AppError>(installs.iter().map(Into::into).collect())
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn auto_populate(
        &self,
        game_path: String,
        steam_client_path: SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        let app = self.app.clone();
        let work = self.run(async move {
            // Auto-populate scans the profile's library even when it has no Steam client.
            let library_root =
                steam_library_root_from_compatdata(&steam_client_path.compatdata_path);
            let steam_client_install_path = if library_root.is_empty() {
                resolve_steam_client_path(steam_client_path)
                    .await?
                    .unwrap_or_default()
            } else {
                library_root
            };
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

    fn create(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        let refused = duplicate_name_message(&name);
        // The writer checks the name and writes under one lock, so a profile another save or
        // import created under this name in the meantime is refused, never replaced.
        let work = self.run(async move {
            app.services()
                .profiles
                .create(name, profile)
                .await
                .map(|_| ())
        });
        Box::pin(async move {
            match work.await? {
                Err(error) if error.kind() == AppErrorKind::Conflict => {
                    Err(ServiceError::validation("profile", refused))
                }
                result => Ok(result?),
            }
        })
    }

    fn check_umu_coverage(&self, app_id: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        extras::check_umu_coverage(self, app_id)
    }

    fn fetch_game_metadata(
        &self,
        app_id: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        extras::fetch_game_metadata(self, app_id)
    }

    fn proton_suggestion(
        &self,
        game_name: String,
        steam_client_path: SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        extras::proton_suggestion(self, game_name, steam_client_path)
    }

    fn install_proton_version(&self, version: String) -> LocalFuture<Result<(), ServiceError>> {
        extras::install_proton_version(self, version)
    }
}
