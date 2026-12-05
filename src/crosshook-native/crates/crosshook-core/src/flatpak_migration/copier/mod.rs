//! Selective copy with staged rename and continue-on-error policy.
//!
//! # Staged rename strategy
//!
//! For each subtree being imported, the copy is first written to a sibling
//! staging path unique to this process and call
//! (`<dst>.migrating-<pid>-<seq>`). Once the copy is complete, the stage is
//! renamed into the final destination. On failure the stage is removed so
//! subsequent runs find a clean slate.
//!
//! Leftover stages from a crashed run (`<dst>.migrating*`) are removed before
//! staging. That sweep needs the cross-process import lock (`super::lock`),
//! so every entry point takes an [`ImportLock`]: with the lock held, no other
//! import is running and every existing stage is stale. A completed import is
//! never touched: a non-empty `dst` is refused and an empty one is removed
//! only with a non-recursive `remove_dir`.
//!
//! # Metadata DB trio
//!
//! The SQLite WAL trio (`.db`, `.db-wal`, `.db-shm`) lives **inside** the
//! `crosshook/` subtree and is imported file by file as one all-or-nothing
//! unit (`trio`), not through the directory-level staged-rename path. The
//! migration runs before its process opens any `MetadataStore` handle and
//! under the cross-process import lock (`super::lock`), so no other process
//! opens the DB mid-import. Each member is copied to a temp sibling and
//! fsynced, then renamed into place with the `.db` last, so a process killed
//! at any point leaves either no `.db` or a complete trio. Only the `.db`
//! counts as "already imported"; without it, leftover temps and companions
//! are removed and the import runs again. The config-history HMAC key
//! (`config_history_hmac.key`, ADR-0005) is handled only together with a DB
//! import and is in place before the `.db`: a leftover sandbox key (from a
//! sandbox DB that no longer exists) is renamed aside to
//! `config_history_hmac.key.orphaned-<unix_ts>`, never deleted, and the host
//! key that signed the imported DB is copied as `0600`. On failure every file
//! the import placed is removed and a key moved aside is restored.
//!
//! # Continue-on-error
//!
//! One subtree or file failing does **not** abort the others. All errors are
//! collected in a `Vec<FlatpakMigrationError>` and returned to the caller.

#[cfg(test)]
mod tests;
mod tree;
mod trio;

use std::path::Path;

use tracing::{debug, warn};

use crate::flatpak_migration::lock::ImportLock;
use crate::flatpak_migration::types::{
    FlatpakMigrationError, DATA_INCLUDE_FILES, DATA_INCLUDE_SUBTREES,
};
use crate::fs_util::dir_is_empty;

pub(crate) use tree::copy_tree_or_rollback;

/// Copies the selective data subtrees and files from the host XDG data root
/// into the sandbox XDG data root.
///
/// Both roots should be the **parent** of `crosshook/` (i.e. `~/.local/share`
/// on the host, `$XDG_DATA_HOME` inside the sandbox). All entries in the
/// `DATA_INCLUDE_*` / `DATA_SKIP_*` constants are relative paths like
/// `crosshook/community`.
///
/// Returns `(imported, errors)` where:
///
/// - `imported` — entries successfully copied (or already present in sandbox).
/// - `errors` — per-entry errors collected with continue-on-error semantics.
pub(crate) fn copy_data_subtrees(
    host_data_root: &Path,
    sandbox_data_root: &Path,
    lock: &ImportLock,
) -> (Vec<&'static str>, Vec<FlatpakMigrationError>) {
    let mut imported: Vec<&'static str> = Vec::new();
    let mut errors: Vec<FlatpakMigrationError> = Vec::new();

    // --- Subtrees (directories) ---
    for entry in DATA_INCLUDE_SUBTREES {
        let src = host_data_root.join(entry);
        let dst = sandbox_data_root.join(entry);
        if !src.exists() {
            debug!(subtree = entry, "host subtree absent, nothing to import");
            continue;
        }
        // Idempotency: if dst is already populated, skip.
        match dir_is_empty(&dst) {
            Ok(false) => {
                debug!(
                    subtree = entry,
                    "sandbox subtree already populated, skipping"
                );
                continue;
            }
            Ok(true) => { /* dst exists but is empty — proceed */ }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // dst is absent — proceed
            }
            Err(err) => {
                warn!(subtree = entry, error = %err, "could not read sandbox subtree");
                errors.push(FlatpakMigrationError::Io {
                    path: dst.clone(),
                    source: err,
                });
                continue;
            }
        }
        match copy_tree_or_rollback(&src, &dst, lock) {
            Ok(()) => imported.push(entry),
            Err(err) => {
                warn!(subtree = entry, error = %err, "subtree import failed");
                eprintln!("CrossHook: failed to import {entry}: {err}");
                errors.push(err);
            }
        }
    }

    // --- Metadata DB trio: one kill-safe unit, reported once as the `.db` ---
    match trio::import_db_trio(host_data_root, sandbox_data_root, lock) {
        Ok(trio::TrioOutcome::Imported) => imported.push(DATA_INCLUDE_FILES[0]),
        Ok(_) => {}
        Err(err) => {
            warn!(error = %err, "metadata db trio copy failed, rolled back");
            eprintln!("CrossHook: metadata db trio copy failed: {err}");
            errors.push(err);
        }
    }

    (imported, errors)
}
