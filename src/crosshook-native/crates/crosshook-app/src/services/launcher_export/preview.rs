//! Launcher script and desktop entry previews (clipboard copy; nothing is written).

use crosshook_core::export::launcher::{preview_trainer_script, TrainerScriptPreview};
use crosshook_core::export::{preview_desktop_entry_content, SteamExternalLauncherExportRequest};

use super::export::export_error;
use super::LauncherExportService;
use crate::services::run_blocking;
use crate::AppError;

impl LauncherExportService {
    /// Generates the trainer launcher script with placement headers. Does NOT
    /// write to disk.
    pub async fn preview_script(
        &self,
        request: SteamExternalLauncherExportRequest,
    ) -> Result<String, AppError> {
        Ok(self
            .preview_script_with_body(request)
            .await?
            .with_placement())
    }

    /// Generates the script body for Save Script and placement text for Copy Script.
    pub async fn preview_script_with_body(
        &self,
        request: SteamExternalLauncherExportRequest,
    ) -> Result<TrainerScriptPreview, AppError> {
        run_blocking(move || preview_trainer_script(&request).map_err(export_error)).await
    }

    /// Generates the desktop entry with placement headers. Does NOT write to
    /// disk.
    pub async fn preview_desktop(
        &self,
        request: SteamExternalLauncherExportRequest,
    ) -> Result<String, AppError> {
        run_blocking(move || preview_desktop_entry_content(&request).map_err(export_error)).await
    }
}
