use rusqlite::Connection;

use super::hash::{verify_trainer_hash, HashVerifyResult, TrainerHashCache};
use super::readiness::*;
use crate::launch::request::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crate::metadata::{MetadataStore, SyncSource};
use crate::profile::health::HealthIssueSeverity;
use crate::profile::health::{HealthStatus, ProfileHealthReport};
use crate::profile::GameProfile;

/// A `proton_run` profile whose trainer, game, Proton and prefix all exist.
fn ready_profile(dir: &std::path::Path) -> GameProfile {
    let trainer = dir.join("trainer.exe");
    std::fs::write(&trainer, b"trainer-bytes").expect("write trainer");
    let game = dir.join("game.exe");
    std::fs::write(&game, b"game").expect("write game");
    let proton = dir.join("proton");
    std::fs::write(&proton, b"#!/bin/sh").expect("write proton");
    let prefix = dir.join("prefix");
    std::fs::create_dir_all(&prefix).expect("create prefix");

    let mut profile = GameProfile::default();
    profile.launch.method = METHOD_PROTON_RUN.to_string();
    profile.trainer.path = trainer.to_string_lossy().to_string();
    profile.trainer.trainer_type = "standalone".to_string();
    profile.game.executable_path = game.to_string_lossy().to_string();
    profile.runtime.proton_path = proton.to_string_lossy().to_string();
    profile.runtime.prefix_path = prefix.to_string_lossy().to_string();
    profile
}

fn hash_check(report: &OfflineReadinessReport) -> HealthIssueSeverity {
    report
        .checks
        .iter()
        .find(|c| c.field == "trainer_hash_valid")
        .expect("hash check")
        .severity
        .clone()
}

#[test]
fn preflight_uses_runtime_paths_for_proton_run_profiles() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db_path = tmp.path().join("meta.db");
    let conn = Connection::open(db_path).expect("open sqlite");

    let proton_exec = tmp.path().join("runtime_proton");
    std::fs::write(&proton_exec, b"#!/bin/sh\necho proton").expect("write proton");
    let prefix_dir = tmp.path().join("prefix");
    std::fs::create_dir_all(&prefix_dir).expect("create prefix");
    let game = tmp.path().join("game.exe");
    std::fs::write(&game, b"game").expect("write game");

    let mut profile = GameProfile::default();
    profile.launch.method = METHOD_PROTON_RUN.to_string();
    profile.steam.app_id = "123".to_string();
    profile.steam.proton_path.clear();
    profile.runtime.proton_path = proton_exec.to_string_lossy().to_string();
    profile.runtime.prefix_path = prefix_dir.to_string_lossy().to_string();
    profile.trainer.path.clear();
    profile.game.executable_path = game.to_string_lossy().to_string();

    let report = check_offline_preflight("p", &profile, Some(TrainerHashCache::new(&conn, "id-1")))
        .expect("preflight");
    let proton = report
        .checks
        .iter()
        .find(|c| c.field == "proton_available")
        .expect("proton check");
    let prefix = report
        .checks
        .iter()
        .find(|c| c.field == "prefix_exists")
        .expect("prefix check");
    assert!(matches!(proton.severity, HealthIssueSeverity::Info));
    assert!(matches!(prefix.severity, HealthIssueSeverity::Info));
}

#[test]
fn preflight_accepts_host_mounted_runtime_paths() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db_path = tmp.path().join("meta.db");
    let conn = Connection::open(db_path).expect("open sqlite");

    let proton_exec = tmp.path().join("runtime_proton");
    std::fs::write(&proton_exec, b"#!/bin/sh\necho proton").expect("write proton");
    let prefix_dir = tmp.path().join("prefix");
    std::fs::create_dir_all(&prefix_dir).expect("create prefix");
    let game = tmp.path().join("game.exe");
    std::fs::write(&game, b"game").expect("write game");

    let mut profile = GameProfile::default();
    profile.launch.method = METHOD_PROTON_RUN.to_string();
    profile.steam.app_id = "123".to_string();
    profile.steam.proton_path.clear();
    profile.runtime.proton_path = format!("/run/host{}", proton_exec.to_string_lossy());
    profile.runtime.prefix_path = format!("/run/host{}", prefix_dir.to_string_lossy());
    profile.trainer.path.clear();
    profile.game.executable_path = format!("/run/host{}", game.to_string_lossy());

    let report =
        check_offline_preflight("p", &profile, Some(TrainerHashCache::new(&conn, "id-host")))
            .expect("preflight");
    let proton = report
        .checks
        .iter()
        .find(|c| c.field == "proton_available")
        .expect("proton check");
    let prefix = report
        .checks
        .iter()
        .find(|c| c.field == "prefix_exists")
        .expect("prefix check");
    let game = report
        .checks
        .iter()
        .find(|c| c.field == "game_present")
        .expect("game check");
    assert!(matches!(proton.severity, HealthIssueSeverity::Info));
    assert!(matches!(prefix.severity, HealthIssueSeverity::Info));
    assert!(matches!(game.severity, HealthIssueSeverity::Info));
}

#[test]
fn preflight_uses_compatdata_for_steam_applaunch_prefix_check() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db_path = tmp.path().join("meta.db");
    let conn = Connection::open(db_path).expect("open sqlite");

    let steam_proton = tmp.path().join("steam_proton");
    std::fs::write(&steam_proton, b"#!/bin/sh\necho proton").expect("write proton");
    let compatdata = tmp.path().join("compatdata").join("123");
    std::fs::create_dir_all(&compatdata).expect("create compatdata");
    let game = tmp.path().join("game.exe");
    std::fs::write(&game, b"game").expect("write game");

    let mut profile = GameProfile::default();
    profile.launch.method = METHOD_STEAM_APPLAUNCH.to_string();
    profile.steam.app_id = "123".to_string();
    profile.steam.proton_path = steam_proton.to_string_lossy().to_string();
    profile.steam.compatdata_path = compatdata.to_string_lossy().to_string();
    profile.runtime.prefix_path.clear();
    profile.trainer.path.clear();
    profile.game.executable_path = game.to_string_lossy().to_string();

    let report = check_offline_preflight("p", &profile, Some(TrainerHashCache::new(&conn, "id-2")))
        .expect("preflight");
    let prefix = report
        .checks
        .iter()
        .find(|c| c.field == "prefix_exists")
        .expect("prefix check");
    assert!(matches!(prefix.severity, HealthIssueSeverity::Info));
}

#[test]
fn compute_all_pass_uncapped_is_100() {
    let r = compute_offline_readiness("p", "standalone", true, true, true, true, true, false, None);
    assert_eq!(r.score, 100);
    assert_eq!(r.readiness_state, "ready");
}

#[test]
fn compute_trainer_missing_is_70() {
    let r = compute_offline_readiness(
        "p",
        "standalone",
        false,
        false,
        true,
        true,
        true,
        false,
        None,
    );
    assert_eq!(r.score, 70);
    assert_eq!(r.readiness_state, "unconfigured");
}

#[test]
fn offline_readiness_report_serde_roundtrip() {
    let r = OfflineReadinessReport {
        profile_name: "x".to_string(),
        score: 55,
        readiness_state: "degraded".to_string(),
        trainer_type: "aurora".to_string(),
        checks: vec![],
        blocking_reasons: vec!["a".to_string()],
        checked_at: "2026-01-01T00:00:00+00:00".to_string(),
        uncached: false,
        persist: OfflineReadinessPersistHints::default(),
    };
    let j = serde_json::to_string(&r).unwrap();
    let back: OfflineReadinessReport = serde_json::from_str(&j).unwrap();
    assert_eq!(back.profile_name, r.profile_name);
    assert_eq!(back.score, r.score);
    assert_eq!(back.readiness_state, r.readiness_state);
    assert_eq!(back.trainer_type, r.trainer_type);
    assert_eq!(back.checked_at, r.checked_at);
}

#[test]
fn preflight_without_cache_hashes_the_trainer_and_marks_the_report_uncached() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let profile = ready_profile(tmp.path());

    let report = check_offline_preflight("p", &profile, None).expect("preflight");

    assert!(report.uncached);
    assert!(matches!(hash_check(&report), HealthIssueSeverity::Info));
    assert_eq!(report.persist.trainer_hash_valid, 1);
    assert_eq!(report.score, 100);
    assert_eq!(report.readiness_state, "ready");
}

#[test]
fn preflight_with_cache_marks_the_report_cached() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let profile = ready_profile(tmp.path());
    let store = MetadataStore::open_in_memory().expect("store");
    store
        .observe_profile_write(
            "p",
            &profile,
            &tmp.path().join("p.toml"),
            SyncSource::AppWrite,
            None,
        )
        .expect("observe");
    let profile_id = store.lookup_profile_id("p").expect("lookup").expect("id");

    let report = store
        .check_offline_readiness_for_profile("p", &profile_id, &profile)
        .expect("preflight");

    assert!(!report.uncached);
    assert!(matches!(hash_check(&report), HealthIssueSeverity::Info));
    assert_eq!(report.score, 100);
}

#[test]
fn verify_trainer_hash_without_cache_never_reports_a_cache_hit() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let trainer = tmp.path().join("trainer.exe");
    std::fs::write(&trainer, b"trainer-bytes").expect("write trainer");

    let first = verify_trainer_hash(None, &trainer)
        .expect("verify")
        .expect("hash");
    let second = verify_trainer_hash(None, &trainer)
        .expect("verify")
        .expect("hash");

    for result in [&first, &second] {
        assert!(!result.from_cache);
        assert!(result.uncached);
        assert_eq!(result.file_size, 13);
    }
    assert_eq!(first.hash, second.hash);
}

#[test]
fn verify_trainer_hash_without_cache_skips_a_missing_file() {
    let tmp = tempfile::tempdir().expect("temp dir");

    let result = verify_trainer_hash(None, &tmp.path().join("missing.exe")).expect("verify");

    assert!(result.is_none());
}

#[test]
fn uncached_flag_is_additive_on_the_wire() {
    let report: OfflineReadinessReport = serde_json::from_str(
        r#"{"profile_name":"p","score":1,"readiness_state":"blocked","trainer_type":"unknown","checks":[],"blocking_reasons":[],"checked_at":"t"}"#,
    )
    .expect("legacy report");
    assert!(!report.uncached);
    let hash: HashVerifyResult =
        serde_json::from_str(r#"{"hash":"h","from_cache":true,"file_size":1}"#)
            .expect("legacy hash");
    assert!(!hash.uncached);

    let tmp = tempfile::tempdir().expect("temp dir");
    let uncached =
        check_offline_preflight("p", &ready_profile(tmp.path()), None).expect("preflight");
    let json = serde_json::to_value(&uncached).expect("serialize");
    assert_eq!(json["uncached"], serde_json::Value::Bool(true));
}

#[test]
fn a_read_only_hash_cache_falls_back_to_uncached_results() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let profile = ready_profile(tmp.path());
    let trainer = std::path::PathBuf::from(&profile.trainer.path);
    let store = MetadataStore::open_in_memory().expect("store");
    store
        .observe_profile_write(
            "p",
            &profile,
            &tmp.path().join("p.toml"),
            SyncSource::AppWrite,
            None,
        )
        .expect("observe");
    let profile_id = store.lookup_profile_id("p").expect("lookup").expect("id");

    let (hash, report) = store
        .with_sqlite_conn("read-only cache test", |conn| {
            conn.execute_batch("PRAGMA query_only = ON")?;
            let cache = || Some(TrainerHashCache::new(conn, &profile_id));
            let hash = verify_trainer_hash(cache(), &trainer);
            let report = check_offline_preflight("p", &profile, cache());
            conn.execute_batch("PRAGMA query_only = OFF")?;
            Ok((hash?, report?))
        })
        .expect("read-only run");

    let hash = hash.expect("hash");
    assert!(hash.uncached);
    assert!(!hash.from_cache);
    assert!(report.uncached);
    assert!(matches!(hash_check(&report), HealthIssueSeverity::Info));
}

#[test]
fn a_profile_without_a_trainer_file_is_not_marked_uncached() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut profile = ready_profile(tmp.path());
    profile.trainer.path.clear();

    let report = check_offline_preflight("p", &profile, None).expect("preflight");

    assert!(!report.uncached);
}

#[test]
fn uncached_hashing_follows_trainer_changes() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let trainer = tmp.path().join("trainer.exe");
    std::fs::write(&trainer, b"first").expect("write trainer");
    let first = verify_trainer_hash(None, &trainer)
        .expect("verify")
        .expect("hash");

    std::fs::write(&trainer, b"second build").expect("rewrite trainer");
    let second = verify_trainer_hash(None, &trainer)
        .expect("verify")
        .expect("hash");

    assert_ne!(first.hash, second.hash);
    assert_eq!(second.file_size, 12);
}

#[test]
fn health_enrichment_keeps_offline_checks_on_a_read_only_store() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let profile = ready_profile(tmp.path());
    let store = MetadataStore::open_in_memory().expect("store");
    store
        .observe_profile_write(
            "p",
            &profile,
            &tmp.path().join("p.toml"),
            SyncSource::AppWrite,
            None,
        )
        .expect("observe");
    let profile_id = store.lookup_profile_id("p").expect("lookup").expect("id");
    let mut health = ProfileHealthReport {
        name: "p".into(),
        status: HealthStatus::Healthy,
        launch_method: METHOD_PROTON_RUN.into(),
        issues: Vec::new(),
        checked_at: String::new(),
    };

    let offline = store
        .with_sqlite_conn("read-only enrich test", |conn| {
            conn.execute_batch("PRAGMA query_only = ON")?;
            let offline =
                enrich_health_report_with_offline(conn, "p", &profile_id, &profile, &mut health);
            conn.execute_batch("PRAGMA query_only = OFF")?;
            offline
        })
        .expect("enrich")
        .expect("offline report");

    assert!(offline.uncached);
    assert!(health
        .issues
        .iter()
        .any(|issue| issue.field == "offline_readiness.trainer_hash_valid"));
}
