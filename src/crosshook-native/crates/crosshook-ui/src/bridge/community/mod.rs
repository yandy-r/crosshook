//! Native Community calls backed by the shared app services.

mod catalog;
mod reports;
mod sync;
mod wizard;

use std::path::PathBuf;
use std::rc::Rc;

use crosshook_core::community::CommunityTapSubscription;
use crosshook_view_model::community::taps::{Snapshot, Tap};
use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::launch::preview::PreviewValidation;
use crosshook_view_model::profile::editor::{AutoPopulateResult, ProfileDraft};
use crosshook_view_model::ServiceError;
use gpui::App;

use super::session::run_on;
use super::{LocalFuture, PickedFile, ProfileBase, ProfileEditorRuntime, Session};
use crate::platform::dialogs::FileDialogs;

pub use catalog::CatalogPort;
pub use reports::ReportsPort;
pub use sync::StartedSync;
pub use wizard::PreparedImport;

/// Everything the Community route needs from the app: the tap panel's and the catalog's calls,
/// and the profile import and export.
pub trait CommunityPort: TapPort + CatalogPort {
    /// Prepare an indexed entry for review, with the service's containment checks.
    fn prepare_catalog(&self, path: PathBuf) -> LocalFuture<Result<PreparedImport, ServiceError>>;
    /// Choose a local manifest through the desktop portal and prepare it for review.
    fn pick_import(&self, cx: &App) -> LocalFuture<Result<Option<PreparedImport>, ServiceError>>;
    /// The profile editor of a prepared import, seeded from the reviewed manifest.
    fn editor_for(&self, review: &PreparedImport, cx: &App) -> Rc<dyn ProfileEditorRuntime>;
    /// Discover matching Steam values. The editor applies them only to empty fields.
    fn resolve_import(
        &self,
        executable: String,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>>;
    /// Review diagnostics from the shared launch preview and strict validator.
    fn validate_import(
        &self,
        base: ProfileBase,
        draft: ProfileDraft,
    ) -> LocalFuture<Result<PreviewValidation, ServiceError>>;
    /// Revalidate and commit the reviewed import.
    fn save_import(
        &self,
        review: PreparedImport,
        base: ProfileBase,
        draft: ProfileDraft,
        trainer_digest: String,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// Saved profiles available to export from Community.
    fn export_profile_names(&self) -> LocalFuture<Result<Vec<String>, ServiceError>>;
    /// The file dialogs the export picks its destination with.
    fn export_dialogs(&self) -> Rc<dyn FileDialogs>;
    /// Write a shareable Community manifest.
    fn export_community_profile(
        &self,
        profile: String,
        path: PickedFile,
        mode: SaveMode,
    ) -> LocalFuture<Result<PathBuf, ServiceError>>;
}

/// Calls used by the tap panel. App work runs on the session's Tokio runtime.
pub trait TapPort: 'static {
    /// Read the subscription and offline settings.
    fn load(&self) -> LocalFuture<Result<Snapshot, ServiceError>>;
    /// Add the subscription, returning the resulting list.
    fn add(&self, tap: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>>;
    /// Remove the subscription, returning the resulting list.
    fn remove(&self, tap: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>>;
    /// Start the sync and return its private cancellation handle and event feed.
    fn sync(&self) -> LocalFuture<Result<StartedSync, ServiceError>>;
}

/// The production tap port.
pub struct AppCommunity(Session);

impl AppCommunity {
    /// Connect to the session's shared Community service.
    pub fn new(session: &Session) -> Self {
        Self(session.clone())
    }
}

impl TapPort for AppCommunity {
    fn load(&self) -> LocalFuture<Result<Snapshot, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            let settings = app.services().community.tap_settings().await?;
            Ok::<_, ServiceError>(Snapshot {
                taps: settings.subscriptions.into_iter().map(view_tap).collect(),
                offline: settings.offline,
                catalog_available: settings.catalog_available,
            })
        });
        Box::pin(async move { work.await? })
    }

    fn add(&self, tap: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            app.services()
                .community
                .add_tap(core_tap(tap))
                .await
                .map(view_taps)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn remove(&self, tap: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            app.services()
                .community
                .remove_tap(core_tap(tap))
                .await
                .map(view_taps)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn sync(&self) -> LocalFuture<Result<StartedSync, ServiceError>> {
        let app = self.0.app().clone();
        let worker = app.clone();
        let work = run_on(
            &app,
            async move { worker.services().community.start_sync() },
        );
        Box::pin(async move { Ok(StartedSync::new(app, work.await??)) })
    }
}

fn core_tap(tap: Tap) -> CommunityTapSubscription {
    CommunityTapSubscription {
        url: tap.url,
        branch: tap.branch,
        pinned_commit: tap.pinned_commit,
        ..CommunityTapSubscription::default()
    }
}

fn view_tap(tap: CommunityTapSubscription) -> Tap {
    Tap {
        url: tap.url,
        branch: tap.branch,
        pinned_commit: tap.pinned_commit,
    }
}

fn view_taps(taps: Vec<CommunityTapSubscription>) -> Vec<Tap> {
    taps.into_iter().map(view_tap).collect()
}
