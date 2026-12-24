#![cfg(test)]
//! YAN-1491: launch stats belong to a profile, not to the name it had when it
//! was launched. They follow renames and never reach a later profile that
//! reuses the name.

use std::path::PathBuf;

use tempfile::tempdir;

use super::test_support::{clean_exit_report, connection, sample_profile};
use super::{MetadataStore, SyncSource};
use crate::launch::diagnostics::models::FailureMode;
use crate::profile::ProfileStore;

/// Every per-profile launch figure, read through both the single-profile and
/// the batch queries. The two must always agree.
#[derive(Debug, PartialEq, Eq)]
struct Stats {
    total: i64,
    failures: i64,
    successes: i64,
    has_last_success: bool,
    history: usize,
}

const NO_LAUNCHES: Stats = Stats {
    total: 0,
    failures: 0,
    successes: 0,
    has_last_success: false,
    history: 0,
};

/// What [`launch_twice`] adds up to.
const ONE_SUCCESS_ONE_FAILURE: Stats = Stats {
    total: 2,
    failures: 1,
    successes: 1,
    has_last_success: true,
    history: 2,
};

fn stats(store: &MetadataStore, name: &str) -> Stats {
    let total = store.query_total_launches_for_profile(name).unwrap();
    let (failures, successes) = store.query_failure_trend_for_profile(name, 30).unwrap();
    let last_success = store.query_last_success_for_profile(name).unwrap();

    let batch_total = store
        .query_total_launches_for_profiles(&[name.to_string()])
        .unwrap()
        .into_iter()
        .find(|(row_name, _)| row_name == name)
        .map_or(0, |(_, count)| count);
    assert_eq!(batch_total, total, "batch and single totals for '{name}'");

    let batch_last_success = store
        .query_last_success_per_profile()
        .unwrap()
        .into_iter()
        .find(|(row_name, _)| row_name == name)
        .map(|(_, finished_at)| finished_at);
    assert_eq!(
        batch_last_success, last_success,
        "batch and single last success for '{name}'"
    );

    // The batch trend lists only profiles with failures.
    let trend = store
        .query_failure_trends(30)
        .unwrap()
        .into_iter()
        .find(|row| row.profile_name == name)
        .map(|row| (row.failures, row.successes));
    let expected_trend = (failures > 0).then_some((failures, successes));
    assert_eq!(trend, expected_trend, "batch and single trend for '{name}'");

    Stats {
        total,
        failures,
        successes,
        has_last_success: last_success.is_some(),
        history: store
            .query_launch_history_for_profile(name, 50)
            .unwrap()
            .len(),
    }
}

fn path_of(name: &str) -> PathBuf {
    PathBuf::from(format!("/profiles/{name}.toml"))
}

fn write(store: &MetadataStore, name: &str, source: SyncSource) {
    store
        .observe_profile_write(name, &sample_profile(), &path_of(name), source, None)
        .unwrap();
}

fn rename(store: &MetadataStore, old_name: &str, new_name: &str) {
    store
        .observe_profile_rename(old_name, new_name, &path_of(old_name), &path_of(new_name))
        .unwrap();
}

/// What the profile writer does for a profile it creates.
fn create(store: &MetadataStore, name: &str, source: SyncSource) {
    store.release_profile_name(name).unwrap();
    write(store, name, source);
}

/// Records one successful and one failed launch of `name`.
fn launch_twice(store: &MetadataStore, name: &str) {
    let ok = store
        .record_launch_started(Some(name), "native", None)
        .unwrap();
    store
        .record_launch_finished(&ok, Some(0), None, &clean_exit_report())
        .unwrap();

    let mut report = clean_exit_report();
    report.exit_info.code = Some(1);
    report.exit_info.failure_mode = FailureMode::NonZeroExit;
    let failed = store
        .record_launch_started(Some(name), "native", None)
        .unwrap();
    store
        .record_launch_finished(&failed, Some(1), None, &report)
        .unwrap();
}

#[test]
fn launch_stats_follow_a_rename_and_skip_a_new_profile_under_the_old_name() {
    let store = MetadataStore::open_in_memory().unwrap();
    write(&store, "a", SyncSource::AppWrite);
    launch_twice(&store, "a");

    rename(&store, "a", "b");
    assert_eq!(stats(&store, "b"), ONE_SUCCESS_ONE_FAILURE);
    assert_eq!(stats(&store, "a"), NO_LAUNCHES);

    create(&store, "a", SyncSource::AppWrite);
    assert_eq!(stats(&store, "a"), NO_LAUNCHES);

    launch_twice(&store, "a");
    assert_eq!(stats(&store, "a"), ONE_SUCCESS_ONE_FAILURE);
    assert_eq!(stats(&store, "b"), ONE_SUCCESS_ONE_FAILURE);
}

#[test]
fn launch_stats_add_up_across_several_renames() {
    let store = MetadataStore::open_in_memory().unwrap();
    write(&store, "a", SyncSource::AppWrite);
    launch_twice(&store, "a");
    rename(&store, "a", "b");
    launch_twice(&store, "b");
    rename(&store, "b", "c");

    assert_eq!(
        stats(&store, "c"),
        Stats {
            total: 4,
            failures: 2,
            successes: 2,
            has_last_success: true,
            history: 4,
        }
    );

    rename(&store, "c", "a");
    assert_eq!(stats(&store, "a").total, 4);
    assert_eq!(stats(&store, "c"), NO_LAUNCHES);
}

#[test]
fn a_new_profile_under_a_used_name_starts_without_launches() {
    // The old profile was deleted in the app, or only its file is gone.
    for deleted_in_app in [true, false] {
        let store = MetadataStore::open_in_memory().unwrap();
        create(&store, "a", SyncSource::AppWrite);
        let old_id = store.lookup_profile_id("a").unwrap().unwrap();
        launch_twice(&store, "a");
        if deleted_in_app {
            store.observe_profile_delete("a").unwrap();
            assert_eq!(stats(&store, "a"), NO_LAUNCHES);
        }

        create(&store, "a", SyncSource::AppWrite);

        assert_eq!(stats(&store, "a"), NO_LAUNCHES);
        assert_ne!(store.lookup_profile_id("a").unwrap(), Some(old_id.clone()));
        // The old profile's launches are kept, just not credited.
        let (tombstone, kept): (String, i64) = connection(&store)
            .query_row(
                "SELECT p.current_filename, COUNT(*) FROM launch_operations o
                 JOIN profiles p ON p.profile_id = o.profile_id
                 WHERE p.profile_id = ?1 AND p.deleted_at IS NOT NULL",
                [&old_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(tombstone, format!("a:deleted:{old_id}"));
        assert_eq!(kept, 2);
    }
}

#[test]
fn releasing_an_unused_name_changes_nothing() {
    let store = MetadataStore::open_in_memory().unwrap();
    write(&store, "b", SyncSource::AppWrite);

    store.release_profile_name("a").unwrap();

    assert!(store.lookup_profile_id("b").unwrap().is_some());
    assert!(store.release_profile_name("../a").is_err());
}

#[test]
fn a_profile_renamed_onto_a_deleted_name_keeps_only_its_own_launches() {
    let store = MetadataStore::open_in_memory().unwrap();
    write(&store, "a", SyncSource::AppWrite);
    launch_twice(&store, "a");
    store.observe_profile_delete("a").unwrap();
    write(&store, "b", SyncSource::AppWrite);

    rename(&store, "b", "a");

    assert_eq!(stats(&store, "a"), NO_LAUNCHES);
}

/// A profile whose file was missing during one startup is the same profile
/// when the file is back at the next one.
#[test]
fn the_census_restores_a_returning_profile_with_its_launches() {
    let temp_dir = tempdir().unwrap();
    let store = MetadataStore::open_in_memory().unwrap();
    let profiles = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    profiles.save("a", &sample_profile()).unwrap();
    store.sync_profiles_from_store(&profiles).unwrap();
    let id = store.lookup_profile_id("a").unwrap();
    launch_twice(&store, "a");

    profiles.delete("a").unwrap();
    store.sync_profiles_from_store(&profiles).unwrap();
    assert_eq!(store.lookup_profile_id("a").unwrap(), None);

    profiles.save("a", &sample_profile()).unwrap();
    store.sync_profiles_from_store(&profiles).unwrap();

    assert_eq!(store.lookup_profile_id("a").unwrap(), id);
    assert_eq!(stats(&store, "a"), ONE_SUCCESS_ONE_FAILURE);
}

/// The CLI can launch a hand-written profile before any census has given it a
/// metadata row, so those launches carry a name but no profile id.
#[test]
fn launches_recorded_before_the_profile_row_follow_the_profile() {
    let store = MetadataStore::open_in_memory().unwrap();
    launch_twice(&store, "a");
    assert_eq!(stats(&store, "a"), ONE_SUCCESS_ONE_FAILURE);

    write(&store, "a", SyncSource::InitialCensus);
    assert_eq!(stats(&store, "a"), ONE_SUCCESS_ONE_FAILURE);

    rename(&store, "a", "b");
    assert_eq!(stats(&store, "b"), ONE_SUCCESS_ONE_FAILURE);
    create(&store, "a", SyncSource::AppWrite);
    assert_eq!(stats(&store, "a"), NO_LAUNCHES);
}

#[test]
fn launches_without_a_profile_id_stay_with_a_deleted_profile() {
    let store = MetadataStore::open_in_memory().unwrap();
    launch_twice(&store, "a");
    write(&store, "a", SyncSource::InitialCensus);
    store.observe_profile_delete("a").unwrap();
    // Recorded while "a" has no live row, so without a profile id.
    launch_twice(&store, "a");

    create(&store, "a", SyncSource::AppWrite);

    assert_eq!(stats(&store, "a"), NO_LAUNCHES);
}
