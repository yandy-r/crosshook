//! Bounded reads and strict decoding of the `user.document-portal.host-path`
//! xattr, shared by the persisted-path repair
//! ([`normalize_flatpak_host_path`](super::normalize_flatpak_host_path)) and
//! the picked-path resolver.
//!
//! The xattr lives on the document portal's FUSE filesystem, so a read goes
//! through the portal daemon and can stall when that daemon hangs. Every read:
//!
//! - is a single `getxattr(2)` into a fixed [`MAX_PORTAL_HOST_PATH_XATTR_LEN`]
//!   buffer, so a value larger than any host path is unreadable and the
//!   allocation never depends on what the filesystem reports;
//! - runs on its own thread and is awaited for at most [`XATTR_READ_TIMEOUT`];
//! - is skipped while [`MAX_STALLED_XATTR_READS`] earlier reads have timed out
//!   and not yet returned, because each keeps its thread until the syscall
//!   returns. Reads that answer in time are never counted as stalled, so
//!   concurrent lookups against a healthy portal are not skipped;
//! - is skipped while [`MAX_IN_FLIGHT_XATTR_READS`] reads are running, a hard
//!   cap on reader threads that also holds for a burst of callers arriving
//!   before any of them has timed out.
//!
//! An unreadable, timed-out, skipped, oversized or undecodable value is
//! `None`; each caller then applies its own documented fallback.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::Duration;

/// NUL-terminated name of the xattr the document portal sets on its files.
pub(crate) const DOCUMENT_PORTAL_HOST_PATH_XATTR: &[u8] = b"user.document-portal.host-path\0";

/// Largest xattr value read, in bytes: Linux `PATH_MAX`, which also covers the
/// optional trailing NUL some portal versions include. Longer values are not
/// usable host paths.
pub(crate) const MAX_PORTAL_HOST_PATH_XATTR_LEN: usize = 4096;

/// Upper bound for waiting on one xattr read.
pub(crate) const XATTR_READ_TIMEOUT: Duration = Duration::from_secs(1);

/// Number of timed-out reads still blocked in `getxattr(2)` at which new
/// reads are skipped, so a hung portal stops costing callers the timeout.
pub(crate) const MAX_STALLED_XATTR_READS: usize = 2;

/// Number of running reads (answered in time or not) at which new reads are
/// skipped: a hard cap on reader threads. Far above what healthy concurrent
/// lookups need, since each one takes microseconds.
pub(crate) const MAX_IN_FLIGHT_XATTR_READS: usize = 16;

/// Process-wide counters that bound xattr reads.
pub(crate) struct XattrReadLimits {
    in_flight: AtomicUsize,
    stalled: AtomicUsize,
    max_in_flight: usize,
    max_stalled: usize,
}

impl XattrReadLimits {
    /// Limits that skip new reads once `max_in_flight` reads are running or
    /// `max_stalled` reads have timed out without returning.
    pub(crate) const fn new(max_in_flight: usize, max_stalled: usize) -> Self {
        Self {
            in_flight: AtomicUsize::new(0),
            stalled: AtomicUsize::new(0),
            max_in_flight,
            max_stalled,
        }
    }

    /// Number of reads whose thread is still running.
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::SeqCst)
    }

    /// Number of reads that timed out and are still blocked.
    pub(crate) fn stalled(&self) -> usize {
        self.stalled.load(Ordering::SeqCst)
    }

    /// Reserves a reader slot, or `None` when a limit is reached. The slot is
    /// returned when the reader thread finishes (see [`FinishOnDrop`]).
    fn try_reserve(&'static self) -> Option<ReservedRead> {
        if self.stalled() >= self.max_stalled {
            return None;
        }
        self.in_flight
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |running| {
                (running < self.max_in_flight).then_some(running + 1)
            })
            .ok()?;
        Some(ReservedRead { limits: self })
    }
}

/// A reserved reader slot; released on drop unless handed to a reader thread.
struct ReservedRead {
    limits: &'static XattrReadLimits,
}

impl Drop for ReservedRead {
    fn drop(&mut self) {
        self.limits.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Read limits shared by every xattr read in the process.
pub(crate) static XATTR_READ_LIMITS: XattrReadLimits =
    XattrReadLimits::new(MAX_IN_FLIGHT_XATTR_READS, MAX_STALLED_XATTR_READS);

/// Validates a raw host path from the xattr or a `GetHostPaths` reply: one
/// trailing NUL is stripped; the rest must be NUL-free, UTF-8 and absolute.
/// Nothing is trimmed, since whitespace is a legal file-name byte.
pub(crate) fn decode_portal_host_path(raw: &[u8]) -> Option<&str> {
    let raw = raw.strip_suffix(b"\0").unwrap_or(raw);
    if raw.contains(&0) {
        return None;
    }
    std::str::from_utf8(raw)
        .ok()
        .filter(|path| path.starts_with('/'))
}

/// Xattr value of `path`, read on a separate thread and bounded by
/// [`XATTR_READ_TIMEOUT`] and [`XATTR_READ_LIMITS`]. Blocks the caller for
/// at most the timeout; `None` when the value is absent, unreadable, too
/// large, timed out, or when a read limit is reached.
pub(crate) fn read_document_portal_host_path_xattr_bounded(path: &str) -> Option<Vec<u8>> {
    #[cfg(test)]
    if let Some(value) = TEST_PORTAL_HOST_PATH.with_borrow(|mapping| {
        let (portal, host) = mapping.as_ref()?;
        (portal == path).then(|| host.as_bytes().to_vec())
    }) {
        return Some(value);
    }
    let owned = path.to_string();
    bounded_blocking_read(&XATTR_READ_LIMITS, XATTR_READ_TIMEOUT, move || {
        read_document_portal_host_path_xattr_bytes(&owned)
    })
}

#[cfg(test)]
thread_local! {
    static TEST_PORTAL_HOST_PATH: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_test_portal_host_path(portal: &str, host: &str, check: impl FnOnce()) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_PORTAL_HOST_PATH.replace(None);
        }
    }

    assert!(TEST_PORTAL_HOST_PATH
        .replace(Some((portal.into(), host.into())))
        .is_none());
    let _reset = Reset;
    check();
}

/// Outcome of one read, shared by the reading thread and its caller so that
/// exactly one of them decides whether the read counts as stalled.
#[derive(Default)]
struct ReadProgress {
    finished: bool,
    stalled: bool,
}

/// Runs `read` on its own thread and waits for it at most `timeout`.
///
/// Returns `None` without running `read` when `limits` has no free slot, and
/// `None` on timeout. A read that times out is counted as stalled until it
/// returns; a read that answers in time is never counted as stalled.
pub(crate) fn bounded_blocking_read<F>(
    limits: &'static XattrReadLimits,
    timeout: Duration,
    read: F,
) -> Option<Vec<u8>>
where
    F: FnOnce() -> Option<Vec<u8>> + Send + 'static,
{
    let Some(reserved) = limits.try_reserve() else {
        tracing::debug!(
            in_flight = limits.in_flight(),
            stalled = limits.stalled(),
            "document-portal xattr reads saturated; skipping xattr lookup"
        );
        return None;
    };
    let progress = Arc::new(Mutex::new(ReadProgress::default()));
    let thread_progress = Arc::clone(&progress);
    let (sender, receiver) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("portal-xattr".to_string())
        .spawn(move || {
            // Finish the read (release its slot, uncount a stall) even if
            // `read` panics.
            let _finish = FinishOnDrop {
                progress: thread_progress,
                reserved,
            };
            // The caller may have stopped waiting; a closed channel is fine.
            let _ = sender.send(read());
        });
    if let Err(error) = spawned {
        // The closure, and with it the reserved slot, was dropped.
        tracing::debug!(%error, "could not start the document-portal xattr read");
        return None;
    }
    match receiver.recv_timeout(timeout) {
        Ok(value) => value,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            {
                let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
                if !progress.finished {
                    progress.stalled = true;
                    limits.stalled.fetch_add(1, Ordering::SeqCst);
                }
            }
            tracing::warn!(
                timeout_ms = timeout.as_millis(),
                "document-portal xattr read timed out"
            );
            None
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            tracing::debug!("document-portal xattr read ended without a value");
            None
        }
    }
}

/// Finishes a read when its thread is done: uncounts it as stalled if the
/// caller had already given up on it, then releases its reader slot.
struct FinishOnDrop {
    progress: Arc<Mutex<ReadProgress>>,
    reserved: ReservedRead,
}

impl Drop for FinishOnDrop {
    fn drop(&mut self) {
        let mut progress = self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        progress.finished = true;
        if progress.stalled {
            self.reserved.limits.stalled.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Raw value of the `user.document-portal.host-path` xattr on `path`, read
/// with one unbounded-in-time `getxattr(2)`; `None` when it is absent, empty,
/// larger than [`MAX_PORTAL_HOST_PATH_XATTR_LEN`] or unreadable. Call it only
/// off a thread that must stay responsive (see
/// [`read_document_portal_host_path_xattr_bounded`]).
pub(crate) fn read_document_portal_host_path_xattr_bytes(path: &str) -> Option<Vec<u8>> {
    #[cfg(target_os = "linux")]
    {
        use std::ffi::{CStr, CString};

        let c_path = CString::new(path.as_bytes()).ok()?;
        let attr_name = CStr::from_bytes_with_nul(DOCUMENT_PORTAL_HOST_PATH_XATTR).ok()?;
        read_xattr_value_with(|buffer| {
            // SAFETY: `c_path` and `attr_name` are NUL-terminated and outlive
            // the call; `buffer` is a live, writable slice of `buffer.len()`
            // bytes, and the kernel writes at most that many.
            let written = unsafe {
                nix::libc::getxattr(
                    c_path.as_ptr(),
                    attr_name.as_ptr(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                )
            };
            usize::try_from(written).map_err(|_| io::Error::last_os_error())
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        None
    }
}

/// Reads an xattr value with a single call of `get` into a fixed
/// [`MAX_PORTAL_HOST_PATH_XATTR_LEN`]-byte buffer. `get` behaves like
/// `getxattr(2)`: it returns the value's length, or an error (`ERANGE` when the
/// value does not fit). An empty value, an error, or a length past the buffer
/// is `None`.
pub(crate) fn read_xattr_value_with(
    get: impl FnOnce(&mut [u8]) -> io::Result<usize>,
) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; MAX_PORTAL_HOST_PATH_XATTR_LEN];
    match get(&mut buffer) {
        Ok(0) => None,
        Ok(written) if written <= buffer.len() => {
            buffer.truncate(written);
            Some(buffer)
        }
        Ok(_) => None,
        Err(error) => {
            if error.raw_os_error() == Some(nix::libc::ERANGE) {
                tracing::debug!(
                    max_len = MAX_PORTAL_HOST_PATH_XATTR_LEN,
                    "document-portal xattr value is too large; treating it as unreadable"
                );
            }
            None
        }
    }
}
