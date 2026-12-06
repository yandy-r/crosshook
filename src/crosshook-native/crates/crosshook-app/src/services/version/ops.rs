//! Version write operations: trainer version and acknowledge.

use crosshook_core::metadata::VersionCorrelationStatus;

use super::VersionService;
use crate::error::{AppError, AppErrorKind};
use crate::services::run_blocking;

/// Longest trainer version a user may record, in characters.
pub const MAX_TRAINER_VERSION_CHARS: usize = 64;

/// Trims a manually entered trainer version and checks it: not empty, at most
/// [`MAX_TRAINER_VERSION_CHARS`] characters, no control characters. Returns the
/// trimmed text to store.
///
/// # Errors
/// `Validation { field: "version" }` with a user-facing message.
pub fn validate_trainer_version(raw: &str) -> Result<String, AppError> {
    let version = raw.trim();
    if version.is_empty() {
        return Err(AppError::validation("version", "Enter a trainer version."));
    }
    if version.chars().count() > MAX_TRAINER_VERSION_CHARS {
        return Err(AppError::validation(
            "version",
            format!("Use {MAX_TRAINER_VERSION_CHARS} characters or fewer."),
        ));
    }
    if version.chars().any(char::is_control) {
        return Err(AppError::validation(
            "version",
            "Remove line breaks and other control characters.",
        ));
    }
    Ok(version.to_owned())
}

impl VersionService {
    /// Records a manual trainer version hint for a named profile.
    ///
    /// Upserts a new snapshot row carrying the version string, trimmed and
    /// checked by [`validate_trainer_version`] first (a
    /// `Validation { field: "version" }` error writes nothing). Everything
    /// else (Steam app and build IDs, trainer hash, game version, status) is
    /// carried over from the latest snapshot, so a manual version never resets
    /// version tracking. With no snapshot yet the row is `"untracked"` with an
    /// empty app ID. A failed snapshot lookup fails the call and writes nothing.
    pub async fn set_trainer_version(&self, name: String, version: String) -> Result<(), AppError> {
        let version = validate_trainer_version(&version)?;
        if !self.metadata.is_available() {
            return Err(AppError::new(
                AppErrorKind::Unavailable,
                "metadata database is unavailable",
            ));
        }
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let profile_id = metadata
                .lookup_profile_id(&name)
                .map_err(|e| AppError::from_metadata_validation("version", e))?
                .ok_or_else(|| {
                    AppError::new(
                        AppErrorKind::NotFound,
                        format!("profile '{name}' is not registered in the metadata store"),
                    )
                })?;

            let latest = metadata
                .lookup_latest_version_snapshot(&profile_id)
                .map_err(|e| AppError::from_metadata_validation("version", e))?;
            let latest = latest.as_ref();

            metadata
                .upsert_version_snapshot(
                    &profile_id,
                    latest.map_or("", |row| row.steam_app_id.as_str()),
                    latest.and_then(|row| row.steam_build_id.as_deref()),
                    Some(&version),
                    latest.and_then(|row| row.trainer_file_hash.as_deref()),
                    latest.and_then(|row| row.human_game_ver.as_deref()),
                    latest.map_or(VersionCorrelationStatus::Untracked.as_str(), |row| {
                        row.status.as_str()
                    }),
                )
                .map_err(|e| AppError::from_metadata_validation("version", e))
        })
        .await
    }

    /// Marks the latest version change for a named profile as acknowledged.
    ///
    /// Sets the latest snapshot's status to `"matched"`, indicating the user has
    /// verified the trainer still works with the updated game version.
    pub async fn acknowledge_change(&self, name: String) -> Result<(), AppError> {
        if !self.metadata.is_available() {
            return Err(AppError::new(
                AppErrorKind::Unavailable,
                "metadata database is unavailable",
            ));
        }
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let profile_id = metadata
                .lookup_profile_id(&name)
                .map_err(|e| AppError::from_metadata_validation("version", e))?
                .ok_or_else(|| {
                    AppError::new(
                        AppErrorKind::NotFound,
                        format!("profile '{name}' is not registered in the metadata store"),
                    )
                })?;

            metadata
                .acknowledge_version_change(&profile_id)
                .map_err(|e| AppError::from_metadata_validation("version", e))
        })
        .await
    }
}
