//! `pga.db` snapshots respect SQLite's locking and journals.

use rusqlite::Connection;
use tempfile::TempDir;

use super::paths::write_pga_db;
use crate::profile::lutris_import::paths::read_pga_games;
use crate::profile::LutrisImportError;

const ROWS: usize = 200;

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

#[test]
fn checkpointed_wal_database_is_read() {
    let tmp = fixture();
    let conn = Connection::open(tmp.path().join("pga.db")).expect("reopen");
    let mode: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .expect("switch to WAL");
    assert_eq!(mode, "wal");
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .expect("checkpoint");

    let games = read_pga_games(tmp.path()).expect("read WAL database");
    assert_eq!(games.len(), ROWS);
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
