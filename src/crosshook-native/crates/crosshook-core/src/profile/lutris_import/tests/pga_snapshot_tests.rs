//! `pga.db` snapshots respect SQLite's locking and journals.

use std::fs::{self, File, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixListener;

use rusqlite::Connection;
use tempfile::TempDir;

use super::paths::write_pga_db;
use crate::profile::lutris_import::paths::read_pga_games;
use crate::profile::LutrisImportError;

const ROWS: usize = 200;
const SIDECARS: [&str; 3] = ["pga.db-journal", "pga.db-wal", "pga.db-shm"];

/// A `pga.db` with [`ROWS`] games named `original-N`.
fn fixture() -> TempDir {
    let tmp = TempDir::new().expect("tempdir");
    write_pga_db(tmp.path(), &[]);
    let conn = Connection::open(tmp.path().join("pga.db")).expect("open fixture");
    for index in 0..ROWS {
        conn.execute(
            "INSERT INTO games (name, slug, runner, directory, configpath)
             VALUES (?1, ?1, 'wine', '/games', ?1)",
            [format!("original-{index}-{}", "x".repeat(200))],
        )
        .expect("insert row");
    }
    tmp
}

fn message(error: LutrisImportError) -> String {
    match error {
        LutrisImportError::Pga { message } => message,
        other => panic!("expected a Pga error, got {other:?}"),
    }
}

fn assert_sidecar_refused(tmp: &TempDir, sidecar: &str) {
    let Err(error) = read_pga_games(tmp.path()) else {
        panic!("import succeeded with an invalid {sidecar}");
    };
    assert_eq!(
        message(error),
        "failed to inspect database sidecar",
        "{sidecar}"
    );
}

#[test]
fn database_without_sidecars_is_read() {
    let tmp = fixture();
    for sidecar in SIDECARS {
        assert!(!tmp.path().join(sidecar).exists());
    }
    assert_eq!(
        read_pga_games(tmp.path()).expect("read clean db").len(),
        ROWS
    );
}

#[test]
fn unreadable_sidecars_are_refused() {
    for sidecar in SIDECARS {
        let tmp = fixture();
        let path = tmp.path().join(sidecar);
        fs::write(&path, b"sidecar").expect("write sidecar");
        fs::set_permissions(&path, Permissions::from_mode(0o000)).expect("revoke read permission");

        match File::open(&path) {
            Err(error) => {
                assert_eq!(error.kind(), ErrorKind::PermissionDenied);
                assert_sidecar_refused(&tmp, sidecar);
            }
            Ok(_) => {
                // Privileged runners can read mode-000 files. A Unix socket
                // provides an open failure even with those privileges.
                fs::remove_file(&path).expect("remove readable fixture");
                let _listener = UnixListener::bind(&path).expect("bind socket fixture");
                assert_sidecar_refused(&tmp, sidecar);
            }
        }
    }
}

#[test]
fn symlinked_sidecars_are_refused() {
    for sidecar in SIDECARS {
        let tmp = fixture();
        let path = tmp.path().join(sidecar);
        symlink("missing", &path).expect("create dangling link");
        assert_sidecar_refused(&tmp, sidecar);

        fs::remove_file(&path).expect("remove dangling link");
        File::create(tmp.path().join("empty")).expect("create regular target");
        symlink("empty", &path).expect("link to in-root file");
        assert_sidecar_refused(&tmp, sidecar);
    }
}

#[test]
fn non_regular_sidecars_are_refused() {
    for sidecar in SIDECARS {
        let tmp = fixture();
        fs::create_dir(tmp.path().join(sidecar)).expect("create sidecar directory");
        assert_sidecar_refused(&tmp, sidecar);
    }
}

/// Regression: a writer whose uncommitted transaction has already spilled
/// pages into `pga.db` holds EXCLUSIVE; the copy must wait, never read them.
#[test]
fn spilled_uncommitted_transaction_is_never_copied() {
    let tmp = fixture();
    let writer = Connection::open(tmp.path().join("pga.db")).expect("writer");
    writer
        .execute_batch(
            "PRAGMA cache_size = 1;
             BEGIN;
             UPDATE games SET name = 'uncommitted';",
        )
        .expect("spill an uncommitted update");

    let error = read_pga_games(tmp.path()).expect_err("writer holds EXCLUSIVE");
    assert!(message(error).contains("busy"));

    writer.execute_batch("ROLLBACK;").expect("rollback");
    let games = read_pga_games(tmp.path()).expect("read after rollback");
    assert_eq!(games.len(), ROWS);
    assert!(games.iter().all(|game| game.name.starts_with("original-")));
}

/// A writer that has not reached EXCLUSIVE keeps its changes in its journal:
/// the copy reads the committed rows.
#[test]
fn reserved_writer_leaves_committed_rows_readable() {
    let tmp = fixture();
    let writer = Connection::open(tmp.path().join("pga.db")).expect("writer");
    writer
        .execute_batch(
            "BEGIN IMMEDIATE;
             UPDATE games SET name = 'uncommitted' WHERE rowid = 1;",
        )
        .expect("reserve");

    let games = read_pga_games(tmp.path()).expect("read under RESERVED");
    assert_eq!(games.len(), ROWS);
    assert!(games.iter().all(|game| game.name.starts_with("original-")));
    writer.execute_batch("ROLLBACK;").expect("rollback");
}

/// A journal left by a writer that died is hot: only SQLite may roll it back.
#[test]
fn hot_journal_is_refused() {
    let tmp = fixture();
    std::fs::write(tmp.path().join("pga.db-journal"), [0xd9u8; 512]).expect("journal");

    let error = read_pga_games(tmp.path()).expect_err("hot journal");
    assert!(message(error).contains("interrupted write"));
}

/// `PERSIST` mode keeps the journal after a commit with a zeroed header:
/// that is not an interrupted write.
#[test]
fn persisted_journal_with_zeroed_header_is_read() {
    let tmp = fixture();
    let conn = Connection::open(tmp.path().join("pga.db")).expect("reopen");
    conn.query_row("PRAGMA journal_mode=PERSIST", [], |row| {
        row.get::<_, String>(0)
    })
    .expect("switch to PERSIST");
    conn.execute_batch("UPDATE games SET runner = 'proton' WHERE rowid = 1;")
        .expect("commit through the journal");
    let journal = std::fs::read(tmp.path().join("pga.db-journal")).expect("journal kept");
    assert!(!journal.is_empty() && journal[0] == 0);

    let games = read_pga_games(tmp.path()).expect("read with a persisted journal");
    assert_eq!(games.len(), ROWS);
    drop(conn);
}

/// SQLite keeps sidecars beside the resolved database, so a hot journal next
/// to the target of an in-root `pga.db` link is still found.
#[test]
fn hot_journal_beside_a_linked_database_is_refused() {
    let tmp = fixture();
    let data = tmp.path().join("data");
    std::fs::create_dir(&data).expect("data dir");
    std::fs::rename(tmp.path().join("pga.db"), data.join("pga.db")).expect("move db");
    std::os::unix::fs::symlink("data/pga.db", tmp.path().join("pga.db")).expect("link db");
    std::fs::write(data.join("pga.db-journal"), [0xd9u8; 512]).expect("journal");

    let error = read_pga_games(tmp.path()).expect_err("hot journal beside target");
    assert!(message(error).contains("interrupted write"));
}

#[test]
fn checkpointed_wal_database_is_read() {
    let tmp = fixture();
    let conn = Connection::open(tmp.path().join("pga.db")).expect("reopen");
    let mode: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .expect("switch to WAL");
    assert_eq!(mode, "wal");
    conn.execute_batch(
        "UPDATE games SET runner = 'proton' WHERE rowid = 1;
         PRAGMA wal_checkpoint(TRUNCATE);",
    )
    .expect("checkpoint");
    assert_eq!(
        fs::metadata(tmp.path().join("pga.db-wal"))
            .expect("WAL")
            .len(),
        0
    );
    assert!(tmp.path().join("pga.db-shm").is_file());

    let games = read_pga_games(tmp.path()).expect("read WAL database");
    assert_eq!(games.len(), ROWS);
    assert_eq!(
        games.iter().filter(|game| game.runner == "proton").count(),
        1
    );
    drop(conn);
}

/// Frames still in `pga.db-wal` are not in the main file: refuse rather than
/// return an older state.
#[test]
fn pending_wal_frames_are_refused() {
    let tmp = fixture();
    let conn = Connection::open(tmp.path().join("pga.db")).expect("reopen");
    conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0))
        .expect("switch to WAL");
    conn.execute_batch(
        "PRAGMA wal_autocheckpoint = 0;
         UPDATE games SET name = 'in-wal' WHERE rowid = 1;",
    )
    .expect("write a WAL frame");

    let error = read_pga_games(tmp.path()).expect_err("pending WAL");
    assert!(message(error).contains("not merged"));
    drop(conn);
}
