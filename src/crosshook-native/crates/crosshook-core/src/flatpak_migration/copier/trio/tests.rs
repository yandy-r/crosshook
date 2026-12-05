//! Kill-safety tests for the metadata DB trio import: a simulated kill at
//! every checkpoint, then a clean run.

use super::*;
use tempfile::{tempdir, TempDir};

const DB: &[u8] = b"host-db-complete";
const WAL: &[u8] = b"host-wal";
const SHM: &[u8] = b"host-shm";
const KEY: &[u8] = b"host-key";

fn write(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A host with the full trio and a key, and a sandbox with a leftover key.
fn fixture() -> (TempDir, TempDir) {
    let host = tempdir().unwrap();
    let sandbox = tempdir().unwrap();
    write(&host.path().join("crosshook/metadata.db"), DB);
    write(&host.path().join("crosshook/metadata.db-wal"), WAL);
    write(&host.path().join("crosshook/metadata.db-shm"), SHM);
    write(&host.path().join("crosshook/config_history_hmac.key"), KEY);
    write(
        &sandbox.path().join("crosshook/config_history_hmac.key"),
        b"leftover-key",
    );
    (host, sandbox)
}

fn run(host: &Path, sandbox: &Path, stop_at: Option<usize>) -> (TrioOutcome, Vec<Checkpoint>) {
    let mut seen = Vec::new();
    let outcome = import_db_trio_with(host, sandbox, &ImportLock::for_test(sandbox), &mut |cp| {
        seen.push(cp);
        if Some(seen.len() - 1) == stop_at {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .expect("import must not fail");
    (outcome, seen)
}

fn dir_names(sandbox: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(sandbox.join("crosshook"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn assert_complete_import(sandbox: &Path) {
    let dir = sandbox.join("crosshook");
    assert_eq!(fs::read(dir.join("metadata.db")).unwrap(), DB);
    assert_eq!(fs::read(dir.join("metadata.db-wal")).unwrap(), WAL);
    assert_eq!(fs::read(dir.join("metadata.db-shm")).unwrap(), SHM);
    let key = dir.join("config_history_hmac.key");
    assert_eq!(fs::read(&key).unwrap(), KEY);
    assert_eq!(
        fs::metadata(&key).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        !dir_names(sandbox).iter().any(|n| n.contains(TEMP_SUFFIX)),
        "no import temps survive: {:?}",
        dir_names(sandbox)
    );
}

#[test]
fn full_import_passes_every_checkpoint_in_order() {
    let (host, sandbox) = fixture();
    let (outcome, seen) = run(host.path(), sandbox.path(), None);
    assert_eq!(outcome, TrioOutcome::Imported);
    assert_eq!(
        seen,
        vec![
            Checkpoint::Staged("crosshook/metadata.db"),
            Checkpoint::Staged("crosshook/metadata.db-wal"),
            Checkpoint::Staged("crosshook/metadata.db-shm"),
            Checkpoint::Staged("crosshook/config_history_hmac.key"),
            Checkpoint::KeyOrphaned,
            Checkpoint::Placed("crosshook/config_history_hmac.key"),
            Checkpoint::Placed("crosshook/metadata.db-wal"),
            Checkpoint::Placed("crosshook/metadata.db-shm"),
        ]
    );
    assert_complete_import(sandbox.path());
}

#[test]
fn a_kill_at_any_checkpoint_leaves_no_db_and_the_next_run_imports_again() {
    let all = {
        let (host, sandbox) = fixture();
        run(host.path(), sandbox.path(), None).1
    };
    assert!(!all.is_empty());
    for (index, checkpoint) in all.iter().enumerate() {
        let (host, sandbox) = fixture();
        let (outcome, _) = run(host.path(), sandbox.path(), Some(index));
        assert_eq!(outcome, TrioOutcome::Interrupted, "{checkpoint:?}");
        assert!(
            !sandbox.path().join("crosshook/metadata.db").exists(),
            "killed at {checkpoint:?}: no .db may be visible"
        );

        let (outcome, _) = run(host.path(), sandbox.path(), None);
        assert_eq!(outcome, TrioOutcome::Imported, "rerun after {checkpoint:?}");
        assert_complete_import(sandbox.path());
        // The leftover key is never deleted, whichever step was killed.
        let orphans: Vec<_> = dir_names(sandbox.path())
            .into_iter()
            .filter(|n| n.starts_with("config_history_hmac.key.orphaned-"))
            .collect();
        let contents: Vec<Vec<u8>> = orphans
            .iter()
            .map(|n| fs::read(sandbox.path().join("crosshook").join(n)).unwrap())
            .collect();
        assert!(
            contents.iter().any(|c| c == b"leftover-key"),
            "killed at {checkpoint:?}: leftover key lost, orphans {orphans:?}"
        );
    }
}

#[test]
fn a_truncated_temp_from_a_killed_copy_is_swept_not_imported() {
    let (host, sandbox) = fixture();
    let dir = sandbox.path().join("crosshook");
    // A copy killed mid-write: a short temp under a foreign pid.
    write(&dir.join("metadata.db.importing-424242-0"), b"host-d");
    write(&dir.join("metadata.db-wal.importing-424242-1"), b"ho");

    let (outcome, _) = run(host.path(), sandbox.path(), None);

    assert_eq!(outcome, TrioOutcome::Imported);
    assert_complete_import(sandbox.path());
}

#[test]
fn a_completed_import_is_never_redone() {
    let (host, sandbox) = fixture();
    run(host.path(), sandbox.path(), None);
    write(&host.path().join("crosshook/metadata.db"), b"newer-host-db");

    let (outcome, seen) = run(host.path(), sandbox.path(), None);

    assert_eq!(outcome, TrioOutcome::Skipped);
    assert!(seen.is_empty());
    assert_complete_import(sandbox.path());
}

#[test]
fn a_failed_db_rename_rolls_back_every_placed_member_and_restores_the_key() {
    let (host, sandbox) = fixture();
    let db_dst = sandbox.path().join("crosshook/metadata.db");
    // Just before the commit point, a non-empty directory at the `.db` path
    // makes the final rename fail.
    let result = import_db_trio_with(
        host.path(),
        sandbox.path(),
        &ImportLock::for_test(sandbox.path()),
        &mut |cp| {
            if cp == Checkpoint::Placed("crosshook/metadata.db-shm") {
                fs::create_dir_all(db_dst.join("blocker")).unwrap();
            }
            ControlFlow::Continue(())
        },
    );

    assert!(matches!(result, Err(FlatpakMigrationError::Io { .. })));
    let dir = sandbox.path().join("crosshook");
    assert!(!dir.join("metadata.db-wal").exists());
    assert!(!dir.join("metadata.db-shm").exists());
    assert_eq!(
        fs::read(dir.join("config_history_hmac.key")).unwrap(),
        b"leftover-key"
    );
    assert_eq!(
        dir_names(sandbox.path()),
        vec!["config_history_hmac.key", "metadata.db"],
        "only the restored key and the blocker remain"
    );
}

#[test]
fn a_rerun_after_the_key_was_placed_orphans_only_the_original_leftover() {
    let stop = {
        let (host, sandbox) = fixture();
        run(host.path(), sandbox.path(), None)
            .1
            .iter()
            .position(|cp| *cp == Checkpoint::Placed("crosshook/config_history_hmac.key"))
            .unwrap()
    };
    let (host, sandbox) = fixture();
    run(host.path(), sandbox.path(), Some(stop));
    run(host.path(), sandbox.path(), None);

    assert_complete_import(sandbox.path());
    let orphans: Vec<_> = dir_names(sandbox.path())
        .into_iter()
        .filter(|n| n.starts_with("config_history_hmac.key.orphaned-"))
        .collect();
    assert_eq!(
        orphans.len(),
        1,
        "the host key copy is not orphaned: {orphans:?}"
    );
    assert_eq!(
        fs::read(sandbox.path().join("crosshook").join(&orphans[0])).unwrap(),
        b"leftover-key"
    );
}

#[test]
fn a_failed_db_copy_leaves_no_temp_no_db_and_the_key_untouched() {
    let (host, sandbox) = fixture();
    let host_db = host.path().join("crosshook/metadata.db");
    fs::remove_file(&host_db).unwrap();
    // Exists, but cannot be read as a file.
    fs::create_dir_all(&host_db).unwrap();

    let result = import_db_trio(
        host.path(),
        sandbox.path(),
        &ImportLock::for_test(sandbox.path()),
    );

    assert!(matches!(result, Err(FlatpakMigrationError::Io { .. })));
    assert_eq!(dir_names(sandbox.path()), vec!["config_history_hmac.key"]);
    assert_eq!(
        fs::read(sandbox.path().join("crosshook/config_history_hmac.key")).unwrap(),
        b"leftover-key"
    );
}

#[test]
fn temps_are_swept_even_when_the_db_is_already_imported() {
    let (host, sandbox) = fixture();
    run(host.path(), sandbox.path(), None);
    let leaked = sandbox
        .path()
        .join("crosshook/metadata.db-wal.importing-424242-9");
    write(&leaked, b"leaked by a failed rollback");

    let (outcome, _) = run(host.path(), sandbox.path(), None);

    assert_eq!(outcome, TrioOutcome::Skipped);
    assert!(!leaked.exists());
    assert_complete_import(sandbox.path());
}
