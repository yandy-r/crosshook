//! The shared private log directory handle and its one-shot re-resolve.
//!
//! The directory is resolved and verified once at bootstrap and held open. If
//! it is deleted while the app runs (by the user or a cleanup job), creating a
//! log file relative to the stale handle fails with `ENOENT`; the next log
//! creation then re-resolves the directory once, swaps the shared handle and
//! retries, so later job starts work again without a restart.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crosshook_core::runtime_files::{self, PrivateDir, RuntimeDirError};

use crate::{AppError, AppErrorKind};

/// Text of the error when no private log directory could be opened.
const MSG_NO_LOG_DIR: &str = "no private log directory available";

/// The open directory, or the reason it could not be opened.
type Opened = Result<Arc<PrivateDir>, Arc<RuntimeDirError>>;

/// Re-resolves the directory after the held one was deleted.
type Reopen = dyn Fn() -> Result<PrivateDir, RuntimeDirError> + Send + Sync;

/// The private launch log directory shared by every service, or the reason it
/// could not be opened.
///
/// Clones share one handle: when one service re-resolves a deleted directory,
/// every other service sees the new handle. An unusable directory is not fatal
/// to bootstrap: only job starts that need a log fail, through
/// [`LogDir::create_log_file`], with a fixed path-free message (the stored
/// reason is logged, never sent over IPC).
#[derive(Clone)]
pub struct LogDir {
    current: Arc<Mutex<Opened>>,
    reopen: Option<Arc<Reopen>>,
}

impl LogDir {
    /// A directory opened at bootstrap that `reopen` re-resolves when it has
    /// been deleted.
    pub(crate) fn new(
        opened: Result<PrivateDir, RuntimeDirError>,
        reopen: impl Fn() -> Result<PrivateDir, RuntimeDirError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            current: Arc::new(Mutex::new(opened.map(Arc::new).map_err(Arc::new))),
            reopen: Some(Arc::new(reopen)),
        }
    }

    /// A directory that is never re-resolved (one short-lived CLI launch).
    pub(crate) fn fixed(dir: PrivateDir) -> Self {
        Self {
            current: Arc::new(Mutex::new(Ok(Arc::new(dir)))),
            reopen: None,
        }
    }

    /// Path of the directory currently held, if any.
    #[cfg(test)]
    pub(crate) fn path(&self) -> Option<PathBuf> {
        self.lock()
            .as_ref()
            .ok()
            .map(|dir| dir.path().to_path_buf())
    }

    /// Whether a directory is currently held.
    pub(crate) fn is_usable(&self) -> bool {
        self.lock().is_ok()
    }

    /// Creates `<dir>/<prefix>-<slug>-<millis>.log` with mode `0o600` and
    /// returns its path together with the open, write-only handle.
    ///
    /// The file is created relative to the verified directory handle with
    /// exclusive creation and a `-N` uniqueness suffix when the
    /// same-millisecond name already exists (see
    /// [`runtime_files::create_unique_log_file`]), so two sessions that start
    /// within one millisecond never share, and never truncate, one log file.
    /// Callers attach child stdio to (clones of) the returned handle instead
    /// of reopening the path. When the held directory was deleted (`ENOENT`),
    /// it is re-resolved once and the creation retried in the new directory.
    ///
    /// Blocking filesystem work: call from a blocking context.
    ///
    /// # Errors
    /// `Io` with "no private log directory available" when no directory is
    /// held or a deleted one cannot be re-resolved; otherwise `Io` carrying the
    /// path-free reason when the clock is before the Unix epoch or the file
    /// cannot be created.
    pub(crate) fn create_log_file(
        &self,
        prefix: &str,
        target_slug: &str,
    ) -> Result<(PathBuf, File), AppError> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| AppError::new(AppErrorKind::Io, error.to_string()))?
            .as_millis();
        let stem = format!("{prefix}-{target_slug}-{timestamp}");
        let dir = self.require()?;
        match runtime_files::create_unique_log_file(&dir, &stem) {
            Err(RuntimeDirError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                let dir = self.reresolve(&dir)?;
                runtime_files::create_unique_log_file(&dir, &stem).map_err(io_error)
            }
            created => created.map_err(io_error),
        }
    }

    /// The directory currently held.
    fn require(&self) -> Result<Arc<PrivateDir>, AppError> {
        self.lock().clone().map_err(|reason| {
            tracing::warn!(reason = %reason, "job needs a log but the private log directory is unavailable");
            no_log_dir()
        })
    }

    /// Replaces `stale` (whose directory was deleted) with a freshly resolved
    /// directory, unless another caller already did.
    fn reresolve(&self, stale: &Arc<PrivateDir>) -> Result<Arc<PrivateDir>, AppError> {
        let Some(reopen) = &self.reopen else {
            tracing::warn!("the private log directory was deleted and is not re-resolved");
            return Err(no_log_dir());
        };
        let mut current = self.lock();
        if let Ok(dir) = &*current {
            if !Arc::ptr_eq(dir, stale) {
                return Ok(Arc::clone(dir));
            }
        }
        match reopen() {
            Ok(dir) => {
                let dir = Arc::new(dir);
                *current = Ok(Arc::clone(&dir));
                tracing::info!("the private log directory was deleted; re-resolved it");
                Ok(dir)
            }
            Err(reason) => {
                tracing::warn!(reason = %reason, "the private log directory was deleted and could not be re-resolved");
                Err(no_log_dir())
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Opened> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for LogDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogDir")
            .field("usable", &self.is_usable())
            .field("reresolves", &self.reopen.is_some())
            .finish()
    }
}

/// Prefixes a log-creation failure with `failed to create the <what> log: `,
/// leaving the fixed "no private log directory available" text unchanged so
/// every job start reports an unusable directory the same way.
pub(crate) fn describe_log_failure(error: AppError, what: &str) -> AppError {
    if error.message() == MSG_NO_LOG_DIR {
        return error;
    }
    AppError::new(
        AppErrorKind::Io,
        format!("failed to create the {what} log: {}", error.message()),
    )
}

fn no_log_dir() -> AppError {
    AppError::new(AppErrorKind::Io, MSG_NO_LOG_DIR)
}

fn io_error(error: RuntimeDirError) -> AppError {
    AppError::new(AppErrorKind::Io, error.to_string())
}
