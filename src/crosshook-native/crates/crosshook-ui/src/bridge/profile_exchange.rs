//! Profile file exchange and known-good calls (YAN-861) for the profile
//! workspace: legacy import preview and import, TOML and community exports,
//! Mark known-good, and "Open folder" after an export.
//!
//! Every call goes through `crosshook-app` on its runtime: the legacy import
//! and known-good through `ProfileWriter` (`Imported` event, `Import`
//! revision; known-good is a metadata write), the TOML export through
//! `ProfileWriter::export_toml_file` (Classic `profile_export_toml` bytes,
//! hooks stripped) and the community export through the M1-34
//! `CommunityService::export_profile_file` (the same manifest, written
//! atomically after the same target checks as the TOML export). Paths
//! come from the portal dialogs (`bridge::dialogs`), with a host path and
//! an optional document grant. "Open folder" sends a file descriptor to
//! the OpenURI portal's `OpenDirectory`, parented to the focused window.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::App;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::profile::exchange::LegacyReview;
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::portal_parent::{parent_for_active_window, ParentWindow};
use super::portals::{AshpdPortals, FolderOpener, PortalError};
use super::session::run_on;
use super::{PickedFile, Session};
use crate::platform::links::LinkOpenError;

/// The exchange calls the profile workspace makes. Every future resolves
/// off the foreground thread's critical path.
pub trait ProfileExchangePort: 'static {
    /// Whether the metadata store is available (known-good needs it).
    fn metadata_available(&self) -> bool;
    /// Reads and converts the legacy file at `path` without writing.
    fn preview_legacy(&self, path: PickedFile) -> LocalFuture<Result<LegacyReview, ServiceError>>;
    /// Imports the legacy file at `path` as reviewed (`fingerprint` from
    /// the preview); the new profile's name.
    fn import_legacy(
        &self,
        path: PickedFile,
        fingerprint: u64,
    ) -> LocalFuture<Result<String, ServiceError>>;
    /// Writes `profile` as shareable TOML to `path`.
    fn export_toml(
        &self,
        profile: String,
        path: PickedFile,
        mode: SaveMode,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// Writes `profile` as a community manifest to `path`.
    fn export_community(
        &self,
        profile: String,
        path: PickedFile,
        mode: SaveMode,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// Marks the newest config revision of `profile` known-good.
    fn mark_known_good(&self, profile: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Shows the folder holding `file` in the file manager. Any chooser the
    /// desktop shows is parented to the focused window (`cx` reads it).
    fn open_folder(&self, file: PathBuf, cx: &mut App) -> LocalFuture<Result<(), LinkOpenError>>;
}

/// The production port over `crosshook-app`.
#[derive(Clone)]
pub struct AppProfileExchange {
    app: BootstrappedApp,
    folders: Arc<dyn FolderOpener>,
}

impl AppProfileExchange {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
            folders: Arc::new(AshpdPortals),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
            folders: Arc::new(AshpdPortals),
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, crosshook_app::AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl ProfileExchangePort for AppProfileExchange {
    fn metadata_available(&self) -> bool {
        self.app.stores().metadata.is_available()
    }

    fn preview_legacy(&self, path: PickedFile) -> LocalFuture<Result<LegacyReview, ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            let host = path.host_path().to_path_buf();
            let preview = app.services().profiles.preview_legacy(path).await?;
            Ok(LegacyReview {
                path: host,
                rows: review_rows(&preview.name, &preview.profile),
                name: preview.name,
                name_taken: preview.name_taken,
                fingerprint: preview.fingerprint,
            })
        })
    }

    fn import_legacy(
        &self,
        path: PickedFile,
        fingerprint: u64,
    ) -> LocalFuture<Result<String, ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            let commit = app
                .services()
                .profiles
                .import_legacy(path, fingerprint)
                .await?;
            Ok(commit.into_output().name)
        })
    }

    fn export_toml(
        &self,
        profile: String,
        path: PickedFile,
        mode: SaveMode,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            app.services()
                .profiles
                .export_toml_file(profile, path, mode == SaveMode::Replace)
                .await
                .map(drop)
        })
    }

    fn export_community(
        &self,
        profile: String,
        path: PickedFile,
        mode: SaveMode,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            app.services()
                .community
                .export_profile_file(profile, path, mode == SaveMode::Replace)
                .await
                .map(drop)
        })
    }

    fn mark_known_good(&self, profile: String) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            app.services()
                .profiles
                .mark_latest_known_good(profile)
                .await
                .map(drop)
        })
    }

    fn open_folder(&self, file: PathBuf, cx: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        let parent = parent_for_active_window(cx);
        let folders = self.folders.clone();
        let app = self.app.clone();
        Box::pin(async move {
            let parent = parent.await;
            let work = run_on(&app, async move {
                open_folder_with(&*folders, &file, parent).await
            });
            work.await.unwrap_or(Err(LinkOpenError::Failed))
        })
    }
}

/// Asks `folders` to show the folder holding `file`, parented to `parent`.
pub(super) async fn open_folder_with(
    folders: &dyn FolderOpener,
    file: &Path,
    parent: Option<ParentWindow>,
) -> Result<(), LinkOpenError> {
    match folders.open_folder(file, parent.as_ref()).await {
        Ok(()) => Ok(()),
        Err(PortalError::Missing) => Err(LinkOpenError::PortalUnavailable),
        Err(PortalError::Failed) => Err(LinkOpenError::Failed),
    }
}

/// The review rows for a converted legacy profile (Classic review modal
/// labels).
fn review_rows(name: &str, profile: &GameProfile) -> Vec<(String, String)> {
    [
        ("Profile name", name),
        ("Executable", profile.game.executable_path.as_str()),
        ("Trainer", profile.trainer.path.as_str()),
        ("Runner", profile.launch.method.as_str()),
        ("Steam app", profile.steam.app_id.as_str()),
    ]
    .into_iter()
    .map(|(label, value)| (label.to_owned(), value.to_owned()))
    .collect()
}

#[cfg(test)]
mod tests;
