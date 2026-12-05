#![cfg(test)]

use std::fs;
use std::path::Path;

use tempfile::tempdir;

use super::test_support::{connection, insert_test_profile_row};
use super::MetadataStore;
use crate::offline::{trainer_hash_launch_check, TrainerHashBaselineResult, TrainerHashCache};

const BASELINE: &str = "73294f87fec36870e4bb1a21bc05a91a593ebe27c31c96adc3f92b3e78c97cc1";

#[test]
fn verify_trainer_hash_second_hit_uses_cache() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "profile-1");
    }
    let dir = tempdir().unwrap();
    let path = dir.path().join("trainer.exe");
    fs::write(&path, b"fake-trainer-bytes").unwrap();

    let first = store
        .verify_trainer_hash_for_profile_path("profile-1", &path)
        .unwrap()
        .expect("hash");
    assert!(!first.from_cache);
    assert_eq!(first.hash, BASELINE);

    let second = store
        .verify_trainer_hash_for_profile_path("profile-1", &path)
        .unwrap()
        .expect("hash");
    assert!(second.from_cache);
    assert_eq!(first.hash, second.hash);
}

#[test]
fn host_mount_trainer_hash_path_is_shared() {
    let dir = tempdir().unwrap();
    let trainer = dir.path().join("trainer.exe");
    check_trainer_hash_path(&format!("/run/host{}", trainer.display()), &trainer);
}

#[test]
fn document_portal_trainer_hash_path_is_shared() {
    let dir = tempdir().unwrap();
    let trainer = dir.path().join("trainer.exe");
    let portal_path = "/run/flatpak/doc/test-trainer/trainer.exe";
    crate::platform::with_test_portal_host_path(portal_path, trainer.to_str().unwrap(), || {
        check_trainer_hash_path(portal_path, &trainer);
    });
}

fn check_trainer_hash_path(raw: &str, trainer: &Path) {
    use super::offline_store::{lookup_trainer_hash_cache, upsert_trainer_hash_cache};
    use crate::launch::collect_trainer_hash_launch_warnings;
    use crate::profile::GameProfile;

    const PROFILE_ID: &str = "profile-1";
    const VERIFIED_AT: &str = "2026-01-01T00:00:00+00:00";
    let store = MetadataStore::open_in_memory().unwrap();
    fs::write(trainer, b"fake-trainer-bytes").unwrap();
    let mut profile = GameProfile::default();
    profile.trainer.path = raw.to_owned();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, PROFILE_ID);
        upsert_trainer_hash_cache(
            &conn,
            "legacy",
            PROFILE_ID,
            raw,
            None,
            None,
            BASELINE,
            VERIFIED_AT,
            VERIFIED_AT,
            VERIFIED_AT,
        )
        .unwrap();
    }

    let cache = TrainerHashCache::new(&store, PROFILE_ID);
    let outcome = trainer_hash_launch_check(cache, Path::new(raw), None).unwrap();
    assert_eq!(outcome.baseline, TrainerHashBaselineResult::OkMatched);
    fs::write(trainer, b"changed trainer").unwrap();
    // The launch advisory itself runs readiness first. It must not accept a
    // change before the launch hash check has a chance to show the warning.
    let report = store
        .check_offline_readiness_for_profile("profile-1", PROFILE_ID, &profile)
        .unwrap();
    assert_eq!(report.persist.trainer_present, 1);
    assert_eq!(report.persist.trainer_hash_valid, 1);
    assert!(!report.uncached);
    let issues = collect_trainer_hash_launch_warnings(&store, PROFILE_ID, &profile);
    assert_eq!(
        issues.len(),
        1,
        "launch must compare against the legacy baseline"
    );
    assert_eq!(issues[0].trainer_hash_stored.as_deref(), Some(BASELINE));

    let result = store
        .verify_trainer_hash_for_profile_path(PROFILE_ID, Path::new(raw))
        .unwrap()
        .expect("verify can read the same trainer as launch");
    assert_ne!(result.hash, BASELINE);
    assert!(collect_trainer_hash_launch_warnings(&store, PROFILE_ID, &profile).is_empty());

    let report = store
        .check_offline_readiness_for_profile("profile-1", PROFILE_ID, &profile)
        .unwrap();
    assert_eq!(report.persist.trainer_present, 1);
    assert_eq!(report.persist.trainer_hash_valid, 1);
    let conn = connection(&store);
    let row = lookup_trainer_hash_cache(&conn, PROFILE_ID, trainer.to_str().unwrap())
        .unwrap()
        .expect("canonical baseline");
    assert_eq!(row.sha256_hash, result.hash);
    assert_eq!(row.created_at, VERIFIED_AT);
}

#[test]
fn launch_accepts_the_newer_legacy_baseline_when_both_keys_exist() {
    use super::offline_store::upsert_trainer_hash_cache;

    const PROFILE_ID: &str = "profile-1";
    let store = MetadataStore::open_in_memory().unwrap();
    let dir = tempdir().unwrap();
    let trainer = dir.path().join("trainer.exe");
    let normalized = trainer.to_str().unwrap();
    let raw = format!("/run/host{normalized}");
    fs::write(&trainer, b"fake-trainer-bytes").unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, PROFILE_ID);
        for (cache_id, path, hash, date) in [
            ("old", normalized, "stale-hash", "2026-01-01T00:00:00+00:00"),
            ("new", raw.as_str(), BASELINE, "2026-01-02T00:00:00+00:00"),
        ] {
            upsert_trainer_hash_cache(
                &conn, cache_id, PROFILE_ID, path, None, None, hash, date, date, date,
            )
            .unwrap();
        }
        conn.pragma_update(None, "query_only", true).unwrap();
    }

    let cache = TrainerHashCache::new(&store, PROFILE_ID);
    let community_hash = "00".repeat(32);
    let outcome = trainer_hash_launch_check(cache, Path::new(&raw), Some(&community_hash)).unwrap();
    assert_eq!(outcome.baseline, TrainerHashBaselineResult::OkMatched);
    assert_eq!(outcome.community_advisory.unwrap().expected, community_hash);
    connection(&store)
        .pragma_update(None, "query_only", false)
        .unwrap();

    let outcome = trainer_hash_launch_check(cache, Path::new(&raw), None).unwrap();
    assert_eq!(outcome.baseline, TrainerHashBaselineResult::OkMatched);
    let outcome = trainer_hash_launch_check(cache, &trainer, None).unwrap();
    assert_eq!(outcome.baseline, TrainerHashBaselineResult::OkMatched);
}

#[test]
fn trainer_hash_launch_check_first_baseline() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "launch-pid-1");
    }
    let dir = tempdir().unwrap();
    let path = dir.path().join("trainer.exe");
    fs::write(&path, b"v1-bytes").unwrap();
    let cache = TrainerHashCache::new(&store, "launch-pid-1");
    let out = trainer_hash_launch_check(cache, &path, None).unwrap();
    assert!(matches!(
        out.baseline,
        crate::offline::TrainerHashBaselineResult::FirstBaselineRecorded
    ));
}

#[test]
fn trainer_hash_launch_check_mismatch_after_content_change() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "launch-pid-2");
    }
    let dir = tempdir().unwrap();
    let path = dir.path().join("trainer.exe");
    fs::write(&path, b"v1").unwrap();
    let cache = TrainerHashCache::new(&store, "launch-pid-2");
    trainer_hash_launch_check(cache, &path, None).unwrap();
    fs::write(&path, b"v2-different").unwrap();
    let out = trainer_hash_launch_check(cache, &path, None).unwrap();
    assert!(matches!(
        out.baseline,
        crate::offline::TrainerHashBaselineResult::Mismatch { .. }
    ));
}

#[test]
fn launch_issues_from_trainer_hash_maps_mismatch_and_community() {
    use crate::launch::launch_issues_from_trainer_hash_outcome;
    use crate::offline::{
        TrainerHashBaselineResult, TrainerHashCommunityAdvisory, TrainerHashLaunchOutcome,
    };

    let out = TrainerHashLaunchOutcome {
        baseline: TrainerHashBaselineResult::Mismatch {
            stored_hash: "aa".repeat(32),
            current_hash: "bb".repeat(32),
        },
        community_advisory: Some(TrainerHashCommunityAdvisory {
            expected: "cc".repeat(32),
            current: "dd".repeat(32),
        }),
    };
    let issues = launch_issues_from_trainer_hash_outcome(out);
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0].code.as_deref(), Some("trainer_hash_mismatch"));
    assert_eq!(
        issues[1].code.as_deref(),
        Some("trainer_hash_community_mismatch")
    );
}
