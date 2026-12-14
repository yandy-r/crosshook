use crosshook_core::metadata::{MetadataStatus, UmuGameIdCacheCounts};
use crosshook_core::profile::GameProfile;
use crosshook_core::umu_database::{self, CsvCoverage, DatabaseSnapshot};

use super::UmuService;
use crate::services::{profiles::ProfileWriter, run_blocking};
use crate::AppError;

impl UmuService {
    /// Looks up Steam title coverage in the cached CSV without a network request.
    ///
    /// Missing or whitespace-only app IDs have unknown coverage.
    pub async fn coverage(&self, app_id: Option<String>) -> Result<CsvCoverage, AppError> {
        let Some(app_id) = app_id else {
            return Ok(CsvCoverage::Unknown);
        };
        if app_id.trim().is_empty() {
            return Ok(CsvCoverage::Unknown);
        }
        run_blocking(move || Ok(umu_database::check_coverage(app_id.trim(), Some("steam")))).await
    }

    /// Reads the active CSV and its indexed entry count, without networking.
    pub async fn database_snapshot(&self) -> Result<Option<DatabaseSnapshot>, AppError> {
        run_blocking(|| Ok(umu_database::database_snapshot())).await
    }

    /// Looks up the Steam coverage status for a named profile or all profiles.
    pub async fn profile_coverage(
        &self,
        profiles: &ProfileWriter,
        selected: Option<String>,
    ) -> Result<Vec<(String, CsvCoverage)>, AppError> {
        let names = match selected {
            Some(name) => vec![name],
            None => profiles.list().await?,
        };
        let mut ids = Vec::with_capacity(names.len());
        for name in names {
            let id = match profiles.load(name.clone()).await {
                Ok(profile) => coverage_app_id(&profile).to_owned(),
                Err(error) => {
                    tracing::warn!(%error, "cannot load profile for umu coverage");
                    String::new()
                }
            };
            ids.push((name, id));
        }
        run_blocking(move || {
            Ok(ids
                .into_iter()
                .map(|(name, id)| (name, umu_database::check_coverage(&id, Some("steam"))))
                .collect())
        })
        .await
    }

    /// Reads the numbers needed to confirm clearing the lookup cache.
    pub async fn gameid_cache_counts(&self) -> Result<UmuGameIdCacheCounts, AppError> {
        let metadata = self.metadata.clone();
        run_blocking(move || {
            if metadata.status() != MetadataStatus::Ok {
                return Err(AppError::new(
                    crate::AppErrorKind::Unavailable,
                    "Metadata storage is unavailable",
                ));
            }
            Ok(metadata.umu_gameid_cache_counts()?)
        })
        .await
    }

    /// Clears the cache only if the confirmed counts still match.
    pub async fn clear_confirmed_gameid_cache(
        &self,
        expected: UmuGameIdCacheCounts,
    ) -> Result<usize, AppError> {
        let metadata = self.metadata.clone();
        run_blocking(move || {
            metadata
                .clear_umu_gameid_cache_if_matches(expected)?
                .ok_or_else(|| {
                    AppError::new(
                        crate::AppErrorKind::Conflict,
                        "The GAMEID cache changed. Review the new counts and try again.",
                    )
                })
        })
        .await
    }

    /// Clears cached GAMEID lookup hits and misses, returning the deleted row count.
    pub async fn clear_gameid_cache(&self) -> Result<usize, AppError> {
        let metadata = self.metadata.clone();
        run_blocking(move || metadata.clear_umu_gameid_cache().map_err(AppError::from)).await
    }
}

// The first non-blank of the umu GAMEID, the Steam App ID and the runtime Steam App ID,
// the same precedence as the profile editor.
pub(super) fn coverage_app_id(profile: &GameProfile) -> &str {
    [
        profile.runtime.umu_game_id.as_str(),
        profile.steam.app_id.as_str(),
        profile.runtime.steam_app_id.as_str(),
    ]
    .into_iter()
    .map(str::trim)
    .find(|id| !id.is_empty())
    .unwrap_or_default()
}
