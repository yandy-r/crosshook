//! Tests for the selective data import (`copy_data_subtrees`).

use super::*;
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

fn write(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn copy_data_subtrees_copies_include_and_skips_skip() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    let host = host_root.path();
    let sandbox = sandbox_root.path();
    // Populate include subtrees
    write(&host.join("crosshook/community/taps/demo/README.md"), b"r");
    write(&host.join("crosshook/media/cover.png"), b"i");
    write(&host.join("crosshook/launchers/custom.sh"), b"#!/bin/sh");
    // Populate metadata trio
    write(&host.join("crosshook/metadata.db"), b"sqlite");
    write(&host.join("crosshook/metadata.db-wal"), b"wal");
    // Populate skip subtrees
    write(&host.join("crosshook/prefixes/example/drive_c/x"), b"x");
    write(&host.join("crosshook/artifacts/log.txt"), b"l");
    let (imported, errors) = copy_data_subtrees(host, sandbox, &ImportLock::for_test(sandbox));
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert!(imported.contains(&"crosshook/community"));
    assert!(imported.contains(&"crosshook/media"));
    assert!(imported.contains(&"crosshook/launchers"));
    // Atomic trio: reports once via the representative `.db` entry, but
    // both .db and .db-wal land on disk.
    assert!(imported.contains(&"crosshook/metadata.db"));
    assert!(!imported.contains(&"crosshook/metadata.db-wal"));
    assert!(sandbox.join("crosshook/metadata.db").exists());
    assert!(sandbox.join("crosshook/metadata.db-wal").exists());
    assert!(!sandbox.join("crosshook/prefixes").exists());
    assert!(!sandbox.join("crosshook/artifacts").exists());
}

#[test]
fn copy_data_subtrees_is_idempotent_on_second_run() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/community/a.txt"), b"a");
    let (imp1, errs1) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errs1.is_empty());
    assert!(imp1.contains(&"crosshook/community"));
    let (imp2, errs2) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errs2.is_empty());
    assert!(
        !imp2.contains(&"crosshook/community"),
        "second run should be no-op"
    );
}

#[test]
fn copy_data_subtrees_metadata_db_trio_copied_together() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"db");
    write(&host_root.path().join("crosshook/metadata.db-wal"), b"wal");
    write(&host_root.path().join("crosshook/metadata.db-shm"), b"shm");
    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty());
    // Trio reports as one logical entry (the representative `.db`), but all
    // three files physically land in the sandbox.
    assert_eq!(
        imported
            .iter()
            .filter(|e| e.starts_with("crosshook/metadata.db"))
            .count(),
        1,
        "trio should report once; got {imported:?}"
    );
    assert!(imported.contains(&"crosshook/metadata.db"));
    for name in &[
        "crosshook/metadata.db",
        "crosshook/metadata.db-wal",
        "crosshook/metadata.db-shm",
    ] {
        assert!(sandbox_root.path().join(name).exists());
    }
}

#[test]
fn copy_data_subtrees_carries_hmac_key_with_db_and_forces_0600() {
    use std::os::unix::fs::PermissionsExt;
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"db");
    let host_key = host_root.path().join("crosshook/config_history_hmac.key");
    write(&host_key, &[7_u8; 40]);
    // A lax host mode must not survive into the sandbox.
    fs::set_permissions(&host_key, fs::Permissions::from_mode(0o644)).unwrap();

    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert!(imported.contains(&"crosshook/metadata.db"));
    assert!(!imported.contains(&"crosshook/config_history_hmac.key"));
    let sandbox_key = sandbox_root
        .path()
        .join("crosshook/config_history_hmac.key");
    assert_eq!(fs::read(&sandbox_key).unwrap(), vec![7_u8; 40]);
    assert_eq!(
        fs::metadata(&sandbox_key).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

fn sandbox_orphans(sandbox_root: &Path) -> Vec<PathBuf> {
    fs::read_dir(sandbox_root.join("crosshook"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("config_history_hmac.key.orphaned-")
        })
        .collect()
}

#[test]
fn leftover_sandbox_key_is_orphaned_and_host_key_wins() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"db");
    write(
        &host_root.path().join("crosshook/config_history_hmac.key"),
        b"host-key",
    );
    let sandbox_key = sandbox_root
        .path()
        .join("crosshook/config_history_hmac.key");
    write(&sandbox_key, b"sandbox-key");

    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert!(imported.contains(&"crosshook/metadata.db"));
    assert_eq!(
        fs::read(sandbox_root.path().join("crosshook/metadata.db")).unwrap(),
        b"db"
    );
    assert_eq!(fs::read(&sandbox_key).unwrap(), b"host-key");
    let orphans = sandbox_orphans(sandbox_root.path());
    assert_eq!(orphans.len(), 1, "orphan must be preserved: {orphans:?}");
    assert_eq!(fs::read(&orphans[0]).unwrap(), b"sandbox-key");
}

#[test]
fn leftover_sandbox_key_is_orphaned_without_host_key() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"db");
    let sandbox_key = sandbox_root
        .path()
        .join("crosshook/config_history_hmac.key");
    write(&sandbox_key, b"sandbox-key");

    let (_, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    // Next open creates a fresh key with the correct epoch.
    assert!(!sandbox_key.exists());
    assert_eq!(sandbox_orphans(sandbox_root.path()).len(), 1);
}

#[test]
fn failed_host_key_copy_restores_orphaned_sandbox_key() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"db");
    // A directory in place of the host key makes the key copy fail.
    fs::create_dir_all(host_root.path().join("crosshook/config_history_hmac.key")).unwrap();
    let sandbox_key = sandbox_root
        .path()
        .join("crosshook/config_history_hmac.key");
    write(&sandbox_key, b"sandbox-key");

    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert_eq!(errors.len(), 1, "expected key copy failure, got {errors:?}");
    assert!(!imported.contains(&"crosshook/metadata.db"));
    assert!(!sandbox_root.path().join("crosshook/metadata.db").exists());
    assert_eq!(fs::read(&sandbox_key).unwrap(), b"sandbox-key");
    assert!(sandbox_orphans(sandbox_root.path()).is_empty());
}

#[test]
fn key_is_not_copied_without_db_import() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"new-db");
    write(
        &host_root.path().join("crosshook/config_history_hmac.key"),
        b"host-key",
    );
    write(
        &sandbox_root.path().join("crosshook/metadata.db"),
        b"old-db",
    );

    let (_, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty());
    assert!(!sandbox_root
        .path()
        .join("crosshook/config_history_hmac.key")
        .exists());
}

#[test]
fn failed_trio_copy_never_removes_pre_existing_sandbox_key() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"db");
    // A directory in place of the host WAL makes its copy fail after the .db.
    fs::create_dir_all(host_root.path().join("crosshook/metadata.db-wal")).unwrap();
    let sandbox_key = sandbox_root
        .path()
        .join("crosshook/config_history_hmac.key");
    write(&sandbox_key, b"sandbox-key");

    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert_eq!(errors.len(), 1, "expected trio failure, got {errors:?}");
    assert!(!imported.contains(&"crosshook/metadata.db"));
    assert!(!sandbox_root.path().join("crosshook/metadata.db").exists());
    assert_eq!(fs::read(&sandbox_key).unwrap(), b"sandbox-key");
}

#[test]
fn copy_data_subtrees_trio_atomic_idempotency_on_partial_sandbox() {
    // Sandbox already has the `.db` (e.g. from a previous run) but no
    // wal/shm. The host has a full trio. Atomic idempotency must skip all
    // three — copying only the host wal/shm on top of a stale sandbox .db
    // would be a SQLite journal-replay corruption risk.
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"new-db");
    write(
        &host_root.path().join("crosshook/metadata.db-wal"),
        b"new-wal",
    );
    write(
        &host_root.path().join("crosshook/metadata.db-shm"),
        b"new-shm",
    );
    write(
        &sandbox_root.path().join("crosshook/metadata.db"),
        b"old-db",
    );
    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert!(
        !imported.contains(&"crosshook/metadata.db"),
        "partial-sandbox trio must be skipped entirely"
    );
    assert!(!sandbox_root
        .path()
        .join("crosshook/metadata.db-wal")
        .exists());
    assert!(!sandbox_root
        .path()
        .join("crosshook/metadata.db-shm")
        .exists());
    // The pre-existing sandbox .db is untouched.
    assert_eq!(
        fs::read(sandbox_root.path().join("crosshook/metadata.db")).unwrap(),
        b"old-db",
    );
}

#[test]
fn copy_data_subtrees_trio_absent_on_host_is_noop() {
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    // Orphan wal with no .db on host — must be ignored, not imported.
    write(
        &host_root.path().join("crosshook/metadata.db-wal"),
        b"orphan",
    );
    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty());
    assert!(!imported.iter().any(|e| e.starts_with("crosshook/metadata")));
    assert!(!sandbox_root
        .path()
        .join("crosshook/metadata.db-wal")
        .exists());
}

#[test]
fn trio_left_by_a_killed_import_without_its_db_is_imported_again() {
    // A run killed after the companions landed (or an old run killed mid
    // copy) leaves trio members but no `.db`. That is not an import: the next
    // run must replace the leftovers with the host trio.
    let host_root = tempdir().unwrap();
    let sandbox_root = tempdir().unwrap();
    write(&host_root.path().join("crosshook/metadata.db"), b"host-db");
    write(
        &host_root.path().join("crosshook/metadata.db-wal"),
        b"host-wal",
    );
    write(
        &sandbox_root.path().join("crosshook/metadata.db-wal"),
        b"trunc",
    );
    write(
        &sandbox_root.path().join("crosshook/metadata.db-shm"),
        b"stale-shm",
    );

    let (imported, errors) = copy_data_subtrees(
        host_root.path(),
        sandbox_root.path(),
        &ImportLock::for_test(sandbox_root.path()),
    );
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert!(imported.contains(&"crosshook/metadata.db"));
    let sandbox = sandbox_root.path().join("crosshook");
    assert_eq!(fs::read(sandbox.join("metadata.db")).unwrap(), b"host-db");
    assert_eq!(
        fs::read(sandbox.join("metadata.db-wal")).unwrap(),
        b"host-wal"
    );
    assert!(
        !sandbox.join("metadata.db-shm").exists(),
        "a stale shm must not be paired with the imported db"
    );
}
