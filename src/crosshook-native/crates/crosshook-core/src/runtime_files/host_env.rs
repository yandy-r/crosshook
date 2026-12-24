//! Private handoff files for the Flatpak host gateway's custom env vars.
//!
//! `platform::gateway` passes user-defined launch overrides to the host child
//! through a short-lived env file that the host `bash` sources and removes, so
//! the values never appear on the `flatpak-spawn` argv. The file must be
//! visible to the host and private to the user, so it lives in the runtime
//! state directory (`$XDG_RUNTIME_DIR/app/<app id>/crosshook` under Flatpak),
//! with `$XDG_CACHE_HOME/crosshook` as the fallback. It is never under `/tmp`.

use std::fs::File;
use std::path::PathBuf;

use uuid::Uuid;

use super::location::{CandidateRoot, LogDirCandidate, RuntimeDirInputs};
use super::open::open_new_file;
use super::state::state_dir_candidate;
use super::{open_private_dir, PrivateDir, RuntimeDirError, NATIVE_SUBDIR};
use crate::platform;

/// File name prefix of a host env handoff file.
pub(crate) const HOST_ENV_FILE_PREFIX: &str = "crosshook-host-env-";
/// File name suffix of a host env handoff file.
pub(crate) const HOST_ENV_FILE_SUFFIX: &str = ".env";

/// Creates a new, exclusive `0600` host env handoff file in the first usable
/// private directory, returning its path and an open write handle.
pub fn create_host_env_file() -> Result<(PathBuf, File), RuntimeDirError> {
    let cache_home = platform::base_dirs().map(|dirs| dirs.cache_dir().to_path_buf());
    let candidates = host_env_dir_candidates(&RuntimeDirInputs::detect(), cache_home);
    let dir = open_first_private_dir(&candidates)?;
    create_host_env_file_in(&dir)
}

/// Candidate directories for host env files, in preference order.
///
/// The runtime state directory first (cleared at logout), then the cache home.
/// Non-absolute inputs are dropped, so there is no `/tmp` or relative fallback.
pub(crate) fn host_env_dir_candidates(
    inputs: &RuntimeDirInputs,
    cache_home: Option<PathBuf>,
) -> Vec<LogDirCandidate> {
    let mut candidates: Vec<LogDirCandidate> = state_dir_candidate(inputs).into_iter().collect();
    if let Some(cache_home) = cache_home.filter(|path| path.is_absolute()) {
        candidates.push(LogDirCandidate {
            root: cache_home,
            relative: vec![NATIVE_SUBDIR],
            kind: CandidateRoot::State,
        });
    }
    candidates
}

/// Creates `crosshook-host-env-<uuid>.env` in `dir` with `O_CREAT | O_EXCL |
/// O_NOFOLLOW` at mode `0600`, relative to the verified directory handle.
pub(crate) fn create_host_env_file_in(
    dir: &PrivateDir,
) -> Result<(PathBuf, File), RuntimeDirError> {
    let name = format!(
        "{HOST_ENV_FILE_PREFIX}{}{HOST_ENV_FILE_SUFFIX}",
        Uuid::new_v4()
    );
    let fd = open_new_file(dir, &name).map_err(|errno| match errno {
        nix::errno::Errno::EEXIST | nix::errno::Errno::ELOOP => RuntimeDirError::UnsafeFile,
        other => std::io::Error::from_raw_os_error(other as i32).into(),
    })?;
    Ok((dir.path().join(name), File::from(fd)))
}

/// Opens the first usable private directory among `candidates`.
pub(super) fn open_first_private_dir(
    candidates: &[LogDirCandidate],
) -> Result<PrivateDir, RuntimeDirError> {
    for candidate in candidates {
        match open_private_dir(candidate) {
            Ok(dir) => return Ok(dir),
            Err(err) => tracing::warn!(
                reason = %err,
                candidate = %candidate.path().display(),
                "host handoff dir candidate rejected"
            ),
        }
    }
    Err(RuntimeDirError::NoUsableDir)
}
