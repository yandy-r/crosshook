#![cfg(test)]

//! `record_launch_snapshot`: the manual trainer and game versions carried
//! from the latest snapshot while the trainer hash and build are unchanged.

use rusqlite::params;

use super::test_support::{connection, insert_test_profile_row};
use super::{MetadataStore, VersionSnapshotRow};

const PROFILE: &str = "launch-profile";

fn store_with_profile() -> MetadataStore {
    let store = MetadataStore::open_in_memory().unwrap();
    insert_test_profile_row(&connection(&store), PROFILE);
    store
}

/// The prior row: `(build, trainer hash)` with trainer version "2.1" and game
/// version "1.0.4".
fn seed_prior(store: &MetadataStore, build: Option<&str>, hash: Option<&str>) {
    store
        .upsert_version_snapshot(
            PROFILE,
            "70",
            build,
            Some("2.1"),
            hash,
            Some("1.0.4"),
            "matched",
        )
        .unwrap();
}

fn launch(store: &MetadataStore, build: Option<&str>, hash: Option<&str>) -> VersionSnapshotRow {
    store
        .record_launch_snapshot(PROFILE, "70", build, hash, "matched")
        .unwrap();
    store
        .lookup_latest_version_snapshot(PROFILE)
        .unwrap()
        .unwrap()
}

#[test]
fn carries_versions_only_while_hash_and_build_are_known_and_unchanged() {
    // (prior build, prior hash, launch build, launch hash, kept trainer, kept game)
    let cases: [(
        Option<&str>,
        Option<&str>,
        Option<&str>,
        Option<&str>,
        bool,
        bool,
    ); 8] = [
        (Some("b1"), Some("h1"), Some("b1"), Some("h1"), true, true),
        (Some("b1"), Some("h1"), Some("b1"), Some("h2"), false, true),
        (Some("b1"), Some("h1"), Some("b2"), Some("h1"), true, false),
        (Some("b1"), Some("h1"), Some("b2"), Some("h2"), false, false),
        // No hash or build on either side proves nothing.
        (None, None, None, None, false, false),
        // An empty build is no build.
        (Some(""), Some("h1"), None, Some("h1"), true, false),
        (Some(""), Some("h1"), Some(""), Some("h1"), true, false),
        // Unreadable trainer now: the file may have changed.
        (Some("b1"), Some("h1"), Some("b1"), None, false, true),
    ];
    for (i, (prior_build, prior_hash, build, hash, keeps_trainer, keeps_game)) in
        cases.into_iter().enumerate()
    {
        let store = store_with_profile();
        seed_prior(&store, prior_build, prior_hash);
        let row = launch(&store, build, hash);
        assert_eq!(
            row.trainer_version.as_deref(),
            keeps_trainer.then_some("2.1"),
            "case {i}: trainer version"
        );
        assert_eq!(
            row.human_game_ver.as_deref(),
            keeps_game.then_some("1.0.4"),
            "case {i}: game version"
        );
        assert_eq!(
            row.steam_build_id.as_deref(),
            build.filter(|b| !b.is_empty())
        );
        assert_eq!(row.trainer_file_hash.as_deref(), hash);
        assert_eq!(row.status, "matched");
        assert_eq!(row.steam_app_id, "70");
    }
}

#[test]
fn game_version_is_dropped_when_the_steam_app_changed() {
    let store = store_with_profile();
    seed_prior(&store, Some("b1"), Some("h1"));
    store
        .record_launch_snapshot(PROFILE, "80", Some("b1"), Some("h1"), "matched")
        .unwrap();
    let row = store
        .lookup_latest_version_snapshot(PROFILE)
        .unwrap()
        .unwrap();
    assert_eq!(row.human_game_ver, None, "same build id, different game");
    assert_eq!(row.trainer_version.as_deref(), Some("2.1"));
}

#[test]
fn an_unknown_build_keeps_the_recorded_baseline() {
    // YAN-1496: no readable manifest at launch must not erase the build.
    let store = store_with_profile();
    seed_prior(&store, Some("b1"), Some("h1"));
    let row = launch(&store, None, Some("h1"));
    assert_eq!(row.steam_build_id.as_deref(), Some("b1"));
    assert_eq!(row.human_game_ver.as_deref(), Some("1.0.4"));
    assert_eq!(row.trainer_version.as_deref(), Some("2.1"));

    let row = launch(&store, Some(""), Some("h1"));
    assert_eq!(
        row.steam_build_id.as_deref(),
        Some("b1"),
        "empty is unknown"
    );
}

#[test]
fn an_unknown_build_is_not_carried_across_steam_apps() {
    let store = store_with_profile();
    seed_prior(&store, Some("b1"), Some("h1"));
    store
        .record_launch_snapshot(PROFILE, "80", None, Some("h1"), "matched")
        .unwrap();
    let row = store
        .lookup_latest_version_snapshot(PROFILE)
        .unwrap()
        .unwrap();
    assert_eq!(row.steam_build_id, None);
    assert_eq!(row.human_game_ver, None);
}

#[test]
fn first_launch_writes_a_row_without_versions() {
    let store = store_with_profile();
    let row = launch(&store, Some("b1"), Some("h1"));
    assert_eq!(row.trainer_version, None);
    assert_eq!(row.human_game_ver, None);
    assert_eq!(row.steam_build_id.as_deref(), Some("b1"));
}

#[test]
fn a_version_set_before_any_hash_was_recorded_is_not_carried() {
    // Set before the first launch: no recorded hash to prove the trainer
    // file is the same one.
    let store = store_with_profile();
    store.record_trainer_version(PROFILE, "2.1").unwrap();
    let row = launch(&store, None, Some("h1"));
    assert_eq!(row.trainer_version, None);
}

#[test]
fn carries_from_the_last_inserted_row_when_the_clock_went_backwards() {
    let store = store_with_profile();
    {
        let conn = connection(&store);
        for (version, checked_at) in [
            ("stale", "2030-01-01T00:00:00+00:00"),
            ("current", "2024-01-01T00:00:00+00:00"),
        ] {
            conn.execute(
                "INSERT INTO version_snapshots
                     (profile_id, steam_app_id, steam_build_id, trainer_version,
                      trainer_file_hash, status, checked_at)
                 VALUES (?1, '70', 'b1', ?2, 'h1', 'matched', ?3)",
                params![PROFILE, version, checked_at],
            )
            .unwrap();
        }
    }
    let row = launch(&store, Some("b1"), Some("h1"));
    assert_eq!(row.trainer_version.as_deref(), Some("current"));
}
