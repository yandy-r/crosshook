#![cfg(test)]

use rusqlite::params;

use super::test_support::{connection, insert_test_profile_row};
use super::{MetadataStore, MAX_VERSION_SNAPSHOTS_PER_PROFILE};

#[test]
fn test_version_snapshot_upsert_and_lookup_lifecycle() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "lifecycle-profile");
    }

    store
        .upsert_version_snapshot(
            "lifecycle-profile",
            "99999",
            Some("build-abc"),
            Some("v1.2.3"),
            Some("deadbeef01234567deadbeef01234567deadbeef01234567deadbeef01234567"),
            Some("1.2.3"),
            "matched",
        )
        .unwrap();

    let snapshot = store
        .lookup_latest_version_snapshot("lifecycle-profile")
        .unwrap()
        .expect("snapshot should be present after upsert");

    assert_eq!(snapshot.profile_id, "lifecycle-profile");
    assert_eq!(snapshot.steam_app_id, "99999");
    assert_eq!(snapshot.steam_build_id.as_deref(), Some("build-abc"));
    assert_eq!(snapshot.trainer_version.as_deref(), Some("v1.2.3"));
    assert_eq!(snapshot.status, "matched");
    assert!(!snapshot.checked_at.is_empty());
}

#[test]
fn test_version_snapshot_lookup_returns_latest() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "latest-profile");
    }

    // Insert two snapshots with distinct checked_at values via raw SQL
    // so we can control ordering.
    {
        let conn = connection(&store);
        conn.execute(
            "INSERT INTO version_snapshots
             (profile_id, steam_app_id, steam_build_id, status, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "latest-profile",
                "11111",
                "build-old",
                "untracked",
                "2024-01-01T00:00:00+00:00",
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO version_snapshots
             (profile_id, steam_app_id, steam_build_id, status, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                "latest-profile",
                "11111",
                "build-new",
                "matched",
                "2024-06-01T00:00:00+00:00",
            ],
        )
        .unwrap();
    }

    let snapshot = store
        .lookup_latest_version_snapshot("latest-profile")
        .unwrap()
        .expect("snapshot should be present");

    assert_eq!(snapshot.steam_build_id.as_deref(), Some("build-new"));
    assert_eq!(snapshot.status, "matched");
}

#[test]
fn test_version_snapshot_pruning_at_max_limit() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "prune-profile");
    }

    // Insert MAX+1 rows — the prune step must keep exactly MAX.
    for i in 0..=MAX_VERSION_SNAPSHOTS_PER_PROFILE {
        store
            .upsert_version_snapshot(
                "prune-profile",
                "55555",
                Some(&format!("build-{i:04}")),
                None,
                None,
                None,
                "untracked",
            )
            .unwrap();
    }

    let conn = connection(&store);
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM version_snapshots WHERE profile_id = 'prune-profile'",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(
        count, MAX_VERSION_SNAPSHOTS_PER_PROFILE as i64,
        "row count must be exactly MAX after pruning"
    );
}

#[test]
fn test_acknowledge_version_change_sets_matched() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "ack-profile");
    }

    store
        .upsert_version_snapshot(
            "ack-profile",
            "77777",
            None,
            None,
            None,
            None,
            "game_updated",
        )
        .unwrap();

    // Confirm initial status is game_updated.
    let before = store
        .lookup_latest_version_snapshot("ack-profile")
        .unwrap()
        .unwrap();
    assert_eq!(before.status, "game_updated");

    store.acknowledge_version_change("ack-profile").unwrap();

    let after = store
        .lookup_latest_version_snapshot("ack-profile")
        .unwrap()
        .unwrap();
    assert_eq!(after.status, "matched");
}

#[test]
fn test_load_version_snapshots_for_profiles_returns_latest_per_profile() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "bulk-profile-a");
        insert_test_profile_row(&conn, "bulk-profile-b");
    }

    // Profile A: two snapshots — the second (game_updated) should win.
    {
        let conn = connection(&store);
        conn.execute(
            "INSERT INTO version_snapshots (profile_id, steam_app_id, status, checked_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                "bulk-profile-a",
                "10001",
                "untracked",
                "2024-01-01T00:00:00+00:00",
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO version_snapshots (profile_id, steam_app_id, status, checked_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                "bulk-profile-a",
                "10001",
                "game_updated",
                "2024-06-01T00:00:00+00:00",
            ],
        )
        .unwrap();
    }

    // Profile B: one snapshot.
    {
        let conn = connection(&store);
        conn.execute(
            "INSERT INTO version_snapshots (profile_id, steam_app_id, status, checked_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                "bulk-profile-b",
                "20002",
                "matched",
                "2024-03-01T00:00:00+00:00",
            ],
        )
        .unwrap();
    }

    let snapshots = store.load_version_snapshots_for_profiles().unwrap();

    assert_eq!(snapshots.len(), 2, "should return one row per profile");

    let snap_a = snapshots
        .iter()
        .find(|s| s.profile_id == "bulk-profile-a")
        .expect("profile-a snapshot must be present");
    let snap_b = snapshots
        .iter()
        .find(|s| s.profile_id == "bulk-profile-b")
        .expect("profile-b snapshot must be present");

    // MAX(id) picks the last-inserted row for profile-a, which is game_updated.
    assert_eq!(snap_a.status, "game_updated");
    assert_eq!(snap_b.status, "matched");
}

#[test]
fn test_version_store_disabled_store_noop() {
    let store = MetadataStore::disabled();

    assert!(store
        .upsert_version_snapshot("any-profile", "12345", None, None, None, None, "untracked")
        .is_ok());
    let snapshot = store.lookup_latest_version_snapshot("any-profile").unwrap();
    assert!(snapshot.is_none());
    let snapshots = store.load_version_snapshots_for_profiles().unwrap();
    assert!(snapshots.is_empty());
    assert!(store.acknowledge_version_change("any-profile").is_ok());
}

#[test]
fn test_record_trainer_version_copies_the_newest_snapshot() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "manual-profile");
    }

    store
        .record_trainer_version("manual-profile", "0.9")
        .unwrap();
    let first = store
        .lookup_latest_version_snapshot("manual-profile")
        .unwrap()
        .unwrap();
    assert_eq!(first.trainer_version.as_deref(), Some("0.9"));
    assert_eq!(first.steam_app_id, "");
    assert_eq!(first.steam_build_id, None);
    assert_eq!(first.status, "untracked");

    for (build, status) in [("1", "matched"), ("2", "game_updated")] {
        store
            .upsert_version_snapshot(
                "manual-profile",
                "70",
                Some(build),
                None,
                Some("hash"),
                Some("1.0"),
                status,
            )
            .unwrap();
    }
    store
        .record_trainer_version("manual-profile", "1.1")
        .unwrap();

    let row = store
        .lookup_latest_version_snapshot("manual-profile")
        .unwrap()
        .unwrap();
    assert_eq!(row.trainer_version.as_deref(), Some("1.1"));
    assert_eq!(row.steam_app_id, "70");
    assert_eq!(row.steam_build_id.as_deref(), Some("2"));
    assert_eq!(row.trainer_file_hash.as_deref(), Some("hash"));
    assert_eq!(row.human_game_ver.as_deref(), Some("1.0"));
    assert_eq!(
        row.status, "game_updated",
        "the newest status, not a stale one"
    );
}

#[test]
fn test_latest_snapshot_breaks_checked_at_ties_by_insert_order() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "tie-profile");
        for (build, status) in [("1", "matched"), ("2", "game_updated")] {
            conn.execute(
                "INSERT INTO version_snapshots
                     (profile_id, steam_app_id, steam_build_id, status, checked_at)
                 VALUES ('tie-profile', '70', ?1, ?2, '2024-01-01T00:00:00+00:00')",
                params![build, status],
            )
            .unwrap();
        }
    }

    let latest = store
        .lookup_latest_version_snapshot("tie-profile")
        .unwrap()
        .unwrap();
    assert_eq!(latest.steam_build_id.as_deref(), Some("2"));

    store.record_trainer_version("tie-profile", "1.1").unwrap();
    let row = store
        .lookup_latest_version_snapshot("tie-profile")
        .unwrap()
        .unwrap();
    assert_eq!(row.trainer_version.as_deref(), Some("1.1"));
    assert_eq!(row.steam_build_id.as_deref(), Some("2"));
    assert_eq!(row.status, "game_updated");
}

/// Inserts rows for `profile` in insert order with the given `checked_at`
/// values, so a later row can carry an earlier timestamp (clock went back).
fn insert_rows_with_checked_at(store: &MetadataStore, profile: &str, rows: &[(&str, &str)]) {
    let conn = connection(store);
    for (build, checked_at) in rows {
        conn.execute(
            "INSERT INTO version_snapshots
                 (profile_id, steam_app_id, steam_build_id, status, checked_at)
             VALUES (?1, '70', ?2, 'game_updated', ?3)",
            params![profile, build, checked_at],
        )
        .unwrap();
    }
}

#[test]
fn every_reader_picks_the_last_inserted_row_when_the_clock_went_backwards() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "clock-profile");
    }
    // The newer row (build "new") was written after the clock was set back.
    insert_rows_with_checked_at(
        &store,
        "clock-profile",
        &[
            ("old", "2030-01-01T00:00:00+00:00"),
            ("new", "2024-01-01T00:00:00+00:00"),
        ],
    );

    let latest = store
        .lookup_latest_version_snapshot("clock-profile")
        .unwrap()
        .unwrap();
    assert_eq!(latest.steam_build_id.as_deref(), Some("new"));

    let bulk = store.load_version_snapshots_for_profiles().unwrap();
    assert_eq!(bulk.len(), 1);
    assert_eq!(bulk[0].id, latest.id, "bulk and single readers agree");

    store.acknowledge_version_change("clock-profile").unwrap();
    let statuses: Vec<(String, String)> = {
        let conn = connection(&store);
        let mut stmt = conn
            .prepare(
                "SELECT steam_build_id, status FROM version_snapshots
                 WHERE profile_id = 'clock-profile' ORDER BY id",
            )
            .unwrap();
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        statuses,
        vec![
            ("old".to_string(), "game_updated".to_string()),
            ("new".to_string(), "matched".to_string()),
        ],
        "acknowledge updates the last inserted row only"
    );

    store
        .record_trainer_version("clock-profile", "2.0")
        .unwrap();
    let row = store
        .lookup_latest_version_snapshot("clock-profile")
        .unwrap()
        .unwrap();
    assert_eq!(row.trainer_version.as_deref(), Some("2.0"));
    assert_eq!(
        row.steam_build_id.as_deref(),
        Some("new"),
        "Set copies the last inserted row"
    );
}

#[test]
fn prune_keeps_the_last_inserted_rows_when_the_clock_went_backwards() {
    let store = MetadataStore::open_in_memory().unwrap();
    {
        let conn = connection(&store);
        insert_test_profile_row(&conn, "clock-prune");
    }
    // MAX rows stamped in the far future, as if the clock later went back.
    let future: Vec<(String, String)> = (0..MAX_VERSION_SNAPSHOTS_PER_PROFILE)
        .map(|i| {
            (
                format!("future-{i:02}"),
                "2030-01-01T00:00:00+00:00".to_string(),
            )
        })
        .collect();
    let rows: Vec<(&str, &str)> = future
        .iter()
        .map(|(build, at)| (build.as_str(), at.as_str()))
        .collect();
    insert_rows_with_checked_at(&store, "clock-prune", &rows);

    // Written now (earlier than the future stamps): it must survive the prune.
    store
        .upsert_version_snapshot(
            "clock-prune",
            "70",
            Some("now"),
            None,
            None,
            None,
            "matched",
        )
        .unwrap();

    let latest = store
        .lookup_latest_version_snapshot("clock-prune")
        .unwrap()
        .unwrap();
    assert_eq!(latest.steam_build_id.as_deref(), Some("now"));

    let conn = connection(&store);
    let oldest_kept: String = conn
        .query_row(
            "SELECT steam_build_id FROM version_snapshots
             WHERE profile_id = 'clock-prune' ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(oldest_kept, "future-01", "the first inserted row is pruned");
}
