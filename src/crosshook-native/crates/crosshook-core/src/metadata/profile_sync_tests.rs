#![cfg(test)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};

use rusqlite::params;
use tempfile::tempdir;

use super::test_support::{connection, sample_profile};
use super::{MetadataStore, MetadataStoreError, SyncSource};
use crate::profile::ProfileStore;

#[test]
fn test_observe_profile_write_creates_row() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let path = std::path::Path::new("/profiles/elden-ring.toml");

    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();

    let conn = connection(&store);
    let (profile_id, current_filename, game_name, launch_method): (
        String,
        String,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT profile_id, current_filename, game_name, launch_method FROM profiles WHERE current_filename = ?1",
            params!["elden-ring"],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();

    assert!(!profile_id.trim().is_empty());
    assert_eq!(current_filename, "elden-ring");
    assert_eq!(game_name.as_deref(), Some("Elden Ring"));
    assert_eq!(launch_method.as_deref(), Some("steam_applaunch"));
}

#[test]
fn test_observe_profile_write_idempotent() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let path = std::path::Path::new("/profiles/elden-ring.toml");

    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();
    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();

    let conn = connection(&store);
    let row_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM profiles WHERE current_filename = ?1",
            params!["elden-ring"],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(row_count, 1);
}

#[test]
fn test_observe_profile_rename_creates_history() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let old_path = std::path::Path::new("/profiles/old-name.toml");
    let new_path = std::path::Path::new("/profiles/new-name.toml");

    store
        .observe_profile_write("old-name", &profile, old_path, SyncSource::AppWrite, None)
        .unwrap();
    store
        .observe_profile_rename("old-name", "new-name", old_path, new_path)
        .unwrap();

    let conn = connection(&store);
    let renamed_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM profiles WHERE current_filename = ?1",
            params!["new-name"],
            |row| row.get(0),
        )
        .unwrap();
    let history: (String, String, String, String) = conn
        .query_row(
            "SELECT old_name, new_name, old_path, new_path FROM profile_name_history",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();

    assert_eq!(renamed_count, 1);
    assert_eq!(history.0, "old-name");
    assert_eq!(history.1, "new-name");
    assert_eq!(history.2, old_path.to_string_lossy());
    assert_eq!(history.3, new_path.to_string_lossy());
}

#[test]
fn test_observe_profile_rename_onto_deleted_name_keeps_renamed_profile_metadata() {
    let temp_dir = tempdir().unwrap();
    let store = MetadataStore::open_in_memory().unwrap();
    let profile_store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    let profile = sample_profile();
    let game_path = profile_store.base_path.join("Game.toml");
    let copy_path = profile_store.base_path.join("Game (Copy).toml");

    store
        .observe_profile_write("Game", &profile, &game_path, SyncSource::AppWrite, None)
        .unwrap();
    let deleted_id = store.lookup_profile_id("Game").unwrap().unwrap();
    store.observe_profile_delete("Game").unwrap();
    store
        .observe_profile_write(
            "Game (Copy)",
            &profile,
            &copy_path,
            SyncSource::AppDuplicate,
            None,
        )
        .unwrap();
    let copy_id = store.lookup_profile_id("Game (Copy)").unwrap().unwrap();

    store
        .observe_profile_rename("Game (Copy)", "Game", &copy_path, &game_path)
        .unwrap();

    assert_eq!(
        store.lookup_profile_id("Game").unwrap(),
        Some(copy_id.clone())
    );
    assert_eq!(store.lookup_profile_id("Game (Copy)").unwrap(), None);
    {
        let conn = connection(&store);
        let (tombstone_name, deleted_at): (String, Option<String>) = conn
            .query_row(
                "SELECT current_filename, deleted_at FROM profiles WHERE profile_id = ?1",
                params![deleted_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(tombstone_name, format!("Game:deleted:{deleted_id}"));
        assert!(deleted_at.is_some());
    }

    // The next startup census must keep the renamed profile's own row and
    // must not revive the deleted profile's row.
    profile_store.save("Game", &profile).unwrap();
    let report = store.sync_profiles_from_store(&profile_store).unwrap();

    assert!(report.errors.is_empty());
    assert_eq!(report.deleted, 0);
    assert_eq!(store.lookup_profile_id("Game").unwrap(), Some(copy_id));
    let conn = connection(&store);
    let deleted_still_tombstoned: bool = conn
        .query_row(
            "SELECT deleted_at IS NOT NULL FROM profiles WHERE profile_id = ?1",
            params![deleted_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(deleted_still_tombstoned);
}

#[test]
fn test_observe_profile_rename_onto_active_name_fails_without_changes() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let a_path = std::path::Path::new("/profiles/a.toml");
    let b_path = std::path::Path::new("/profiles/b.toml");

    store
        .observe_profile_write("a", &profile, a_path, SyncSource::AppWrite, None)
        .unwrap();
    store
        .observe_profile_write("b", &profile, b_path, SyncSource::AppWrite, None)
        .unwrap();
    let a_id = store.lookup_profile_id("a").unwrap();
    let b_id = store.lookup_profile_id("b").unwrap();

    assert!(store
        .observe_profile_rename("a", "b", a_path, b_path)
        .is_err());

    assert_eq!(store.lookup_profile_id("a").unwrap(), a_id);
    assert_eq!(store.lookup_profile_id("b").unwrap(), b_id);
    let conn = connection(&store);
    let history_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM profile_name_history", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(history_rows, 0);
}

#[test]
fn test_observe_profile_delete_tombstones() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let path = std::path::Path::new("/profiles/elden-ring.toml");

    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();
    store.observe_profile_delete("elden-ring").unwrap();

    let conn = connection(&store);
    let (row_count, deleted_at): (i64, Option<String>) = conn
        .query_row(
            "SELECT COUNT(*), MAX(deleted_at) FROM profiles WHERE current_filename = ?1",
            params!["elden-ring"],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();

    assert_eq!(row_count, 1);
    assert!(deleted_at.is_some());
}

#[test]
fn test_sync_profiles_from_store() {
    let temp_dir = tempdir().unwrap();
    let store = MetadataStore::open_in_memory().unwrap();
    let profile_store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    let profile = sample_profile();

    profile_store.save("alpha", &profile).unwrap();
    profile_store.save("beta", &profile).unwrap();
    profile_store.save("gamma", &profile).unwrap();

    let report = store.sync_profiles_from_store(&profile_store).unwrap();

    let conn = connection(&store);
    let row_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM profiles", [], |row| row.get(0))
        .unwrap();

    assert_eq!(report.profiles_seen, 3);
    assert_eq!(report.created, 3);
    assert_eq!(report.updated, 0);
    assert_eq!(report.deleted, 0);
    assert!(report.errors.is_empty());
    assert_eq!(row_count, 3);
}

#[test]
fn test_unavailable_store_noop() {
    let temp_dir = tempdir().unwrap();
    let store = MetadataStore::disabled();
    let profile = sample_profile();
    let profile_store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));

    assert!(store
        .observe_profile_write(
            "elden-ring",
            &profile,
            std::path::Path::new("/profiles/elden-ring.toml"),
            SyncSource::AppWrite,
            None,
        )
        .is_ok());
    assert!(store
        .observe_profile_rename(
            "elden-ring",
            "elden-ring-renamed",
            std::path::Path::new("/profiles/elden-ring.toml"),
            std::path::Path::new("/profiles/elden-ring-renamed.toml"),
        )
        .is_ok());
    assert!(store.observe_profile_delete("elden-ring").is_ok());

    let report = store.sync_profiles_from_store(&profile_store).unwrap();
    assert_eq!(report.profiles_seen, 0);
    assert_eq!(report.created, 0);
    assert_eq!(report.updated, 0);
    assert_eq!(report.deleted, 0);
    assert!(report.errors.is_empty());
}

#[test]
fn test_file_permissions() {
    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("metadata.db");

    let _store = MetadataStore::with_path(&db_path).unwrap();

    let mode = fs::metadata(&db_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn test_symlink_rejected() {
    let temp_dir = tempdir().unwrap();
    let target_path = temp_dir.path().join("real-metadata.db");
    let symlink_path = temp_dir.path().join("metadata.db");

    fs::write(&target_path, b"").unwrap();
    symlink(&target_path, &symlink_path).unwrap();

    let error = match MetadataStore::with_path(&symlink_path) {
        Ok(_) => panic!("expected metadata symlink path to be rejected"),
        Err(error) => error,
    };
    assert!(matches!(error, MetadataStoreError::SymlinkDetected(path) if path == symlink_path));
}

#[test]
fn test_import_source_survives_census_and_saves() {
    let temp_dir = tempdir().unwrap();
    let store = MetadataStore::open_in_memory().unwrap();
    let profile_store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    let profile = sample_profile();
    profile_store.save("imported", &profile).unwrap();
    let path = temp_dir.path().join("profiles/imported.toml");

    store
        .observe_profile_write("imported", &profile, &path, SyncSource::Import, None)
        .unwrap();
    store.sync_profiles_from_store(&profile_store).unwrap();
    assert_eq!(
        store.query_profile_source("imported").unwrap().as_deref(),
        Some("import"),
        "the startup census must keep the import provenance"
    );

    store
        .observe_profile_write("imported", &profile, &path, SyncSource::AppWrite, None)
        .unwrap();
    assert_eq!(
        store.query_profile_source("imported").unwrap().as_deref(),
        Some("import"),
        "a later save must keep the import provenance"
    );
}

#[test]
fn test_import_over_existing_profile_sets_import_source() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let path = std::path::Path::new("/profiles/elden-ring.toml");

    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();
    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::Import, None)
        .unwrap();

    assert_eq!(
        store.query_profile_source("elden-ring").unwrap().as_deref(),
        Some("import")
    );
}

#[test]
fn test_write_over_tombstone_replaces_source() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let path = std::path::Path::new("/profiles/elden-ring.toml");
    let origin_path = std::path::Path::new("/profiles/origin.toml");

    store
        .observe_profile_write("origin", &profile, origin_path, SyncSource::AppWrite, None)
        .unwrap();
    let origin_id = store.lookup_profile_id("origin").unwrap().unwrap();
    store
        .observe_profile_write(
            "elden-ring",
            &profile,
            path,
            SyncSource::AppDuplicate,
            Some(&origin_id),
        )
        .unwrap();
    store.observe_profile_delete("elden-ring").unwrap();
    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();

    assert_eq!(
        store.query_profile_source("elden-ring").unwrap().as_deref(),
        Some("app_write"),
        "a new profile under a deleted profile's name gets its own provenance"
    );
    let conn = connection(&store);
    let source_profile_id: Option<String> = conn
        .query_row(
            "SELECT source_profile_id FROM profiles WHERE current_filename = ?1",
            params!["elden-ring"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(source_profile_id, None);
}

/// YAN-3553: exchange and Steam imports replace provenance like the other
/// imports, but record their own source; only a community tap import carries
/// `import`.
#[test]
fn test_each_import_kind_sets_its_own_source() {
    let store = MetadataStore::open_in_memory().unwrap();
    let profile = sample_profile();
    let path = std::path::Path::new("/profiles/elden-ring.toml");

    store
        .observe_profile_write("elden-ring", &profile, path, SyncSource::AppWrite, None)
        .unwrap();
    for (source, expected) in [
        (SyncSource::ExchangeImport, "exchange_import"),
        (SyncSource::SteamImport, "steam_import"),
        (SyncSource::LutrisImport, "lutris_import"),
        (SyncSource::Import, "import"),
    ] {
        assert!(source.sets_provenance(), "{expected} must set provenance");
        assert_eq!(source.as_str(), expected);
        store
            .observe_profile_write("elden-ring", &profile, path, source, None)
            .unwrap();
        assert_eq!(
            store.query_profile_source("elden-ring").unwrap().as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn test_only_the_community_import_source_is_a_community_import() {
    for source in [
        SyncSource::AppWrite,
        SyncSource::AppRename,
        SyncSource::AppDuplicate,
        SyncSource::AppDelete,
        SyncSource::FilesystemScan,
        SyncSource::ExchangeImport,
        SyncSource::SteamImport,
        SyncSource::LutrisImport,
        SyncSource::InitialCensus,
        SyncSource::AppMigration,
    ] {
        assert!(
            !SyncSource::is_community_import_source(source.as_str()),
            "{} is not a community import",
            source.as_str()
        );
    }
    assert!(SyncSource::is_community_import_source(
        SyncSource::Import.as_str()
    ));
}
