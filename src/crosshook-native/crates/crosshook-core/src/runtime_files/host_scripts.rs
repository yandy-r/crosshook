//! Host-visible copies of the bundled Steam helper scripts.
//!
//! Under Flatpak the helpers live in `/app/resources`, which only the sandbox
//! can see. A launch that runs them on the host (`unshare --net` for network
//! isolation) needs copies at a path the host shares, so they are staged in a
//! private directory next to the host env handoff files:
//! `$XDG_RUNTIME_DIR/app/<app id>/crosshook/runtime-helpers`, falling back to
//! `$XDG_CACHE_HOME/crosshook/runtime-helpers`, never `/tmp`. The copies are
//! cache data, refreshed by every launch that needs them.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use nix::fcntl::renameat;
use nix::unistd::{unlinkat, UnlinkatFlags};

use super::host_env::{host_env_dir_candidates, open_first_private_dir};
use super::location::RuntimeDirInputs;
use super::{create_private_file_with_random_suffix, PrivateDir, RuntimeDirError};
use crate::platform;
use crate::runtime_helpers::RuntimeHelper;

/// Directory below the private handoff directory that holds the copies.
const HOST_SCRIPTS_SUBDIR: &str = "runtime-helpers";

/// Copies every [`RuntimeHelper`] of `source_dir` to the first usable
/// host-visible private directory and returns that directory.
///
/// All helpers are staged because they run and source each other from their
/// own directory.
pub(crate) fn stage_host_scripts(source_dir: &Path) -> Result<PathBuf, RuntimeDirError> {
    let cache_home = platform::base_dirs().map(|dirs| dirs.cache_dir().to_path_buf());
    let mut candidates = host_env_dir_candidates(&RuntimeDirInputs::detect(), cache_home);
    for candidate in &mut candidates {
        candidate.relative.push(HOST_SCRIPTS_SUBDIR);
    }
    let dir = open_first_private_dir(&candidates)?;
    stage_host_scripts_in(&dir, source_dir)?;
    Ok(dir.path().to_path_buf())
}

/// Stages the helpers in `dir`. Each file is written under a fresh name and
/// renamed into place, so a helper that is still running keeps reading its own
/// copy, and a file or symlink planted at the name is replaced, not followed.
pub(crate) fn stage_host_scripts_in(
    dir: &PrivateDir,
    source_dir: &Path,
) -> Result<(), RuntimeDirError> {
    for helper in RuntimeHelper::ALL {
        let name = helper.file_name();
        let contents = std::fs::read(source_dir.join(name))?;
        let (staged, mut file) = create_private_file_with_random_suffix(dir, name, "tmp")?;
        let staged_name = staged.file_name().ok_or(RuntimeDirError::UnsafeFile)?;
        let placed = file
            .write_all(&contents)
            .map_err(RuntimeDirError::from)
            .and_then(|()| Ok(renameat(dir, staged_name, dir, name)?));
        if let Err(error) = placed {
            let _ = unlinkat(dir, staged_name, UnlinkatFlags::NoRemoveDir);
            return Err(error);
        }
    }
    Ok(())
}
