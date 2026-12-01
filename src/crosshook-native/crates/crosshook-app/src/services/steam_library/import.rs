//! Bulk import of scanned Steam games as profiles.

use std::collections::HashSet;

use crosshook_core::steam::validate_steam_app_id;

use super::scan::scan_blocking;
use super::{SteamLibraryImportResult, SteamLibraryService, MAX_IMPORT_APP_IDS};
use crate::services::profiles::ProfileCommit;
use crate::services::run_blocking;
use crate::AppError;

impl SteamLibraryService {
    /// Imports the games with the requested `app_ids` as new profiles. The
    /// games come from a fresh backend scan, never from the caller. Requested
    /// IDs the scan does not find are reported as skipped `not_found`; IDs that
    /// already have a profile are skipped `already_imported`; per-game write
    /// failures are reported in the result. Publishes one `Imported` event
    /// with the written names, none when nothing was written. An empty request
    /// returns an empty result without scanning.
    ///
    /// # Errors
    /// `Validation` (`app_ids`) for more than [`MAX_IMPORT_APP_IDS`] IDs or an
    /// empty or malformed ID, before any scan or write; writer pipeline
    /// failures (cancellation).
    pub async fn import(
        &self,
        app_ids: Vec<String>,
        steam_client_install_path: Option<String>,
    ) -> Result<SteamLibraryImportResult, AppError> {
        let requested = validate_app_ids(app_ids)?;
        if requested.is_empty() {
            return Ok(SteamLibraryImportResult::default());
        }

        let scan =
            run_blocking(move || Ok(scan_blocking(steam_client_install_path.as_deref()))).await?;
        let mut available = scan.games;
        let mut games = Vec::with_capacity(requested.len());
        let mut not_found = Vec::new();
        for app_id in requested {
            match available.iter().position(|game| game.app_id == app_id) {
                Some(index) => games.push(available.swap_remove(index)),
                None => not_found.push(app_id),
            }
        }

        self.writer
            .import_steam_library(games, not_found)
            .await
            .map(ProfileCommit::into_output)
    }
}

/// Trims, validates and de-duplicates (keeping request order) the App IDs.
fn validate_app_ids(app_ids: Vec<String>) -> Result<Vec<String>, AppError> {
    if app_ids.len() > MAX_IMPORT_APP_IDS {
        return Err(AppError::validation("app_ids", "too many App IDs"));
    }
    let mut seen = HashSet::with_capacity(app_ids.len());
    let mut valid = Vec::with_capacity(app_ids.len());
    for app_id in app_ids {
        let app_id = app_id.trim();
        if app_id.is_empty() || validate_steam_app_id(app_id).is_err() {
            return Err(AppError::validation("app_ids", "invalid Steam App ID"));
        }
        if seen.insert(app_id.to_string()) {
            valid.push(app_id.to_string());
        }
    }
    Ok(valid)
}
