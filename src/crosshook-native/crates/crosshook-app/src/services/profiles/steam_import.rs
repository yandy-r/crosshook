//! Steam library import facade.
//!
//! Creates one `steam_applaunch` profile per scanned game under the writer
//! lock. The caller passes scan results the backend produced itself; nothing
//! here trusts a frontend-supplied profile. Ownership of each App ID is
//! re-checked under the lock, so a profile saved after the scan is never
//! duplicated.

use crosshook_core::metadata::SyncSource;
use crosshook_core::profile::naming::derive_unique_profile_name;
use crosshook_core::profile::normalize_profile;
use crosshook_core::profile::steam_import::{
    build_steam_profile, profiles_by_steam_app_id, suggested_profile_name,
};
use crosshook_core::profile::ProfileStore;
use crosshook_core::steam::{validate_steam_app_id, InstalledSteamGame};

use super::defaults_art::apply_new_profile_defaults;
use super::imports::import_effects;
use super::types::{Persisted, ProfileCommit, ProfileMutation};
use super::writer::CommitContext;
use super::ProfileWriter;
use crate::services::steam_library::{
    SteamLibraryImportFailure, SteamLibraryImportResult, SteamLibraryImportSkipReason,
    SteamLibraryImportSkipped, SteamLibraryImportedProfile,
};
use crate::{AppError, ProfileChangeReason};

/// Failure text reported for an App ID whose profile was not written.
const SAVE_FAILED_MESSAGE: &str = "Could not save the profile.";
/// Failure text reported for a game whose App ID does not validate.
const INVALID_APP_ID_MESSAGE: &str = "Invalid Steam App ID.";
/// Failure text reported when name derivation yields a name that is already taken.
const NO_FREE_NAME_MESSAGE: &str = "No free profile name.";

impl ProfileWriter {
    /// Imports the scanned `games` as new Steam profiles, each under a unique
    /// name derived from the game name and with the settings creation
    /// defaults applied. `not_found` lists requested App IDs the scan did not
    /// find; they are reported as skipped. Games whose App ID already belongs
    /// to a profile are skipped, and per-game write failures are reported in
    /// the result rather than as errors. Publishes one `Imported` event with
    /// the written names; nothing when no profile was written.
    ///
    /// # Errors
    /// Profile listing or settings read failures and pipeline failures
    /// (cancellation); advisory metadata failures are commit warnings.
    pub async fn import_steam_library(
        &self,
        games: Vec<InstalledSteamGame>,
        not_found: Vec<String>,
    ) -> Result<ProfileCommit<SteamLibraryImportResult>, AppError> {
        self.commit(
            SteamLibraryImport { games, not_found },
            ProfileChangeReason::Imported,
        )
        .await
    }
}

/// Commit mutation for [`ProfileWriter::import_steam_library`].
struct SteamLibraryImport {
    games: Vec<InstalledSteamGame>,
    not_found: Vec<String>,
}

impl ProfileMutation for SteamLibraryImport {
    type Output = SteamLibraryImportResult;

    fn accepts(&self, reason: &ProfileChangeReason) -> bool {
        matches!(reason, ProfileChangeReason::Imported)
    }

    fn persist(
        self,
        ctx: &CommitContext<'_>,
    ) -> Result<Persisted<SteamLibraryImportResult>, AppError> {
        let owners = profiles_by_steam_app_id(ctx.profiles);
        let mut reserved = ctx.profiles.list()?;
        let settings = ctx.settings.load()?;

        let mut result = SteamLibraryImportResult::default();
        result.skipped.extend(
            self.not_found
                .into_iter()
                .map(|app_id| SteamLibraryImportSkipped {
                    app_id,
                    reason: SteamLibraryImportSkipReason::NotFound,
                }),
        );

        let mut effects = Vec::new();
        let mut names = Vec::new();
        for game in self.games {
            if owners.contains_key(&game.app_id) {
                result.skipped.push(SteamLibraryImportSkipped {
                    app_id: game.app_id,
                    reason: SteamLibraryImportSkipReason::AlreadyImported,
                });
                continue;
            }

            let mut profile = build_steam_profile(&game);
            apply_new_profile_defaults(&mut profile, &settings, ctx.metadata);
            let profile = normalize_profile(profile);
            if validate_steam_app_id(profile.steam.app_id.trim()).is_err()
                || validate_steam_app_id(profile.runtime.steam_app_id.trim()).is_err()
            {
                result.failed.push(SteamLibraryImportFailure {
                    app_id: game.app_id,
                    error: INVALID_APP_ID_MESSAGE.to_string(),
                });
                continue;
            }

            let base = ProfileStore::validate_profile_name(&suggested_profile_name(&game))
                .unwrap_or_else(|_| format!("steam-{}", game.app_id));
            let name = derive_unique_profile_name(&base, reserved.iter().map(String::as_str));
            if is_reserved(&reserved, &name) {
                result.failed.push(SteamLibraryImportFailure {
                    app_id: game.app_id,
                    error: NO_FREE_NAME_MESSAGE.to_string(),
                });
                continue;
            }
            match ctx.profiles.save(&name, &profile) {
                Ok(()) => {
                    result.imported.push(SteamLibraryImportedProfile {
                        app_id: game.app_id,
                        profile_name: name.clone(),
                    });
                    import_effects(&mut effects, &name, profile, SyncSource::SteamImport);
                    reserved.push(name.clone());
                    names.push(name);
                }
                Err(error) => {
                    tracing::warn!(
                        error_kind = ?AppError::from(error).kind(),
                        "steam library import: profile save failed"
                    );
                    result.failed.push(SteamLibraryImportFailure {
                        app_id: game.app_id,
                        error: SAVE_FAILED_MESSAGE.to_string(),
                    });
                }
            }
        }

        Ok(Persisted {
            output: result,
            effects,
            names: (!names.is_empty()).then_some(names),
        })
    }
}

/// Whether `name` is already taken. Name derivation can return a taken name
/// once its numbered candidates are exhausted; saving it would overwrite.
fn is_reserved(reserved: &[String], name: &str) -> bool {
    reserved.iter().any(|taken| taken == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_name_derivation_is_detected_as_reserved() {
        let mut reserved = vec![
            "game".to_string(),
            "game-copy".to_string(),
            "game-copy-1001".to_string(),
        ];
        reserved.extend((2..=1000).map(|index| format!("game-{index}")));
        reserved.extend((2..=1000).map(|index| format!("game-copy-{index}")));

        let name = derive_unique_profile_name("game", reserved.iter().map(String::as_str));

        assert!(is_reserved(&reserved, &name));
        assert!(!is_reserved(&reserved, "other"));
    }
}
