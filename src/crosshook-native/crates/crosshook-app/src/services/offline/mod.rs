//! Offline readiness, trainer hash verification and trainer type catalog.

use std::path::{Path, PathBuf};

use crosshook_core::metadata::{MetadataStore, MetadataStoreError};
use crosshook_core::offline::{
    check_offline_preflight, global_trainer_type_catalog, verify_trainer_hash, HashVerifyResult,
    OfflineReadinessReport, TrainerTypeEntry,
};
use crosshook_core::profile::{GameProfile, ProfileStore};

use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

#[cfg(test)]
mod tests;

/// Async offline-readiness service. Clones are cheap.
#[derive(Clone)]
pub struct OfflineService {
    profiles: ProfileStore,
    metadata: MetadataStore,
}

impl OfflineService {
    /// Builds the service from shared persistent stores.
    pub fn new(profiles: ProfileStore, metadata: MetadataStore) -> Self {
        Self { profiles, metadata }
    }

    /// Computes the offline readiness report for one profile.
    ///
    /// Without the metadata store the report is still computed, without the
    /// trainer hash cache, and marked `uncached`.
    pub async fn check_readiness(&self, name: String) -> Result<OfflineReadinessReport, AppError> {
        let profiles = self.profiles.clone();
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let profile = profiles.load(&name)?;
            readiness(&metadata, &name, &profile)
        })
        .await
    }

    /// Computes readiness for every saved profile, skipping (and logging)
    /// profiles that fail to load, resolve or check.
    pub async fn batch_readiness(&self) -> Result<Vec<OfflineReadinessReport>, AppError> {
        let profiles = self.profiles.clone();
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let names = profiles.list()?;
            let mut out = Vec::with_capacity(names.len());
            for name in names {
                let profile = match profiles.load(&name) {
                    Ok(p) => p,
                    Err(e) => {
                        tracing::warn!(profile = %name, error = %e, "skip profile in batch_offline_readiness");
                        continue;
                    }
                };
                match readiness(&metadata, &name, &profile) {
                    Ok(report) => out.push(report),
                    Err(e) => {
                        tracing::warn!(profile = %name, error = %e, "skip profile in batch_offline_readiness (readiness check failed)");
                    }
                }
            }
            Ok(out)
        })
        .await
    }

    /// Verifies the profile's trainer file hash against the stored baseline.
    ///
    /// Without the metadata store the file is hashed with no baseline and the
    /// result is marked `uncached`.
    pub async fn verify_trainer_hash(&self, name: String) -> Result<HashVerifyResult, AppError> {
        let profiles = self.profiles.clone();
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let profile = profiles.load(&name)?;
            let path = PathBuf::from(profile.effective_profile().trainer.path.trim());
            if path.as_os_str().is_empty() {
                return Err(AppError::new(
                    AppErrorKind::Validation {
                        field: "trainer_path",
                    },
                    "trainer path is empty",
                ));
            }
            trainer_hash(&metadata, &name, &path)?.ok_or_else(|| {
                AppError::new(AppErrorKind::NotFound, "trainer file missing or unreadable")
            })
        })
        .await
    }

    /// Returns the global trainer type catalog entries.
    pub fn trainer_type_catalog(&self) -> Vec<TrainerTypeEntry> {
        global_trainer_type_catalog().entries().to_vec()
    }
}

/// Scores `profile`'s offline readiness. Shared with the launch-time offline
/// advisory.
pub(crate) fn readiness(
    metadata: &MetadataStore,
    name: &str,
    profile: &GameProfile,
) -> Result<OfflineReadinessReport, AppError> {
    cached_or_uncached(
        metadata,
        name,
        |profile_id| metadata.check_offline_readiness_for_profile(name, profile_id, profile),
        || check_offline_preflight(name, profile, None),
    )
}

/// Hashes the profile's trainer file at `path`.
fn trainer_hash(
    metadata: &MetadataStore,
    name: &str,
    path: &Path,
) -> Result<Option<HashVerifyResult>, AppError> {
    cached_or_uncached(
        metadata,
        name,
        |profile_id| metadata.verify_trainer_hash_for_profile_path(profile_id, path),
        || verify_trainer_hash(None, path),
    )
}

/// Runs `cached` with `name`'s profile id when the metadata store can serve
/// the trainer hash cache, and `uncached` otherwise: the store is disabled,
/// busy or read-only, or the profile is not indexed yet. The uncached result
/// is marked as such by core.
fn cached_or_uncached<T>(
    metadata: &MetadataStore,
    name: &str,
    cached: impl FnOnce(&str) -> Result<T, MetadataStoreError>,
    uncached: impl FnOnce() -> Result<T, MetadataStoreError>,
) -> Result<T, AppError> {
    if metadata.is_available() {
        match profile_id(metadata, name).and_then(|id| Ok(cached(&id)?)) {
            Ok(result) => return Ok(result),
            Err(error) => {
                tracing::warn!(profile = %name, %error, "trainer hash cache unusable; continuing uncached");
            }
        }
    }
    Ok(uncached()?)
}

/// The metadata profile id of `name`; `NotFound` when it has none.
fn profile_id(metadata: &MetadataStore, name: &str) -> Result<String, AppError> {
    metadata.lookup_profile_id(name)?.ok_or_else(|| {
        AppError::new(
            AppErrorKind::NotFound,
            format!("profile id not found for {name}"),
        )
    })
}
