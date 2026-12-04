//! Install root listing and the community-version suggestion.

use crosshook_core::metadata::CommunityProfileRow;
use crosshook_core::protonup::install_root::InstallRootCandidate;
use crosshook_core::protonup::matching::{
    match_community_version, recommended_proton_version_for_game,
};
use crosshook_core::protonup::ProtonUpSuggestion;
use crosshook_core::steam::{discover_compat_tools, discover_steam_root_candidates};

use super::ProtonUpService;
use crate::services::run_blocking;
use crate::AppError;

impl ProtonUpService {
    /// Candidate `compatibilitytools.d` install roots, including writability.
    ///
    /// The result is exactly the trusted set an install accepts: the roots
    /// derived from every backend-discovered Steam root plus the
    /// home-relative defaults. `_steam_client_install_path` is deprecated and
    /// not consulted (kept so the `protonup_resolve_install_roots` IPC
    /// argument keys stay unchanged; callers pass `None`); a caller-supplied
    /// Steam path never adds a root. This is a listing only: the result never
    /// authorizes a deletion.
    ///
    /// # Errors
    /// Task failures only.
    pub async fn resolve_install_roots(
        &self,
        _steam_client_install_path: Option<String>,
    ) -> Result<Vec<InstallRootCandidate>, AppError> {
        self.trusted_install_roots().await
    }

    /// Advisory suggestion for `game_name`: the Proton version the indexed
    /// community profiles recommend for that game, compared with the
    /// installed runtimes by [`get_suggestion`](Self::get_suggestion).
    ///
    /// The game is looked up in the persisted community index (first row
    /// wins, trimmed and case-insensitive) off the async runtime. The result
    /// is `Unknown` with no fields, so nothing is recommended, for a blank
    /// `game_name`, when no row names the game, or when the store's listing
    /// API returns no rows (a disabled store lists an empty index instead of
    /// failing). It is `Err` only when a task actually fails: an index read
    /// error, or a failure while comparing the runtimes, is propagated and
    /// never turned into `Unknown`. Never blocks a launch.
    ///
    /// # Errors
    /// Task failures while reading the index or comparing the runtimes. The
    /// IPC boundary maps them to the plain error string; callers treat the
    /// suggestion as advisory and show none on error (Classic's hook catches
    /// and drops it, and the native bridge must hide it the same way).
    pub async fn suggestion_for_game(
        &self,
        game_name: String,
        steam_client_install_path: Option<String>,
    ) -> Result<ProtonUpSuggestion, AppError> {
        let metadata = self.metadata.clone();
        let version = run_blocking(move || {
            let rows: Vec<CommunityProfileRow> = metadata.list_community_tap_profiles(None)?;
            Ok(recommended_proton_version_for_game(&rows, &game_name))
        })
        .await?;
        match version {
            None => Ok(ProtonUpSuggestion::default()),
            Some(version) => {
                self.get_suggestion(version, steam_client_install_path)
                    .await
            }
        }
    }

    /// Compares a community profile's Proton requirement with the installed
    /// runtimes. Uses `steam_client_install_path` when given, else the
    /// default Steam client path.
    ///
    /// # Errors
    /// Task failures only.
    pub async fn get_suggestion(
        &self,
        community_version: String,
        steam_client_install_path: Option<String>,
    ) -> Result<ProtonUpSuggestion, AppError> {
        let configured_path = match steam_client_install_path {
            Some(path) => path,
            None => self.steam.default_client_install_path().await,
        };
        run_blocking(move || {
            let mut diagnostics = Vec::new();
            let steam_root_candidates =
                discover_steam_root_candidates(configured_path, &mut diagnostics);
            let installs = discover_compat_tools(&steam_root_candidates, &mut diagnostics);
            for entry in &diagnostics {
                tracing::debug!(entry, "protonup suggestion diagnostic");
            }
            Ok(match_community_version(&community_version, &installs))
        })
        .await
    }
}
