//! SQLite's `SHARED` lock, taken on the pinned `pga.db` handle.
//!
//! The in-memory copy bypasses SQLite, so the copy itself must hold the lock a
//! SQLite reader would hold. SQLite's unix VFS locks byte ranges of the
//! database file: a reader holds a read lock on the `SHARED` range, and a
//! writer needs a write lock on that range (`EXCLUSIVE`) before any page of an
//! uncommitted transaction reaches the file. While the copy holds `SHARED`, no
//! writer can spill or commit pages, so the bytes read are one committed state.
//! Open-file-description locks conflict with SQLite's POSIX locks in other
//! processes and stay with this handle only.

use std::fs::File;
use std::os::fd::AsFd;
use std::thread;
use std::time::Duration;

use nix::errno::Errno;
use nix::fcntl::{fcntl, FcntlArg};
use nix::libc;

/// SQLite's lock bytes (`sqlite3.c`: `PENDING_BYTE`, `RESERVED_BYTE`,
/// `SHARED_FIRST`, `SHARED_SIZE`).
const PENDING_BYTE: i64 = 0x4000_0000;
const RESERVED_BYTE: i64 = PENDING_BYTE + 1;
const SHARED_FIRST: i64 = PENDING_BYTE + 2;
const SHARED_SIZE: i64 = 510;

/// Attempts while a writer holds `PENDING` or `EXCLUSIVE`, and the pause
/// between them (a short Lutris write finishes well within this).
const LOCK_ATTEMPTS: usize = 20;
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(25);

/// Why the `SHARED` lock could not be taken.
#[derive(Debug)]
pub(super) enum LockError {
    /// A writer kept the database locked for every attempt.
    Busy,
    /// `fcntl` failed for another reason.
    Io(Errno),
}

/// A held `SHARED` lock; dropping it releases the lock.
pub(super) struct SharedLock<'a> {
    file: &'a File,
}

impl Drop for SharedLock<'_> {
    fn drop(&mut self) {
        let _ = set_lock(self.file, libc::F_UNLCK, SHARED_FIRST, SHARED_SIZE);
    }
}

/// Takes `SHARED` the way SQLite does: read-lock `PENDING` (so a writer
/// waiting for `EXCLUSIVE` is not starved), read-lock the `SHARED` range, then
/// drop `PENDING`. Retries while a writer holds either.
pub(super) fn lock_shared(file: &File) -> Result<SharedLock<'_>, LockError> {
    for attempt in 0..LOCK_ATTEMPTS {
        if attempt > 0 {
            thread::sleep(LOCK_RETRY_DELAY);
        }
        match try_lock_shared(file) {
            Ok(()) => return Ok(SharedLock { file }),
            Err(Errno::EAGAIN | Errno::EACCES) => {}
            Err(errno) => return Err(LockError::Io(errno)),
        }
    }
    Err(LockError::Busy)
}

fn try_lock_shared(file: &File) -> Result<(), Errno> {
    set_lock(file, libc::F_RDLCK, PENDING_BYTE, 1)?;
    let shared = set_lock(file, libc::F_RDLCK, SHARED_FIRST, SHARED_SIZE);
    let released = set_lock(file, libc::F_UNLCK, PENDING_BYTE, 1);
    shared?;
    released
}

/// Whether another connection holds `RESERVED` (a write transaction that has
/// not reached `EXCLUSIVE`, so its pages are still only in its journal).
pub(super) fn reserved_held(file: &File) -> Result<bool, Errno> {
    let mut probe = flock(libc::F_WRLCK, RESERVED_BYTE, 1);
    fcntl(file.as_fd(), FcntlArg::F_OFD_GETLK(&mut probe))?;
    Ok(i32::from(probe.l_type) != libc::F_UNLCK)
}

fn set_lock(file: &File, kind: libc::c_int, start: i64, len: i64) -> Result<(), Errno> {
    fcntl(
        file.as_fd(),
        FcntlArg::F_OFD_SETLK(&flock(kind, start, len)),
    )
    .map(drop)
}

fn flock(kind: libc::c_int, start: i64, len: i64) -> libc::flock {
    // SAFETY: `flock` is plain old data; zero is a valid value for every field,
    // and OFD locks require `l_pid == 0`.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = kind as libc::c_short;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    lock.l_start = start;
    lock.l_len = len;
    lock
}
