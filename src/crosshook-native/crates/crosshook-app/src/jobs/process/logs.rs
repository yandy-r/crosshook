//! Log-file creation and target slugs.
//!
//! The private log directory is resolved and verified at bootstrap
//! (`crosshook_core::runtime_files`); services hold it as a [`LogDir`] and
//! create log files relative to its open handle, re-resolving it once when it
//! was deleted while the app runs.

mod dir;
pub(crate) use dir::describe_log_failure;
pub use dir::LogDir;

#[cfg(test)]
mod tests;

/// A [`LogDir`] at `<root>/logs` for tests, so no test touches the real
/// runtime or state directory.
#[cfg(test)]
pub(crate) fn test_log_dir(root: &std::path::Path) -> LogDir {
    use crosshook_core::runtime_files::{open_private_dir, CandidateRoot, LogDirCandidate};

    let candidate = LogDirCandidate {
        root: root.to_path_buf(),
        relative: vec!["logs"],
        kind: CandidateRoot::State,
    };
    LogDir::new(open_private_dir(&candidate), move || {
        open_private_dir(&candidate)
    })
}

/// A [`LogDir`] that failed to open, for tests of the unusable-directory path.
#[cfg(test)]
pub(crate) fn unusable_log_dir() -> LogDir {
    use crosshook_core::runtime_files::RuntimeDirError;

    LogDir::new(Err(RuntimeDirError::NoUsableDir), || {
        Err(RuntimeDirError::NoUsableDir)
    })
}

/// Longest slug kept, so `<prefix>-<slug>-<millis>-N.log.gamescope.pid` stays
/// well under the 255-byte file name limit.
const MAX_SLUG_CHARS: usize = 64;

/// Lowercases ASCII alphanumerics, maps everything else to `-`, keeps at most
/// [`MAX_SLUG_CHARS`] characters and trims `-`; returns `fallback` when nothing
/// remains.
pub fn slugify_target(name: &str, fallback: &str) -> String {
    let slug: String = name
        .chars()
        .take(MAX_SLUG_CHARS)
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();

    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}
