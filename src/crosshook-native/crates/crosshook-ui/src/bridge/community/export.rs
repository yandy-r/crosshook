use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::ServiceError;

use super::{AppCommunity, LocalFuture};
use crate::bridge::{file_dialogs, PickedFile};
use crate::platform::dialogs::FileDialogs;

impl AppCommunity {
    /// Saved profiles available to export from Community.
    pub fn export_profile_names(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let app = self.0.app().clone();
        let work = self
            .0
            .run(async move { app.services().profiles.list().await });
        Box::pin(async move { Ok(work.await??) })
    }

    /// The native portal dialogs with host-path resolution.
    pub fn export_dialogs(&self) -> Rc<dyn FileDialogs> {
        file_dialogs(&self.0)
    }

    /// Write a shareable Community manifest through the checked app service.
    pub fn export_community_profile(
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
