//! Kill-safe import of the metadata DB trio (see the parent module's
//! *Metadata DB trio*).
//!
//! Every member is first copied to a temp sibling
//! (`<member>.importing-<pid>-<seq>`) and fsynced. Only then are the members
//! renamed into place: the config-history key first, then `-wal` and `-shm`,
//! then a directory fsync, and the `.db` last. The `.db` rename is the commit
//! point, so whenever the sandbox has a `.db` the rest of the trio and the key
//! are already complete. A process killed at any earlier point leaves no
//! `.db`, and the next run (under the import lock) sweeps the temps, removes
//! the companions it left and imports again.

#[cfg(test)]
mod tests;

use std::fs::{self, OpenOptions};
use std::io;
use std::ops::ControlFlow;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tracing::{debug, warn};

use super::tree::remove_stale_siblings;
use crate::flatpak_migration::lock::ImportLock;
use crate::flatpak_migration::types::{
    FlatpakMigrationError, DATA_INCLUDE_DB_COMPANION_FILE, DATA_INCLUDE_FILES,
};

const TEMP_SUFFIX: &str = ".importing";

/// Per-call counter so temps are unique within one process too.
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Result of one trio import attempt that did not fail.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum TrioOutcome {
    /// The trio is in place in the sandbox.
    Imported,
    /// The sandbox already has a `.db`, or the host has none.
    Skipped,
    /// A checkpoint returned `Break`, so the import stopped as if the
    /// process was killed: nothing is rolled back. [`import_db_trio`] never
    /// stops; only tests pass such a checkpoint.
    Interrupted,
}

/// Points between the durable steps of an import, where tests simulate a
/// kill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Checkpoint {
    /// The member's temp copy is written and fsynced.
    Staged(&'static str),
    /// The leftover sandbox key, if any, was moved aside.
    KeyOrphaned,
    /// The member was renamed into its final path (never the `.db`).
    Placed(&'static str),
}

/// Imports the host trio into the sandbox if the sandbox has no `.db`.
///
/// # Errors
///
/// Returns the first I/O failure after rolling the sandbox back: temps and
/// members placed by this call are removed and a key moved aside is restored.
pub(super) fn import_db_trio(
    host_data_root: &Path,
    sandbox_data_root: &Path,
    lock: &ImportLock,
) -> Result<TrioOutcome, FlatpakMigrationError> {
    import_db_trio_with(host_data_root, sandbox_data_root, lock, &mut |_| {
        ControlFlow::Continue(())
    })
}

/// [`import_db_trio`] with a `checkpoint` called after each durable step;
/// `Break` stops the import on the spot.
pub(super) fn import_db_trio_with(
    host_data_root: &Path,
    sandbox_data_root: &Path,
    _lock: &ImportLock,
    checkpoint: &mut dyn FnMut(Checkpoint) -> ControlFlow<()>,
) -> Result<TrioOutcome, FlatpakMigrationError> {
    let db_dst = sandbox_data_root.join(DATA_INCLUDE_FILES[0]);
    let key_dst = sandbox_data_root.join(DATA_INCLUDE_DB_COMPANION_FILE);
    // Temps are never part of an import, and the lock means no live import
    // owns one, so they are swept even when the DB is already imported (a
    // failed rollback may have left one).
    for entry in DATA_INCLUDE_FILES {
        remove_stale_siblings(&sandbox_data_root.join(entry), TEMP_SUFFIX);
    }
    remove_stale_siblings(&key_dst, TEMP_SUFFIX);

    // The `.db` alone decides "already imported": it is renamed last, so a
    // sandbox `.db` means a complete import (or a DB the app created itself).
    match fs::symlink_metadata(&db_dst) {
        Ok(_) => {
            debug!("sandbox metadata.db already present, skipping trio import");
            return Ok(TrioOutcome::Skipped);
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(io_error(&db_dst, err)),
    }
    if !host_data_root.join(DATA_INCLUDE_FILES[0]).exists() {
        // Any orphan wal/shm on the host is meaningless without its journal.
        debug!("host metadata.db absent, nothing to import");
        return Ok(TrioOutcome::Skipped);
    }
    let dir = db_dst.parent().unwrap_or(sandbox_data_root).to_path_buf();
    fs::create_dir_all(&dir).map_err(|err| io_error(&dir, err))?;
    remove_orphan_companions(sandbox_data_root)?;

    let mut txn = Transaction::new(key_dst);
    match txn.run(host_data_root, sandbox_data_root, &dir, checkpoint) {
        Ok(()) => Ok(TrioOutcome::Imported),
        Err(Stop::Interrupted) => Ok(TrioOutcome::Interrupted),
        Err(Stop::Failed(err)) => {
            txn.roll_back();
            Err(err)
        }
    }
}

/// Removes `-wal`/`-shm` left without their `.db` (by an interrupted import
/// or otherwise). Runs only with no sandbox `.db` and under the import lock,
/// so they belong to no usable DB, and kept they would pair with the newly
/// imported one. A companion that cannot be removed fails the import: going
/// ahead would risk exactly that pairing.
fn remove_orphan_companions(sandbox_data_root: &Path) -> Result<(), FlatpakMigrationError> {
    for entry in &DATA_INCLUDE_FILES[1..] {
        let companion = sandbox_data_root.join(entry);
        match fs::remove_file(&companion) {
            Ok(()) => {
                warn!(
                    file = *entry,
                    "removed metadata db companion left without its db"
                );
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(io_error(&companion, err)),
        }
    }
    Ok(())
}

/// Why [`Transaction::run`] stopped early.
enum Stop {
    Failed(FlatpakMigrationError),
    Interrupted,
}

impl From<FlatpakMigrationError> for Stop {
    fn from(err: FlatpakMigrationError) -> Self {
        Self::Failed(err)
    }
}

/// Calls `checkpoint`, turning `Break` into [`Stop::Interrupted`].
fn reach(
    checkpoint: &mut dyn FnMut(Checkpoint) -> ControlFlow<()>,
    at: Checkpoint,
) -> Result<(), Stop> {
    match checkpoint(at) {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(()) => Err(Stop::Interrupted),
    }
}

/// One staged member: its entry name, temp path and final path.
type Staged = (&'static str, PathBuf, PathBuf);

/// Everything one import wrote, so a failure can undo exactly that.
struct Transaction {
    key_dst: PathBuf,
    temps: Vec<PathBuf>,
    placed: Vec<PathBuf>,
    orphaned: Option<PathBuf>,
}

impl Transaction {
    fn new(key_dst: PathBuf) -> Self {
        Self {
            key_dst,
            temps: Vec::new(),
            placed: Vec::new(),
            orphaned: None,
        }
    }

    fn run(
        &mut self,
        host_data_root: &Path,
        sandbox_data_root: &Path,
        dir: &Path,
        checkpoint: &mut dyn FnMut(Checkpoint) -> ControlFlow<()>,
    ) -> Result<(), Stop> {
        let (db, companions) = self.stage_trio(host_data_root, sandbox_data_root, checkpoint)?;
        let key_src = host_data_root.join(DATA_INCLUDE_DB_COMPANION_FILE);
        let key_temp = if key_src.exists() {
            let key_dst = self.key_dst.clone();
            let temp = self.stage(&key_src, &key_dst, Some(0o600))?;
            reach(
                checkpoint,
                Checkpoint::Staged(DATA_INCLUDE_DB_COMPANION_FILE),
            )?;
            Some(temp)
        } else {
            None
        };

        self.place_key(&key_src, key_temp, checkpoint)?;
        // Companions, made durable before the `.db` can appear.
        for (entry, temp, dst) in &companions {
            self.place(temp, dst)?;
            reach(checkpoint, Checkpoint::Placed(entry))?;
        }
        sync_dir(dir)?;
        // Commit point: the `.db`.
        let (_, temp, dst) = &db;
        self.place(temp, dst)?;
        sync_dir(dir)?;
        Ok(())
    }

    /// Stages the `.db` (which must exist on the host) and whichever
    /// companions the host has.
    fn stage_trio(
        &mut self,
        host_data_root: &Path,
        sandbox_data_root: &Path,
        checkpoint: &mut dyn FnMut(Checkpoint) -> ControlFlow<()>,
    ) -> Result<(Staged, Vec<Staged>), Stop> {
        let mut stage_entry = |txn: &mut Self, entry: &'static str| -> Result<Staged, Stop> {
            let dst = sandbox_data_root.join(entry);
            let temp = txn.stage(&host_data_root.join(entry), &dst, None)?;
            reach(checkpoint, Checkpoint::Staged(entry))?;
            Ok((entry, temp, dst))
        };
        // Never optional: a host `.db` that vanished since the existence
        // check fails the import instead of committing a companion as the DB.
        let db = stage_entry(self, DATA_INCLUDE_FILES[0])?;
        let mut companions = Vec::new();
        for entry in &DATA_INCLUDE_FILES[1..] {
            if host_data_root.join(entry).exists() {
                companions.push(stage_entry(self, entry)?);
            } else {
                debug!(file = *entry, "host trio member absent, skipping member");
            }
        }
        Ok((db, companions))
    }

    /// The key travels with the DB it signed. A leftover sandbox key belongs
    /// to a sandbox DB that no longer exists, so it is moved aside (never
    /// deleted) and restored if the import rolls back. A key identical to the
    /// host's is this import's own copy from an interrupted run, and is
    /// simply replaced.
    fn place_key(
        &mut self,
        key_src: &Path,
        key_temp: Option<PathBuf>,
        checkpoint: &mut dyn FnMut(Checkpoint) -> ControlFlow<()>,
    ) -> Result<(), Stop> {
        let leftover = fs::symlink_metadata(&self.key_dst).is_ok();
        let own_copy = leftover && key_temp.is_some() && same_contents(&self.key_dst, key_src);
        if leftover && !own_copy {
            let aside = orphan_path(&self.key_dst);
            fs::rename(&self.key_dst, &aside).map_err(|err| io_error(&self.key_dst, err))?;
            warn!(
                orphan = %aside.display(),
                "moved leftover sandbox config history key aside for DB import"
            );
            self.orphaned = Some(aside);
            reach(checkpoint, Checkpoint::KeyOrphaned)?;
        }
        if let Some(temp) = key_temp {
            let key_dst = self.key_dst.clone();
            if own_copy {
                // Same bytes either way, so not "placed": a rollback must not
                // remove a key this run did not create.
                fs::rename(&temp, &key_dst).map_err(|err| io_error(&key_dst, err))?;
                self.temps.retain(|t| *t != temp);
            } else {
                self.place(&temp, &key_dst)?;
            }
            reach(
                checkpoint,
                Checkpoint::Placed(DATA_INCLUDE_DB_COMPANION_FILE),
            )?;
        }
        Ok(())
    }

    /// Copies `src` to a fresh temp sibling of `dst` and fsyncs it. `mode`
    /// overrides the source permission bits.
    fn stage(
        &mut self,
        src: &Path,
        dst: &Path,
        mode: Option<u32>,
    ) -> Result<PathBuf, FlatpakMigrationError> {
        let temp = temp_path(dst);
        copy_durable(src, &temp, mode).map_err(|err| io_error(&temp, err))?;
        self.temps.push(temp.clone());
        Ok(temp)
    }

    fn place(&mut self, temp: &Path, dst: &Path) -> Result<(), FlatpakMigrationError> {
        fs::rename(temp, dst).map_err(|err| io_error(dst, err))?;
        self.temps.retain(|t| t != temp);
        self.placed.push(dst.to_path_buf());
        Ok(())
    }

    /// Removes the `.db` first so a rollback that stops half way never
    /// leaves a `.db` with missing companions.
    fn roll_back(&self) {
        for path in self.placed.iter().rev().chain(&self.temps) {
            if let Err(err) = fs::remove_file(path) {
                if err.kind() != io::ErrorKind::NotFound {
                    warn!(path = %path.display(), error = %err, "could not roll back metadata db import file");
                }
            }
        }
        if let Some(aside) = &self.orphaned {
            if let Err(err) = fs::rename(aside, &self.key_dst) {
                warn!(error = %err, "could not restore sandbox config history key");
            }
        }
    }
}

/// Copies `src` into a new file at `dst` (never through a symlink) and
/// fsyncs it. A partial `dst` this call created is removed on failure; an
/// entry that already existed at `dst` is left alone.
fn copy_durable(src: &Path, dst: &Path, mode: Option<u32>) -> io::Result<()> {
    let mut input = fs::File::open(src)?;
    let mode = match mode {
        Some(mode) => mode,
        None => input.metadata()?.permissions().mode() & 0o777,
    };
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits())
        .open(dst)?;
    let result = io::copy(&mut input, &mut output)
        .and_then(|_| output.set_permissions(fs::Permissions::from_mode(mode)))
        .and_then(|()| output.sync_all());
    if result.is_err() {
        let _ = fs::remove_file(dst);
    }
    result
}

/// Whether both regular files can be read and hold the same bytes (keys are
/// a few dozen bytes).
fn same_contents(a: &Path, b: &Path) -> bool {
    let regular = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    regular(a) && regular(b) && matches!((fs::read(a), fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

fn sync_dir(dir: &Path) -> Result<(), FlatpakMigrationError> {
    fs::File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|err| io_error(dir, err))
}

/// `<dst>.importing-<pid>-<seq>`: unique per call in this process; the
/// import lock keeps processes apart.
fn temp_path(dst: &Path) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut s = dst.as_os_str().to_os_string();
    s.push(format!("{TEMP_SUFFIX}-{}-{seq}", std::process::id()));
    PathBuf::from(s)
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

fn io_error(path: &Path, source: io::Error) -> FlatpakMigrationError {
    FlatpakMigrationError::Io {
        path: path.to_path_buf(),
        source,
    }
}
