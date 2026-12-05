//! Staged copy of one directory tree (see the parent module's
//! *Staged rename strategy*).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tracing::{debug, warn};

use crate::flatpak_migration::lock::ImportLock;
use crate::flatpak_migration::types::FlatpakMigrationError;
use crate::fs_util::{copy_dir_recursive, dir_is_empty};

const STAGE_SUFFIX: &str = ".migrating";

/// Per-call counter so stages are unique within one process too.
static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Copies `src` into `dst` via a sibling staging path so the final rename is
/// atomic on same-filesystem moves.
///
/// # Errors
///
/// - [`FlatpakMigrationError::SourceMissing`] — `src` does not exist.
/// - [`FlatpakMigrationError::DestinationNotEmpty`] — `dst` already exists
///   and is non-empty (idempotency guard).
/// - [`FlatpakMigrationError::Io`] — any other I/O failure.
pub(crate) fn copy_tree_or_rollback(
    src: &Path,
    dst: &Path,
    _lock: &ImportLock,
) -> Result<(), FlatpakMigrationError> {
    if !src.exists() {
        return Err(FlatpakMigrationError::SourceMissing(src.to_path_buf()));
    }
    if dst.exists() {
        match dir_is_empty(dst) {
            Ok(true) => { /* empty dst — OK to overwrite via rename */ }
            Ok(false) => {
                return Err(FlatpakMigrationError::DestinationNotEmpty(
                    dst.to_path_buf(),
                ))
            }
            Err(err) => {
                return Err(FlatpakMigrationError::Io {
                    path: dst.to_path_buf(),
                    source: err,
                })
            }
        }
    }

    // Clean up leftover stages from prior crashed runs. Safe only because the
    // caller holds the import lock (`_lock`), so no live import owns them.
    remove_stale_siblings(dst, STAGE_SUFFIX);

    // Stage sibling path, unique to this process and call.
    let stage = staging_path(dst);

    // Ensure parent of dst exists so we can rename into place.
    if let Some(parent) = dst.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            return Err(FlatpakMigrationError::Io {
                path: parent.to_path_buf(),
                source: err,
            });
        }
    }

    if let Err(err) = copy_dir_recursive(src, &stage) {
        let _ = fs::remove_dir_all(&stage);
        return Err(FlatpakMigrationError::Io {
            path: stage,
            source: err,
        });
    }

    // If dst exists and is empty, remove it before rename (rename requires dst
    // not to be present on most filesystems). Use symlink_metadata (lstat) so a
    // symlink at dst is detected and handled rather than silently followed.
    // Note: if dst was empty when we checked above but has since been populated
    // by another process, remove_dir will fail with ENOTEMPTY — surface a
    // clearer error in that case.
    if dst.symlink_metadata().is_ok() {
        if let Err(err) = fs::remove_dir(dst) {
            let _ = fs::remove_dir_all(&stage);
            return Err(FlatpakMigrationError::Io {
                path: dst.to_path_buf(),
                source: std::io::Error::other(format!(
                    "dst became non-empty after staging completed (concurrent writer?): {err}"
                )),
            });
        }
    }

    if let Err(err) = fs::rename(&stage, dst) {
        // Fallback for EXDEV (cross-filesystem rename): copy to a second sibling
        // stage then rename that into dst so the "never partial dst" invariant
        // is preserved even if interrupted mid-copy.
        if err.raw_os_error() == Some(libc_exdev()) {
            let stage2 = {
                let mut s = stage.as_os_str().to_os_string();
                s.push(".2");
                PathBuf::from(s)
            };
            if let Err(err2) = copy_dir_recursive(&stage, &stage2) {
                let _ = fs::remove_dir_all(&stage);
                let _ = fs::remove_dir_all(&stage2);
                return Err(FlatpakMigrationError::Io {
                    path: stage2,
                    source: err2,
                });
            }
            if let Err(err3) = fs::rename(&stage2, dst) {
                let _ = fs::remove_dir_all(&stage);
                let _ = fs::remove_dir_all(&stage2);
                return Err(FlatpakMigrationError::Io {
                    path: dst.to_path_buf(),
                    source: err3,
                });
            }
            let _ = fs::remove_dir_all(&stage);
            return Ok(());
        }
        let _ = fs::remove_dir_all(&stage);
        return Err(FlatpakMigrationError::Io {
            path: dst.to_path_buf(),
            source: err,
        });
    }
    Ok(())
}

#[cfg(unix)]
fn libc_exdev() -> i32 {
    18
}
#[cfg(not(unix))]
fn libc_exdev() -> i32 {
    -1
}

/// `<dst>.migrating-<pid>-<seq>`: unique per call in this process. PIDs can
/// repeat across Flatpak sandboxes (separate PID namespaces), so the import
/// lock, not the name, is what keeps concurrent processes apart.
fn staging_path(dst: &Path) -> PathBuf {
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut s = dst.as_os_str().to_os_string();
    s.push(format!("{STAGE_SUFFIX}-{}-{seq}", std::process::id()));
    PathBuf::from(s)
}

/// Removes every sibling of `dst` named `<dst name><suffix>*`: for subtrees
/// the legacy fixed stage, per-process stages and their EXDEV `.2` stages;
/// for the metadata DB trio the per-file import temps. Uses
/// `symlink_metadata` (lstat) so a symlinked stage is removed, not followed.
/// Callers must hold the import lock, so no live import owns a match.
///
/// Best effort: stage names are unique, so a leftover that cannot be removed
/// never collides with this import. It is logged and left for a later run
/// instead of failing the import on every start.
pub(super) fn remove_stale_siblings(dst: &Path, suffix: &str) {
    let (Some(parent), Some(name)) = (dst.parent(), dst.file_name()) else {
        return;
    };
    let mut prefix = name.to_os_string();
    prefix.push(suffix);
    let prefix = prefix.as_encoded_bytes();
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            warn!(dir = %parent.display(), error = %err, "could not scan for stale flatpak migration stages");
            return;
        }
    };
    for entry in entries.flatten() {
        if !entry.file_name().as_encoded_bytes().starts_with(prefix) {
            continue;
        }
        let path = entry.path();
        let removed = match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(err) => Err(err),
        };
        match removed {
            Ok(()) => debug!(stage = %path.display(), "removed stale flatpak migration stage"),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                warn!(stage = %path.display(), error = %err, "could not remove stale flatpak migration stage");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn copy_tree_or_rollback_copies_and_cleans_stage() {
        let src_root = tempdir().unwrap();
        let dst_root = tempdir().unwrap();
        let src = src_root.path().join("from");
        let dst = dst_root.path().join("to");
        write(&src.join("a/b.txt"), b"hello");
        copy_tree_or_rollback(&src, &dst, &test_lock()).unwrap();
        assert!(dst.join("a/b.txt").exists());
        assert!(stage_siblings(dst_root.path(), "to").is_empty());
    }

    /// Lock on a scratch root of its own, so it never shows up beside `dst`.
    fn test_lock() -> ImportLock {
        let root = tempdir().unwrap();
        let lock = ImportLock::for_test(root.path());
        // flock stays held after the lock file's directory is removed.
        drop(root);
        lock
    }

    fn stage_siblings(parent: &Path, name: &str) -> Vec<String> {
        let prefix = format!("{name}{STAGE_SUFFIX}");
        let mut found: Vec<String> = fs::read_dir(parent)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(&prefix))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn staging_path_is_unique_per_process_and_call() {
        let dst = Path::new("/sandbox/crosshook/media");
        let first = staging_path(dst);
        let second = staging_path(dst);
        assert_ne!(first, second, "two calls never share a stage");
        let pid_tag = format!("media{STAGE_SUFFIX}-{}-", std::process::id());
        for stage in [&first, &second] {
            assert_eq!(stage.parent(), dst.parent());
            assert!(stage
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&pid_tag));
        }
    }

    #[test]
    fn copy_tree_or_rollback_removes_stale_stages_under_the_lock() {
        let src_root = tempdir().unwrap();
        let dst_root = tempdir().unwrap();
        let src = src_root.path().join("from");
        let dst = dst_root.path().join("to");
        write(&src.join("new.txt"), b"new");
        // A legacy fixed stage, a crashed per-process stage, its EXDEV stage
        // and a symlinked stage, plus siblings that are not stages of `to`.
        write(&dst_root.path().join("to.migrating/old.txt"), b"old");
        write(
            &dst_root.path().join("to.migrating-999999-0/old.txt"),
            b"old",
        );
        write(
            &dst_root.path().join("to.migrating-999999-0.2/old.txt"),
            b"old",
        );
        let outside = dst_root.path().join("outside");
        write(&outside.join("keep.txt"), b"keep");
        std::os::unix::fs::symlink(&outside, dst_root.path().join("to.migrating-1-1")).unwrap();
        write(&dst_root.path().join("other.migrating/keep.txt"), b"keep");
        write(&dst_root.path().join("tomato/keep.txt"), b"keep");

        copy_tree_or_rollback(&src, &dst, &test_lock()).unwrap();

        assert_eq!(fs::read(dst.join("new.txt")).unwrap(), b"new");
        assert!(
            !dst.join("old.txt").exists(),
            "stale stage content is not imported"
        );
        assert!(stage_siblings(dst_root.path(), "to").is_empty());
        assert!(
            outside.join("keep.txt").exists(),
            "a symlinked stage is not followed"
        );
        assert!(dst_root.path().join("other.migrating/keep.txt").exists());
        assert!(dst_root.path().join("tomato/keep.txt").exists());
    }

    #[test]
    fn copy_tree_or_rollback_removes_its_stage_when_the_copy_fails() {
        let src_root = tempdir().unwrap();
        let dst_root = tempdir().unwrap();
        let src = src_root.path().join("from");
        let dst = dst_root.path().join("to");
        write(&src.join("ok.txt"), b"ok");
        // `copy_dir_recursive` refuses absolute symlink targets.
        std::os::unix::fs::symlink("/etc/passwd", src.join("unsafe")).unwrap();
        assert!(matches!(
            copy_tree_or_rollback(&src, &dst, &test_lock()),
            Err(FlatpakMigrationError::Io { .. })
        ));
        assert!(!dst.exists(), "a failed copy leaves no partial destination");
        assert!(stage_siblings(dst_root.path(), "to").is_empty());
    }

    #[test]
    fn copy_tree_or_rollback_never_touches_a_completed_import() {
        let src_root = tempdir().unwrap();
        let dst_root = tempdir().unwrap();
        let src = src_root.path().join("from");
        let dst = dst_root.path().join("to");
        write(&src.join("x.txt"), b"host");
        write(&dst.join("x.txt"), b"imported");
        assert!(matches!(
            copy_tree_or_rollback(&src, &dst, &test_lock()),
            Err(FlatpakMigrationError::DestinationNotEmpty(_))
        ));
        assert_eq!(fs::read(dst.join("x.txt")).unwrap(), b"imported");
    }

    #[test]
    fn copy_tree_or_rollback_errors_when_dst_non_empty() {
        let src_root = tempdir().unwrap();
        let dst_root = tempdir().unwrap();
        let src = src_root.path().join("from");
        let dst = dst_root.path().join("to");
        write(&src.join("x.txt"), b"x");
        write(&dst.join("existing.txt"), b"y");
        assert!(matches!(
            copy_tree_or_rollback(&src, &dst, &test_lock()),
            Err(FlatpakMigrationError::DestinationNotEmpty(_))
        ));
    }

    #[test]
    fn copy_tree_or_rollback_source_missing() {
        let dst_root = tempdir().unwrap();
        let src = dst_root.path().join("never");
        let dst = dst_root.path().join("to");
        assert!(matches!(
            copy_tree_or_rollback(&src, &dst, &test_lock()),
            Err(FlatpakMigrationError::SourceMissing(_))
        ));
    }
}
