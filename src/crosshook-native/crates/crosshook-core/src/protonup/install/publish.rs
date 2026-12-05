use std::path::Path;

use nix::errno::Errno;
use nix::fcntl::{renameat2, RenameFlags, AT_FDCWD};

use super::errors::{map_io_err, InstallError};

/// Publish a validated build without exposing a partial directory. On forced
/// replacement the old build moves into staging and is removed with it.
pub(super) fn publish_install(
    staged: &Path,
    installed: &Path,
    force: bool,
) -> Result<(), InstallError> {
    let rename = |flags| renameat2(AT_FDCWD, staged, AT_FDCWD, installed, flags);
    match rename(RenameFlags::RENAME_NOREPLACE) {
        Ok(()) => Ok(()),
        Err(Errno::EEXIST) if force => {
            let metadata = installed
                .symlink_metadata()
                .map_err(|error| map_io_err(error, "failed to inspect existing Proton install"))?;
            // A symlink is exchanged as an entry. Staging cleanup never
            // follows its target.
            if !metadata.is_dir() && !metadata.is_symlink() {
                return Err(InstallError::InvalidPath(
                    "existing Proton install is neither a directory nor a symlink".into(),
                ));
            }
            rename(RenameFlags::RENAME_EXCHANGE).map_err(|error| {
                map_io_err(error.into(), "failed to replace existing Proton install")
            })
        }
        Err(Errno::EEXIST) => Err(InstallError::AlreadyInstalled {
            path: installed.to_owned(),
        }),
        Err(error) => Err(map_io_err(error.into(), "failed to publish Proton install")),
    }
}
