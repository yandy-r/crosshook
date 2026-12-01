//! Read-only Steam library scan.

use crosshook_core::profile::steam_import::profiles_by_steam_app_id;
use crosshook_core::steam::{scan_installed_games, SteamLibraryScan};

use super::{SteamLibraryGame, SteamLibraryScanResult, SteamLibraryService};
use crate::services::run_blocking;
use crate::AppError;

impl SteamLibraryService {
    /// Scans the Steam libraries found from `steam_client_install_path` (or
    /// the default roots) and lists the installed Windows games, marking those
    /// that already have a profile. Does not write profiles or metadata and publishes nothing; a missing
    /// Steam install yields an empty result with diagnostics.
    ///
    /// # Errors
    /// Pipeline failures only (task panic or cancellation).
    pub async fn scan(
        &self,
        steam_client_install_path: Option<String>,
    ) -> Result<SteamLibraryScanResult, AppError> {
        let profiles = self.profiles.clone();
        run_blocking(move || {
            let scan = scan_blocking(steam_client_install_path.as_deref());
            let owners = profiles_by_steam_app_id(&profiles);
            Ok(SteamLibraryScanResult {
                games: scan
                    .games
                    .into_iter()
                    .map(|game| {
                        let existing = owners.get(&game.app_id).cloned();
                        SteamLibraryGame::from_scanned(game, existing)
                    })
                    .collect(),
                skipped: scan.skipped.into_iter().map(Into::into).collect(),
                diagnostics: scan.diagnostics,
            })
        })
        .await
    }
}

/// Runs the core scan for the optional, trimmed client path. Blocking.
pub(super) fn scan_blocking(steam_client_install_path: Option<&str>) -> SteamLibraryScan {
    scan_installed_games(steam_client_install_path.map_or("", str::trim))
}
