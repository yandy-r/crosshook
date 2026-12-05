use std::path::Path;

use chrono::Utc;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::launch::request::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crate::metadata::offline_store;
use crate::metadata::{MetadataStore, MetadataStoreError};
use crate::platform::{
    normalize_flatpak_host_path, normalized_path_is_dir, normalized_path_is_file,
};
use crate::profile::health::{HealthIssue, HealthIssueSeverity, ProfileHealthReport};
use crate::profile::{resolve_launch_method, GameProfile};

use super::hash::{
    verify_resolved_trainer_hash, BaselineUpdate, TrainerHashCache, TrainerHashPath,
};
use super::trainer_type::global_trainer_type_catalog;

/// Minimum offline readiness score required to launch without warnings.
pub const MIN_OFFLINE_READINESS_SCORE: u8 = 60;

/// Integer flags for `offline_readiness_snapshots` (not serialized over IPC).
#[derive(Debug, Clone, Default)]
pub struct OfflineReadinessPersistHints {
    pub trainer_present: i64,
    pub trainer_hash_valid: i64,
    pub trainer_activated: i64,
    pub proton_available: i64,
    pub community_tap_cached: i64,
    pub network_required: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineReadinessReport {
    pub profile_name: String,
    pub score: u8,
    pub readiness_state: String,
    pub trainer_type: String,
    pub checks: Vec<HealthIssue>,
    pub blocking_reasons: Vec<String>,
    pub checked_at: String,
    /// `true` when the report was computed without the metadata database: the
    /// trainer hash was checked from the file but neither read from nor stored
    /// in the hash cache. Additive wire field; older payloads read as `false`.
    #[serde(default)]
    pub uncached: bool,
    #[serde(skip)]
    pub persist: OfflineReadinessPersistHints,
}

/// Pure readiness scoring (no I/O).
pub fn compute_offline_readiness(
    profile_name: &str,
    trainer_type: &str,
    trainer_present: bool,
    trainer_hash_valid: bool,
    game_present: bool,
    proton_available: bool,
    prefix_exists: bool,
    network_required: bool,
    score_cap: Option<u8>,
) -> OfflineReadinessReport {
    let checked_at = Utc::now().to_rfc3339();
    let mut checks: Vec<HealthIssue> = Vec::new();
    let mut blocking_reasons: Vec<String> = Vec::new();

    let mut score: u32 = 0;

    if trainer_present {
        score += 30;
        checks.push(HealthIssue {
            field: "trainer_present".to_string(),
            path: String::new(),
            message: "Trainer executable is present.".to_string(),
            remediation: String::new(),
            severity: HealthIssueSeverity::Info,
        });
    } else {
        checks.push(HealthIssue {
            field: "trainer_present".to_string(),
            path: String::new(),
            message: "No trainer executable configured or file is missing.".to_string(),
            remediation: "Set a valid trainer path in the profile.".to_string(),
            severity: HealthIssueSeverity::Warning,
        });
        blocking_reasons.push("Trainer executable missing".to_string());
    }

    if trainer_present {
        if trainer_hash_valid {
            score += 15;
            checks.push(HealthIssue {
                field: "trainer_hash_valid".to_string(),
                path: String::new(),
                message: "Trainer file hash verified.".to_string(),
                remediation: String::new(),
                severity: HealthIssueSeverity::Info,
            });
        } else {
            checks.push(HealthIssue {
                field: "trainer_hash_valid".to_string(),
                path: String::new(),
                message: "Trainer hash could not be verified (file unreadable or empty)."
                    .to_string(),
                remediation: "Ensure the trainer file is readable.".to_string(),
                severity: HealthIssueSeverity::Warning,
            });
            blocking_reasons.push("Trainer hash not verified".to_string());
        }
    } else {
        // Hash dimension is N/A without a trainer file; keep the 15-point weight (100 - 30 = 70 baseline).
        score += 15;
        checks.push(HealthIssue {
            field: "trainer_hash_valid".to_string(),
            path: String::new(),
            message: "Trainer hash skipped — no trainer file configured.".to_string(),
            remediation: String::new(),
            severity: HealthIssueSeverity::Info,
        });
    }

    if game_present {
        score += 20;
        checks.push(HealthIssue {
            field: "game_present".to_string(),
            path: String::new(),
            message: "Game executable is present.".to_string(),
            remediation: String::new(),
            severity: HealthIssueSeverity::Info,
        });
    } else {
        checks.push(HealthIssue {
            field: "game_present".to_string(),
            path: String::new(),
            message: "Game executable missing or not configured.".to_string(),
            remediation: "Set a valid game executable path.".to_string(),
            severity: HealthIssueSeverity::Warning,
        });
        blocking_reasons.push("Game executable missing".to_string());
    }

    if proton_available {
        score += 15;
        checks.push(HealthIssue {
            field: "proton_available".to_string(),
            path: String::new(),
            message: "Proton path is configured.".to_string(),
            remediation: String::new(),
            severity: HealthIssueSeverity::Info,
        });
    } else {
        checks.push(HealthIssue {
            field: "proton_available".to_string(),
            path: String::new(),
            message: "Proton not configured for this profile.".to_string(),
            remediation: "Configure Steam compatdata / Proton in the profile.".to_string(),
            severity: HealthIssueSeverity::Warning,
        });
        blocking_reasons.push("Proton not available".to_string());
    }

    if prefix_exists {
        score += 10;
        checks.push(HealthIssue {
            field: "prefix_exists".to_string(),
            path: String::new(),
            message: "Wine prefix directory exists.".to_string(),
            remediation: String::new(),
            severity: HealthIssueSeverity::Info,
        });
    } else {
        checks.push(HealthIssue {
            field: "prefix_exists".to_string(),
            path: String::new(),
            message: "Wine prefix path missing or not a directory.".to_string(),
            remediation: "Create or select a valid prefix path.".to_string(),
            severity: HealthIssueSeverity::Warning,
        });
    }

    if !network_required {
        score += 10;
        checks.push(HealthIssue {
            field: "network_not_required".to_string(),
            path: String::new(),
            message: "This trainer type does not require network for offline play.".to_string(),
            remediation: String::new(),
            severity: HealthIssueSeverity::Info,
        });
    } else {
        checks.push(HealthIssue {
            field: "network_required".to_string(),
            path: String::new(),
            message: "This trainer type may require network connectivity.".to_string(),
            remediation: "Expect limited offline readiness for this trainer vendor.".to_string(),
            severity: HealthIssueSeverity::Warning,
        });
    }

    let cap = score_cap.unwrap_or(100).min(100);
    let final_score = score.min(u32::from(cap)) as u8;

    let readiness_state = if !trainer_present {
        "unconfigured".to_string()
    } else if !blocking_reasons.is_empty() {
        "blocked".to_string()
    } else if final_score >= 80 {
        "ready".to_string()
    } else if final_score >= 50 {
        "degraded".to_string()
    } else {
        "blocked".to_string()
    };

    OfflineReadinessReport {
        profile_name: profile_name.to_string(),
        score: final_score,
        readiness_state,
        trainer_type: trainer_type.to_string(),
        checks,
        blocking_reasons,
        checked_at,
        uncached: false,
        persist: OfflineReadinessPersistHints::default(),
    }
}

/// Resolve paths on disk, hash the trainer (through `hash_cache` when given),
/// then score offline readiness. Without a cache the report is `uncached`.
pub fn check_offline_preflight(
    profile_name: &str,
    profile: &GameProfile,
    hash_cache: Option<TrainerHashCache<'_>>,
) -> Result<OfflineReadinessReport, MetadataStoreError> {
    let effective = profile.effective_profile();
    let resolved_method = resolve_launch_method(&effective);
    let catalog = global_trainer_type_catalog();
    let tt_id = effective.trainer.trainer_type.as_str();
    let entry = catalog.lookup(tt_id);
    let network_required = entry.map(|e| e.requires_network).unwrap_or(false);
    let score_cap = entry.and_then(|e| e.score_cap);

    let trainer_path = TrainerHashPath::resolve(Path::new(&effective.trainer.path));
    let trainer_present = trainer_path.is_file();

    let trainer_hash = if trainer_present {
        verify_resolved_trainer_hash(hash_cache, &trainer_path, BaselineUpdate::Preserve)?
    } else {
        None
    };
    let trainer_hash_valid = trainer_hash.is_some();
    // Uncached when a present trainer was checked without a usable cache; a
    // profile without a trainer file has no hash to cache.
    let uncached = match &trainer_hash {
        Some(hash) => hash.uncached,
        None => trainer_present && hash_cache.is_none(),
    };

    let normalized_game_path = normalize_flatpak_host_path(&effective.game.executable_path);
    let game_path = normalized_game_path.trim();
    let game_present = normalized_path_is_file(game_path);

    let proton_available = match resolved_method {
        METHOD_PROTON_RUN => {
            let p = {
                let runtime_proton = effective.runtime.proton_path.trim();
                if !runtime_proton.is_empty() {
                    runtime_proton
                } else {
                    // Backward-compatible fallback for older profiles that only stored steam.proton_path.
                    effective.steam.proton_path.trim()
                }
            };
            normalized_path_is_file(p)
        }
        METHOD_STEAM_APPLAUNCH => {
            let p = effective.steam.proton_path.trim();
            normalized_path_is_file(p)
        }
        // Non-compat methods don't use Proton; mark as satisfied.
        _ => true,
    };

    let prefix_exists = match resolved_method {
        METHOD_PROTON_RUN => {
            let p = {
                let runtime_prefix = effective.runtime.prefix_path.trim();
                if !runtime_prefix.is_empty() {
                    runtime_prefix
                } else {
                    // Fallback to compatdata root if runtime.prefix_path has not been hydrated.
                    effective.steam.compatdata_path.trim()
                }
            };
            normalized_path_is_dir(p)
        }
        METHOD_STEAM_APPLAUNCH => {
            let p = effective.steam.compatdata_path.trim();
            normalized_path_is_dir(p)
        }
        // Non-compat methods don't use Wine prefix; mark as satisfied.
        _ => true,
    };

    let mut report = compute_offline_readiness(
        profile_name,
        tt_id,
        trainer_present,
        trainer_hash_valid,
        game_present,
        proton_available,
        prefix_exists,
        network_required,
        score_cap,
    );
    report.uncached = uncached;
    report.persist = OfflineReadinessPersistHints {
        trainer_present: i64::from(u8::from(trainer_present)),
        trainer_hash_valid: i64::from(u8::from(trainer_hash_valid)),
        trainer_activated: 0,
        proton_available: i64::from(u8::from(proton_available)),
        community_tap_cached: 0,
        network_required: i64::from(u8::from(network_required)),
    };
    Ok(report)
}

/// Append offline readiness checks to a profile health report and persist a
/// snapshot row (best-effort).
pub fn enrich_health_report_with_offline(
    store: &MetadataStore,
    profile_name: &str,
    profile_id: &str,
    profile: &GameProfile,
    report: &mut ProfileHealthReport,
) -> Result<Option<OfflineReadinessReport>, MetadataStoreError> {
    let off = store.check_offline_readiness_for_profile(profile_name, profile_id, profile)?;
    // The snapshot is advisory: a read-only store still gets the checks.
    if let Err(error) = store.with_sqlite_conn("persist offline readiness", |conn| {
        persist_offline_readiness_from_report(conn, profile_id, &off)
    }) {
        tracing::warn!(%error, "offline readiness snapshot not persisted");
    }
    for c in &off.checks {
        report.issues.push(HealthIssue {
            field: format!("offline_readiness.{}", c.field),
            path: c.path.clone(),
            message: c.message.clone(),
            remediation: c.remediation.clone(),
            severity: c.severity.clone(),
        });
    }
    Ok(Some(off))
}

pub fn persist_offline_readiness_from_report(
    conn: &Connection,
    profile_id: &str,
    report: &OfflineReadinessReport,
) -> Result<(), MetadataStoreError> {
    let blocking = if report.blocking_reasons.is_empty() {
        None
    } else {
        Some(report.blocking_reasons.join("; "))
    };
    offline_store::upsert_offline_readiness_snapshot(
        conn,
        profile_id,
        &report.readiness_state,
        i64::from(report.score),
        &report.trainer_type,
        report.persist.trainer_present,
        report.persist.trainer_hash_valid,
        report.persist.trainer_activated,
        report.persist.proton_available,
        report.persist.community_tap_cached,
        report.persist.network_required,
        blocking.as_deref(),
        &report.checked_at,
    )
}
