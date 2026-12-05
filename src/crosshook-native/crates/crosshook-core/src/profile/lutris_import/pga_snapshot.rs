//! Read-only in-memory snapshot of Lutris `pga.db`, loaded from a pinned handle.
//!
//! SQLite never reopens the database by path: the bytes come from the handle
//! opened beneath the library root, and the copy is deserialized read-only.

use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rusqlite::{Connection, MAIN_DB};

use super::LutrisImportError;
use crate::fs_util::PinnedRoot;

/// Largest `pga.db` read into memory; real libraries are a few MiB at most.
const MAX_PGA_DB_BYTES: u64 = 64 * 1024 * 1024;

/// Reads of a file that changes while it is read before giving up.
const MAX_READ_ATTEMPTS: usize = 3;

fn pga_error(message: impl Into<String>) -> LutrisImportError {
    LutrisImportError::Pga {
        message: message.into(),
    }
}

/// Loads `file` (the pinned `pga.db`) into a read-only in-memory database.
pub(super) fn open_pga_snapshot(
    root: &PinnedRoot,
    mut file: File,
) -> Result<Connection, LutrisImportError> {
    let mut image = read_stable_image(&mut file)?;
    if mark_rollback_journal(&mut image) {
        warn_on_pending_wal(root);
    }

    let mut conn = Connection::open_in_memory()
        .map_err(|error| pga_error(format!("failed to open database: {error}")))?;
    let size = image.len();
    conn.deserialize_read_exact(MAIN_DB, image.as_slice(), size, true)
        .map_err(|error| pga_error(format!("failed to open database: {error}")))?;
    Ok(conn)
}

/// Reads the whole file, retrying when its size, mtime or ctime moved during
/// the read: an unlocked copy taken while Lutris writes could mix pages.
fn read_stable_image(file: &mut File) -> Result<Vec<u8>, LutrisImportError> {
    for _ in 0..MAX_READ_ATTEMPTS {
        let before = checked_metadata(file)?;
        file.seek(SeekFrom::Start(0))
            .map_err(|error| pga_error(format!("failed to read database: {error}")))?;
        let capacity = usize::try_from(before.len()).unwrap_or(0);
        let mut image = Vec::with_capacity(capacity);
        (&mut *file)
            .take(MAX_PGA_DB_BYTES + 1)
            .read_to_end(&mut image)
            .map_err(|error| pga_error(format!("failed to read database: {error}")))?;
        if image.len() as u64 > MAX_PGA_DB_BYTES {
            return Err(too_large());
        }
        let after = checked_metadata(file)?;
        if unchanged(&before, &after) && image.len() as u64 == after.len() {
            return Ok(image);
        }
    }
    Err(pga_error("database changed while it was being read"))
}

fn checked_metadata(file: &File) -> Result<Metadata, LutrisImportError> {
    let metadata = file
        .metadata()
        .map_err(|error| pga_error(format!("failed to stat database: {error}")))?;
    if !metadata.is_file() {
        return Err(pga_error("database is not a regular file"));
    }
    if metadata.len() > MAX_PGA_DB_BYTES {
        return Err(too_large());
    }
    Ok(metadata)
}

fn too_large() -> LutrisImportError {
    pga_error(format!(
        "database exceeds maximum of {MAX_PGA_DB_BYTES} bytes"
    ))
}

fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    before.len() == after.len()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}

/// An in-memory image cannot use WAL; header bytes 18 and 19 (file format
/// write/read versions, `2` = WAL) are reset to the legacy rollback format so
/// SQLite reads the checkpointed main file. Returns whether the image was WAL.
fn mark_rollback_journal(image: &mut [u8]) -> bool {
    match image.get_mut(18..20) {
        Some(versions) if versions.contains(&2) => {
            versions.copy_from_slice(&[1, 1]);
            true
        }
        _ => false,
    }
}

/// Frames still only in `pga.db-wal` are not part of the snapshot.
fn warn_on_pending_wal(root: &PinnedRoot) {
    let pending = root
        .open_file(Path::new("pga.db-wal"))
        .ok()
        .and_then(|wal| wal.file.metadata().ok())
        .is_some_and(|meta| meta.is_file() && meta.len() > 0);
    if pending {
        tracing::warn!(
            "Lutris pga.db has uncheckpointed WAL changes; the import preview may miss recent games"
        );
    }
}
