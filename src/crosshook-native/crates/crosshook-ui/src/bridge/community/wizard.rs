use std::path::PathBuf;
use std::rc::Rc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::community::{reviewed_import_draft, CommunityImportReview};
use crosshook_core::launch::LaunchRequest;
use crosshook_core::profile::{resolve_launch_method, GameProfile};
use crosshook_core::steam::SteamAutoPopulateRequest;
use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::launch::preview::{LaunchPreview, PreviewValidation, ValidationIssue};
use crosshook_view_model::profile::editor::{
    apply_draft, AutoPopulateResult, FileFilter, LoadedProfile, PickerSpec, PickerTarget,
    ProfileDraft,
};
use crosshook_view_model::ServiceError;
use gpui::App;

use super::{AppCommunity, CommunityPort, LocalFuture};
use crate::bridge::{
    file_dialogs, AppProfileEditor, FileChooser, PickedFile, PortalFileChooser, ProfileBase,
    ProfileEditorEffects, ProfileEditorRuntime,
};
use crate::platform::dialogs::FileDialogs;

/// Prepared import data with the service's authorization retained in the bridge.
#[derive(Clone)]
pub struct PreparedImport(CommunityImportReview);

impl PreparedImport {
    /// Profile name derived from the manifest.
    pub fn name(&self) -> &str {
        &self.0.preview().profile_name
    }

    /// Facts the user reviews before adjusting local values.
    pub fn details(&self) -> [(&'static str, String); 4] {
        let preview = self.0.preview();
        let profile = &preview.profile;
        let metadata = &preview.manifest.metadata;
        let game = if metadata.game_name.trim().is_empty() {
            &profile.game.name
        } else {
            &metadata.game_name
        };
        [
            ("Source", preview.source_path.to_string_lossy().into_owned()),
            ("Game", game.clone()),
            ("Trainer type", profile.trainer.trainer_type.clone()),
            ("Launch method", resolve_launch_method(profile).to_owned()),
        ]
    }

    /// Prefix dependencies declared by the imported profile.
    pub fn prefix_dependencies(&self) -> &[String] {
        &self.0.preview().required_prefix_deps
    }

    /// Settings omitted from the source profile.
    pub fn reset_settings(&self) -> &[&'static str] {
        self.0.reset_settings()
    }

    /// Initial value for the editable trainer digest.
    pub fn trainer_digest(&self) -> &str {
        &self.0.preview().profile.trainer.community_trainer_sha256
    }
}

impl CommunityPort for AppCommunity {
    fn prepare_catalog(&self, path: PathBuf) -> LocalFuture<Result<PreparedImport, ServiceError>> {
        let app = self.0.app().clone();
        let work = self
            .0
            .run(async move { app.services().community.prepare_catalog_review(path).await });
        Box::pin(async move { Ok(PreparedImport(work.await??)) })
    }

    fn pick_import(&self, cx: &App) -> LocalFuture<Result<Option<PreparedImport>, ServiceError>> {
        let session = self.0.clone();
        let choose = PortalFileChooser::new(&session, cx).choose(PickerSpec {
            title: "Import Community profile",
            target: PickerTarget::File {
                filter: Some(FileFilter {
                    name: "Community profile JSON",
                    extensions: &["json"],
                    mime_types: &["application/json"],
                }),
            },
            recent: None,
        });
        Box::pin(async move {
            let Some(path) = choose.await? else {
                return Ok(None);
            };
            let app = session.app().clone();
            let reviewed = session.run(async move {
                app.services()
                    .community
                    .prepare_file_review(path.into())
                    .await
            });
            Ok(Some(PreparedImport(reviewed.await??)))
        })
    }

    fn editor_for(&self, review: &PreparedImport, cx: &App) -> Rc<dyn ProfileEditorRuntime> {
        let profile = review.0.preview().profile.clone();
        let draft = ProfileDraft::from_profile(&profile, review.name());
        ProfileEditorEffects::reviewing_runner(
            AppProfileEditor::new(&self.0),
            Rc::new(PortalFileChooser::new(&self.0, cx)),
            LoadedProfile {
                name: None,
                base: ProfileBase(profile),
                draft,
            },
        )
    }

    fn resolve_import(
        &self,
        executable: String,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            let steam = &app.services().steam;
            steam
                .auto_populate(SteamAutoPopulateRequest {
                    game_path: executable.into(),
                    steam_client_install_path: steam.default_client_install_path().await.into(),
                })
                .await
                .map(AutoPopulateResult::from)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn validate_import(
        &self,
        base: ProfileBase,
        draft: ProfileDraft,
    ) -> LocalFuture<Result<PreviewValidation, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            let edited = reviewed_import_draft(&apply_draft(&base.0, &draft));
            let request = request(&app, edited, draft.identity.name).await?;
            let launch = &app.services().launch;
            let strict = launch.validate(request.clone()).await;
            let preview = launch.preview(request).await;
            let mut issues = match preview {
                Ok(preview) => LaunchPreview::from(&preview).validation.issues,
                Err(error) if strict.is_ok() => return Err(error.into()),
                Err(_) => Vec::new(),
            };
            if let Err(issue) = strict {
                let issue = ValidationIssue::from(&issue);
                if !issues.contains(&issue) {
                    issues.push(issue);
                }
            }
            Ok(PreviewValidation { issues })
        });
        Box::pin(async move { work.await? })
    }

    fn save_import(
        &self,
        review: PreparedImport,
        base: ProfileBase,
        draft: ProfileDraft,
        trainer_digest: String,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            let mut edited = apply_draft(&base.0, &draft);
            edited.trainer.community_trainer_sha256 = trainer_digest;
            let profile = reviewed_import_draft(&edited);
            let name = draft.identity.name;
            let launch = request(&app, profile.clone(), name.clone()).await?;
            app.services()
                .launch
                .validate(launch)
                .await
                .map_err(|issue| ServiceError::validation("launch", issue.message))?;
            app.services()
                .community
                .save_reviewed_import(review.0, name, profile)
                .await?;
            Ok::<_, ServiceError>(())
        });
        Box::pin(async move { work.await? })
    }

    fn export_profile_names(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let app = self.0.app().clone();
        let work = self
            .0
            .run(async move { app.services().profiles.list().await });
        Box::pin(async move { Ok(work.await??) })
    }

    fn export_dialogs(&self) -> Rc<dyn FileDialogs> {
        file_dialogs(&self.0)
    }

    fn export_community_profile(
        &self,
        profile: String,
        path: PickedFile,
        mode: SaveMode,
    ) -> LocalFuture<Result<PathBuf, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            app.services()
                .community
                .export_profile_file(profile, path, mode == SaveMode::Replace)
                .await
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

async fn request(
    app: &BootstrappedApp,
    profile: GameProfile,
    name: String,
) -> Result<LaunchRequest, ServiceError> {
    let services = app.services();
    let settings = services.settings.load().await?;
    services
        .launch
        .build_launch_request(
            Some(name),
            Some(profile),
            None,
            None,
            Some(settings.data.umu_preference),
        )
        .await?
        .ok_or_else(|| {
            ServiceError::validation("game.executable_path", "Select the game executable.")
        })
}
