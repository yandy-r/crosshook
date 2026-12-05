//! Cross-process lock around the first-run import.
//!
//! The GUI imports under its instance lock, but the CLI runs beside the GUI
//! without it. Both import into the same sandbox tree through the same
//! `<dst>.migrating` stage paths and the metadata DB trio's temp files, so two
//! concurrent imports could delete each other's stage or temps, or let one
//! process open a DB the other is still importing. Every import therefore
//! holds an exclusive `flock` on one file next to the sandbox data root; the
//! second process waits, then finds the tree populated and imports nothing.
//!
//! The lock does not depend on the instance lock or `XDG_RUNTIME_DIR`: it
//! lives in the sandbox data root itself. The copier takes an [`ImportLock`]
//! by reference, so stage cleanup can only run while the lock is held.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Lock file name, beside (not inside) the imported `crosshook/` subtree so
/// it never counts as imported data.
const LOCK_FILE_NAME: &str = ".crosshook-flatpak-import.lock";

/// The lock file used for `sandbox_data_root`.
pub(crate) fn lock_path(sandbox_data_root: &Path) -> PathBuf {
    sandbox_data_root.join(LOCK_FILE_NAME)
}

/// Proof that this process holds the import lock. Released on drop (or when
/// the process exits).
#[derive(Debug)]
pub(crate) struct ImportLock {
    _file: File,
}

#[cfg(test)]
impl ImportLock {
    /// Takes the lock for a scratch data root in unit tests.
    pub(crate) fn for_test(sandbox_data_root: &Path) -> Self {
        acquire(sandbox_data_root).expect("take the import lock in a test")
    }
}

/// Blocks until this process holds the import lock.
pub(crate) fn acquire(sandbox_data_root: &Path) -> io::Result<ImportLock> {
    fs::create_dir_all(sandbox_data_root)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits() | nix::fcntl::OFlag::O_CLOEXEC.bits())
        .open(lock_path(sandbox_data_root))?;
    file.lock()?;
    Ok(ImportLock { _file: file })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_second_holder_waits_for_the_first() {
        let root = tempfile::tempdir().unwrap();
        let first = acquire(root.path()).unwrap();

        let (tx, rx) = mpsc::channel();
        let dir = root.path().to_path_buf();
        let waiter = std::thread::spawn(move || {
            let _second = acquire(&dir).unwrap();
            tx.send(()).unwrap();
        });

        assert!(
            rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "the second holder must wait while the first holds the lock"
        );
        drop(first);
        rx.recv_timeout(Duration::from_secs(10))
            .expect("the second holder gets the lock once the first releases it");
        waiter.join().unwrap();
    }

    #[test]
    fn creates_the_data_root_and_a_private_lock_file() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let data_root = root.path().join("data");
        drop(acquire(&data_root).unwrap());
        let mode = fs::metadata(lock_path(&data_root))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn refuses_a_symlinked_lock_file() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("elsewhere");
        fs::write(&target, b"").unwrap();
        std::os::unix::fs::symlink(&target, lock_path(root.path())).unwrap();
        assert!(acquire(root.path()).is_err());
    }
}
