//! Crash logs: the files a frontend's panic hook writes, the
//! `unacknowledged` marker that asks for a notice on the next start, and the
//! cap on how many logs are kept.
//!
//! Crash logs are operational log files (the same class as launch logs):
//! not TOML settings and not SQLite metadata. They live in `crashes/` next to
//! the structured log file (`$XDG_DATA_HOME/crosshook/logs/crashes`, inside
//! `~/.var/app/dev.crosshook.CrossHook/` under Flatpak). The directory is
//! `0700` and each file `0600`; files are created with `O_EXCL` (the marker
//! through a temp file and `rename`), and every open refuses a symlink in the
//! final component (`O_NOFOLLOW`).
//!
//! [`CrashLogDir::write`] runs inside a panic hook, so it never panics: every
//! failure is returned as an `io::Error` for the caller to report on stderr.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};

use chrono::{DateTime, Utc};

/// Directory name under the log directory.
pub const CRASH_DIR_NAME: &str = "crashes";
/// Marker file whose presence asks for a crash notice on the next start.
pub const MARKER_FILE_NAME: &str = "unacknowledged";
/// Crash logs kept; older ones are deleted after each write.
pub const MAX_CRASH_LOGS: usize = 10;
/// Largest crash log read back (for the notice or the diagnostics export).
pub const MAX_REPORT_BYTES: u64 = 1_048_576;

const FILE_PREFIX: &str = "crash-";
const FILE_SUFFIX: &str = ".log";
/// Marker contents are one file name; anything longer is not ours.
const MAX_MARKER_BYTES: u64 = 256;
/// Same-millisecond crashes get `-1` … `-9`.
const MAX_NAME_ATTEMPTS: u32 = 10;

/// Serializes marker replacement (a crash) with Dismiss's check-and-remove
/// inside one process, so Dismiss never deletes a newer crash's marker.
/// The instance lock keeps a second process from writing the same directory.
static MARKER_LOCK: Mutex<()> = Mutex::new(());
/// `try_lock` attempts before a panic hook writes the marker unlocked (the
/// panicking thread may itself hold the lock).
const MARKER_LOCK_ATTEMPTS: usize = 1_000;

fn marker_lock_bounded() -> Option<MutexGuard<'static, ()>> {
    for _ in 0..MARKER_LOCK_ATTEMPTS {
        match MARKER_LOCK.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::yield_now(),
        }
    }
    None
}

/// Redacts the home directory (and any `/home/<user>`) in crash report text.
/// Deterministic: `home` is passed in, so a panic hook can capture it once.
pub fn redact_home_paths(text: &str, home: &str) -> String {
    crate::presenter::sanitize_message_with_home(text, home)
}

/// The crash log directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashLogDir {
    dir: PathBuf,
}

/// A crash the user has not acknowledged yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCrash {
    /// The crash log's path (for "Open folder").
    pub log_path: PathBuf,
    /// The report text, or `None` when the log was deleted or unreadable.
    pub report: Option<String>,
}

impl CrashLogDir {
    /// `crashes/` next to the structured log file; `None` when the data
    /// directory cannot be resolved.
    pub fn resolve() -> Option<Self> {
        let log_file = crosshook_core::logging::log_file_path().ok()?;
        Some(Self::at(log_file.parent()?.join(CRASH_DIR_NAME)))
    }

    /// A crash log directory at `dir` (tests, explicit roots).
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The directory path.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// Writes `report` as `crash-<utc>.log`, sets the marker, then keeps the
    /// [`MAX_CRASH_LOGS`] newest logs (never deleting the new one, even when
    /// the clock went backwards). Returns the new log's path. The marker is
    /// best-effort: once the log is on disk the write counts as done. The
    /// caller redacts the report first ([`redact_home_paths`]).
    pub fn write(&self, report: &str, at: DateTime<Utc>) -> io::Result<PathBuf> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        let stamp = at.format("%Y%m%dT%H%M%S%.3fZ").to_string();
        let mut last_error = None;
        for attempt in 0..MAX_NAME_ATTEMPTS {
            let name = if attempt == 0 {
                format!("{FILE_PREFIX}{stamp}{FILE_SUFFIX}")
            } else {
                format!("{FILE_PREFIX}{stamp}-{attempt}{FILE_SUFFIX}")
            };
            let path = self.dir.join(&name);
            match create_private(&path) {
                Ok(mut file) => {
                    file.write_all(report.as_bytes())?;
                    file.flush()?;
                    // Without the marker no notice shows; the log still counts.
                    let _ = self.set_marker(&name);
                    // A failed prune leaves extra logs; the crash is recorded.
                    let _ = self.prune_except(MAX_CRASH_LOGS, Some(&path));
                    return Ok(path);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    last_error = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error.unwrap_or_else(|| io::Error::other("no free crash log name")))
    }

    /// [`CrashLogDir::write`] stamped with the current time.
    pub fn write_now(&self, report: &str) -> io::Result<PathBuf> {
        self.write(report, Utc::now())
    }

    /// Crash log paths, newest first. Symlinks and foreign files are ignored.
    pub fn logs(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_crash_file_name(name))
            .collect();
        // The fixed-width UTC stamp makes name order time order; comparing
        // without `.log` puts `<stamp>-1` after `<stamp>`.
        let stem = |name: &str| name.strip_suffix(FILE_SUFFIX).unwrap_or(name).to_owned();
        names.sort_unstable_by_key(|name| std::cmp::Reverse(stem(name)));
        names.into_iter().map(|name| self.dir.join(name)).collect()
    }

    /// Deletes all but the `keep` newest logs; returns how many were deleted.
    pub fn prune(&self, keep: usize) -> io::Result<usize> {
        self.prune_except(keep, None)
    }

    fn prune_except(&self, keep: usize, protect: Option<&Path>) -> io::Result<usize> {
        let mut logs = self.logs();
        if let Some(protect) = protect {
            // The protected log takes one of the `keep` places.
            logs.retain(|path| path != protect);
            logs.insert(0, protect.to_path_buf());
        }
        let mut removed = 0;
        for path in logs.into_iter().skip(keep) {
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(removed)
    }

    /// The crash the marker names, if the marker exists and is valid.
    pub fn pending(&self) -> Option<PendingCrash> {
        let marker = read_bounded(&self.dir.join(MARKER_FILE_NAME), MAX_MARKER_BYTES).ok()?;
        let name = String::from_utf8(marker).ok()?;
        let name = name.trim();
        if !is_crash_file_name(name) {
            return None;
        }
        let log_path = self.dir.join(name);
        let report = read_bounded(&log_path, MAX_REPORT_BYTES)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Some(PendingCrash { log_path, report })
    }

    /// Dismiss: deletes the marker if it still names `log_path`, so a
    /// newer crash keeps its notice. A missing marker is not an error.
    pub fn acknowledge(&self, log_path: &Path) -> io::Result<()> {
        let _guard = MARKER_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.pending() {
            Some(pending) if pending.log_path == log_path => {}
            _ => return Ok(()),
        }
        match fs::remove_file(self.dir.join(MARKER_FILE_NAME)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// `(file name, contents)` of each kept crash log, newest first, each
    /// read up to [`MAX_REPORT_BYTES`].
    pub fn read_all(&self) -> Vec<(String, Vec<u8>)> {
        self.logs()
            .into_iter()
            .take(MAX_CRASH_LOGS)
            .filter_map(|path| {
                let name = path.file_name()?.to_str()?.to_owned();
                Some((name, read_bounded(&path, MAX_REPORT_BYTES).ok()?))
            })
            .collect()
    }

    /// Writes the marker atomically (a private temp file renamed over it),
    /// so concurrent crashes never leave a mixed or empty marker.
    fn set_marker(&self, name: &str) -> io::Result<()> {
        let _guard = marker_lock_bounded();
        // `name` is unique, so the temp name is too.
        let temp = self.dir.join(format!(".{MARKER_FILE_NAME}-{name}"));
        let written = create_private(&temp).and_then(|mut file| {
            file.write_all(name.as_bytes())?;
            file.flush()
        });
        let renamed = written.and_then(|()| fs::rename(&temp, self.dir.join(MARKER_FILE_NAME)));
        if renamed.is_err() {
            let _ = fs::remove_file(&temp);
        }
        renamed
    }
}

/// `crash-<stamp>.log` with only stamp characters in between.
pub fn is_crash_file_name(name: &str) -> bool {
    name.len() <= 64
        && name
            .strip_prefix(FILE_PREFIX)
            .and_then(|rest| rest.strip_suffix(FILE_SUFFIX))
            .is_some_and(|stamp| {
                !stamp.is_empty()
                    && stamp
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'T' | b'Z' | b'.' | b'-'))
            })
}

/// Creates `path` as `0600`; refuses an existing file or symlink.
fn create_private(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(path)
}

/// Reads up to `limit` bytes of a regular file without following a symlink
/// (`O_NONBLOCK` so a FIFO planted in its place cannot hang the open).
fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut contents = Vec::new();
    file.take(limit).read_to_end(&mut contents)?;
    Ok(contents)
}

#[cfg(test)]
mod tests;
