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
//! # Per-file caveat (metadata DB)
//!
//! The SQLite WAL trio (`.db`, `.db-wal`, `.db-shm`) lives **inside** the
//! `crosshook/` subtree and is copied file-by-file with [`std::fs::copy`],
//! not through the directory-level staged-rename path. This is safe because
//! the migration runs before its process opens any `MetadataStore` handle,
//! and under the cross-process import lock (`super::lock`), so another
//! process that starts during the import waits for it before opening the
//! DB. The `.db` file is always copied first so WAL and SHM cannot arrive
//! without the journal they belong to. The config-history HMAC key
//! (`config_history_hmac.key`, ADR-0005) is handled only together with a DB
//! import: a leftover sandbox key (from a sandbox DB that no longer exists) is
//! renamed aside to `config_history_hmac.key.orphaned-<unix_ts>`, never
//! deleted, and the host key that signed the imported DB is copied as `0600`.
//!
//! # Continue-on-error
//!
//! One subtree or file failing does **not** abort the others. All errors are
//! collected in a `Vec<FlatpakMigrationError>` and returned to the caller.

#[cfg(test)]
mod tests;
mod tree;

use std::fs;
use std::path::{Path, PathBuf};

use tracing::{debug, warn};

use crate::flatpak_migration::lock::ImportLock;
use crate::flatpak_migration::types::{
    FlatpakMigrationError, DATA_INCLUDE_DB_COMPANION_FILE, DATA_INCLUDE_FILES,
    DATA_INCLUDE_SUBTREES,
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

    // --- Metadata DB trio (atomic: .db + optional .db-wal + optional .db-shm) ---
    //
    // SQLite's WAL protocol requires the `.db` file and the companion `.db-wal` /
    // `.db-shm` files to refer to the same database state. Copying them per-file
    // with independent idempotency checks can leave the sandbox with a stale
    // `.db` paired with a fresher `.db-wal`, which SQLite treats as a journal-
    // replay mismatch. Treat the trio as one unit:
    //
    //   * Idempotency: if ANY trio member is already present in the sandbox,
    //     skip the whole trio (the DB is considered populated).
    //   * Copy order: `.db` first (guaranteed by `DATA_INCLUDE_FILES` ordering),
    //     then `.db-wal` and `.db-shm` if the host has them.
    //   * Rollback on failure: any trio member already copied in this run is
    //     removed so the next retry starts from a clean sandbox.
    //
    // The set reports as a single `imported` entry (the `.db` path) so the
    // frontend toast count reflects "one database imported" rather than raw
    // files.
    let trio_dsts: Vec<PathBuf> = DATA_INCLUDE_FILES
        .iter()
        .map(|entry| sandbox_data_root.join(entry))
        .collect();
    let trio_srcs: Vec<PathBuf> = DATA_INCLUDE_FILES
        .iter()
        .map(|entry| host_data_root.join(entry))
        .collect();

    if trio_dsts.iter().any(|d| d.exists()) {
        debug!("sandbox metadata db trio already present, skipping atomic copy");
    } else if !trio_srcs.first().is_some_and(|db| db.exists()) {
        // No host .db → nothing to import. Any orphan wal/shm on the host is
        // meaningless without its journal and is deliberately ignored.
        debug!("host metadata.db absent, nothing to import");
    } else {
        let mut copied: Vec<PathBuf> = Vec::new();
        let mut trio_err: Option<FlatpakMigrationError> = None;
        for (entry, (src, dst)) in DATA_INCLUDE_FILES
            .iter()
            .zip(trio_srcs.iter().zip(trio_dsts.iter()))
        {
            if !src.exists() {
                debug!(file = *entry, "host trio member absent, skipping member");
                continue;
            }
            if let Some(parent) = dst.parent() {
                if let Err(err) = fs::create_dir_all(parent) {
                    trio_err = Some(FlatpakMigrationError::Io {
                        path: parent.to_path_buf(),
                        source: err,
                    });
                    break;
                }
            }
            match fs::copy(src, dst) {
                Ok(_) => copied.push(dst.clone()),
                Err(err) => {
                    trio_err = Some(FlatpakMigrationError::Io {
                        path: dst.clone(),
                        source: err,
                    });
                    break;
                }
            }
        }
        // The key travels with the DB it signed. A leftover sandbox key belongs
        // to a sandbox DB that no longer exists (the trio was absent), so it is
        // moved aside (never deleted) and restored if the import rolls back.
        let key_dst = sandbox_data_root.join(DATA_INCLUDE_DB_COMPANION_FILE);
        let mut orphaned: Option<PathBuf> = None;
        if trio_err.is_none() && !copied.is_empty() {
            let key_src = host_data_root.join(DATA_INCLUDE_DB_COMPANION_FILE);
            let step = (|| -> std::io::Result<()> {
                if fs::symlink_metadata(&key_dst).is_ok() {
                    let aside = orphan_path(&key_dst);
                    fs::rename(&key_dst, &aside)?;
                    warn!(
                        orphan = %aside.display(),
                        "moved leftover sandbox config history key aside for DB import"
                    );
                    orphaned = Some(aside);
                }
                if key_src.exists() {
                    copy_private(&key_src, &key_dst)?;
                    copied.push(key_dst.clone());
                }
                Ok(())
            })();
            if let Err(err) = step {
                trio_err = Some(FlatpakMigrationError::Io {
                    path: key_dst.clone(),
                    source: err,
                });
            }
        }
        if let Some(err) = trio_err {
            for path in &copied {
                let _ = fs::remove_file(path);
            }
            if let Some(aside) = &orphaned {
                if let Err(restore_err) = fs::rename(aside, &key_dst) {
                    warn!(error = %restore_err, "could not restore sandbox config history key");
                }
            }
            warn!(error = %err, "metadata db trio copy failed, rolled back");
            eprintln!("CrossHook: metadata db trio copy failed: {err}");
            errors.push(err);
        } else if !copied.is_empty() {
            // Representative entry: the `.db` path. One logical import, not three.
            imported.push(DATA_INCLUDE_FILES[0]);
        }
    }

    (imported, errors)
}

/// Sibling name for a leftover key: `<key>.orphaned-<unix_ts>[-n]`.
fn orphan_path(key: &Path) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let base = format!(
        "{}.orphaned-{ts}",
        key.file_name().unwrap_or_default().to_string_lossy()
    );
    let mut candidate = key.with_file_name(&base);
    let mut n = 1;
    while fs::symlink_metadata(&candidate).is_ok() {
        candidate = key.with_file_name(format!("{base}-{n}"));
        n += 1;
    }
    candidate
}

/// Copies a secret file and forces the destination to `0600` (the host copy
/// may have looser bits). Partial destinations are removed on failure.
fn copy_private(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let result = fs::copy(src, dst)
        .and_then(|_| fs::set_permissions(dst, fs::Permissions::from_mode(0o600)));
    if result.is_err() {
        let _ = fs::remove_file(dst);
    }
    result
}
