//! Launch warning collectors: low-disk, offline, trainer-hash, mod-coexistence.
//!
//! Every collector is advisory and fail-open: an unreadable profile, an
//! unavailable metadata store or a panicked blocking task yields no warning
//! rather than failing the launch. The offline advisory is the exception to
//! the metadata rule: without the store it is still scored, uncached.

use std::path::PathBuf;

use crosshook_core::launch::{
    collect_mod_coexistence_launch_warnings, collect_trainer_hash_launch_warnings,
    CoexistenceAdvisoryRecord, LaunchRequest, LaunchValidationIssue, ValidationError,
    MAX_COEXISTENCE_ADVISORY_RECORDS, METHOD_STEAM_APPLAUNCH,
};
use crosshook_core::metadata::MetadataStore;
use crosshook_core::offline::readiness::MIN_OFFLINE_READINESS_SCORE;
use crosshook_core::profile::ProfileStore;
use crosshook_core::storage::{check_low_disk_warning, DEFAULT_LOW_DISK_WARNING_MB};

use super::run_blocking;
use crate::services::offline::readiness;

/// All advisories collected for one launch.
pub(super) struct LaunchWarnings {
    /// Every warning, in collector order: low-disk, offline, trainer-hash,
    /// mod-coexistence.
    pub issues: Vec<LaunchValidationIssue>,
    /// Compact records of the mod-coexistence subset, for the diagnostic report.
    pub coexistence: Vec<CoexistenceAdvisoryRecord>,
}

/// Runs every collector for a game or trainer launch and merges the results.
///
/// Order is low-disk, offline, trainer-hash, mod-coexistence. Offline and
/// trainer-hash advisories apply to game launches too.
pub(super) async fn collect_launch_warnings(
    request: &LaunchRequest,
    profiles: &ProfileStore,
    metadata: &MetadataStore,
) -> LaunchWarnings {
    let mut issues = collect_low_disk_warning(request).await;
    issues.append(&mut collect_offline_warnings(request, profiles, metadata).await);
    issues.append(&mut collect_trainer_hash_warnings(request, profiles, metadata).await);
    let mod_warnings = collect_mod_coexistence_warnings(request, profiles, metadata).await;
    let coexistence = coexistence_records_from_warnings(&mod_warnings);
    issues.extend(mod_warnings);
    LaunchWarnings {
        issues,
        coexistence,
    }
}

/// Non-blocking offline readiness advisory when the profile has a trainer configured.
pub(super) async fn collect_offline_warnings(
    request: &LaunchRequest,
    profiles: &ProfileStore,
    metadata: &MetadataStore,
) -> Vec<LaunchValidationIssue> {
    let Some(name) = request
        .profile_name
        .clone()
        .filter(|n| !n.trim().is_empty())
    else {
        return Vec::new();
    };
    let ps = profiles.clone();
    let ms = metadata.clone();
    // `run_blocking` maps a join error (panic/cancel) to a logged, sanitized
    // `AppError` instead of silently discarding it.
    match run_blocking(move || {
        let profile = match ps.load(&name) {
            Ok(p) => p,
            Err(_) => return Ok(Vec::new()),
        };
        if profile.effective_profile().trainer.path.trim().is_empty() {
            return Ok(Vec::new());
        }
        // Scored uncached when the metadata store is unavailable, like the
        // Offline tab, so the advisory and the tab agree.
        let report = match readiness(&ms, &name, &profile) {
            Ok(r) => r,
            Err(_) => return Ok(Vec::new()),
        };
        if report.score >= MIN_OFFLINE_READINESS_SCORE {
            return Ok(Vec::new());
        }
        Ok(vec![ValidationError::OfflineReadinessInsufficient {
            score: report.score,
            reasons: report.blocking_reasons.clone(),
        }
        .issue()])
    })
    .await
    {
        Ok(issues) => issues,
        Err(error) => {
            tracing::warn!(%error, "offline readiness join failed");
            Vec::new()
        }
    }
}

/// SHA-256 baseline / community digest advisory (non-blocking).
async fn collect_trainer_hash_warnings(
    request: &LaunchRequest,
    profiles: &ProfileStore,
    metadata: &MetadataStore,
) -> Vec<LaunchValidationIssue> {
    let Some(name) = request
        .profile_name
        .clone()
        .filter(|n| !n.trim().is_empty())
    else {
        return Vec::new();
    };
    if !metadata.is_available() {
        return Vec::new();
    }
    let ps = profiles.clone();
    let ms = metadata.clone();
    match run_blocking(move || {
        let profile = match ps.load(&name) {
            Ok(p) => p,
            Err(_) => return Ok(Vec::new()),
        };
        let profile_id = match ms.lookup_profile_id(&name) {
            Ok(Some(id)) => id,
            Ok(None) | Err(_) => return Ok(Vec::new()),
        };
        Ok(collect_trainer_hash_launch_warnings(
            &ms,
            &profile_id,
            &profile,
        ))
    })
    .await
    {
        Ok(issues) => issues,
        Err(error) => {
            tracing::warn!(%error, "trainer hash warning join failed");
            Vec::new()
        }
    }
}

/// Mod-coexistence advisories (non-blocking). Also the only collector the
/// read-only preview runs.
pub(super) async fn collect_mod_coexistence_warnings(
    request: &LaunchRequest,
    profiles: &ProfileStore,
    metadata: &MetadataStore,
) -> Vec<LaunchValidationIssue> {
    let Some(name) = request
        .profile_name
        .clone()
        .filter(|n| !n.trim().is_empty())
    else {
        return Vec::new();
    };
    if !metadata.is_available() {
        return Vec::new();
    }
    let request = request.clone();
    let profile_store = profiles.clone();
    let metadata_store = metadata.clone();
    match run_blocking(move || {
        // Cheap DB checks first — skip the profile TOML load entirely when the
        // profile is unknown or has no enabled mods (the common preview case).
        let profile_id = match metadata_store.lookup_profile_id(&name) {
            Ok(Some(id)) => id,
            Ok(None) | Err(_) => return Ok(Vec::new()),
        };
        match metadata_store.list_enabled_profile_mods(&profile_id) {
            Ok(mods) if !mods.is_empty() => {}
            _ => return Ok(Vec::new()),
        }
        let profile = match profile_store.load(&name) {
            Ok(p) => p,
            Err(_) => return Ok(Vec::new()),
        };
        Ok(collect_mod_coexistence_launch_warnings(
            &metadata_store,
            &profile_id,
            &profile,
            &request,
        ))
    })
    .await
    {
        Ok(issues) => issues,
        Err(error) => {
            tracing::warn!(%error, "mod coexistence warning join failed");
            Vec::new()
        }
    }
}

/// Compacts mod-coexistence issues into diagnostic records (codes + severity),
/// capped at `MAX_COEXISTENCE_ADVISORY_RECORDS`.
pub(super) fn coexistence_records_from_warnings(
    warnings: &[LaunchValidationIssue],
) -> Vec<CoexistenceAdvisoryRecord> {
    warnings
        .iter()
        .filter_map(|warning| {
            warning
                .code
                .as_deref()
                .filter(|code| code.starts_with("mod_coexistence_"))
                .map(|code| CoexistenceAdvisoryRecord {
                    code: code.to_string(),
                    severity: warning.severity,
                })
        })
        .take(MAX_COEXISTENCE_ADVISORY_RECORDS)
        .collect()
}

async fn collect_low_disk_warning(request: &LaunchRequest) -> Vec<LaunchValidationIssue> {
    let raw_prefix_path = if request.resolved_method() == METHOD_STEAM_APPLAUNCH {
        request.steam.compatdata_path.trim()
    } else {
        request.runtime.prefix_path.trim()
    };
    if raw_prefix_path.is_empty() {
        return Vec::new();
    }

    let prefix_path = PathBuf::from(raw_prefix_path);
    let check_result = tokio::task::spawn_blocking(move || {
        check_low_disk_warning(&prefix_path, DEFAULT_LOW_DISK_WARNING_MB)
    })
    .await;

    let warning = match check_result {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => {
            tracing::warn!(path = raw_prefix_path, %error, "low-disk check failed");
            None
        }
        Err(error) => {
            tracing::warn!(path = raw_prefix_path, %error, "low-disk check task failed");
            None
        }
    };

    match warning {
        Some(value) => vec![ValidationError::LowDiskSpaceAdvisory {
            available_mb: value.available_bytes / (1024 * 1024),
            threshold_mb: value.threshold_bytes / (1024 * 1024),
            mount_path: value.mount_path,
        }
        .issue()],
        None => Vec::new(),
    }
}
