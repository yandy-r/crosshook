//! CopyToPrefix trainer staging for a trainer the Flatpak sandbox cannot see.
//!
//! A portal pick resolves to its real host path, which may lie outside the
//! filesystems granted to the sandbox; `std::fs` cannot read it there. Such a
//! trainer is staged by one POSIX `sh` script run on the host through the
//! platform gateway, with the same rules as the in-sandbox Rust staging in
//! `trainer_staging.rs`: replace the staged directory, copy the trainer, copy
//! sibling files with a shared-dependency extension (symlinks followed), and
//! copy the known support directories recursively, skipping symlinks inside
//! them. A trainer the sandbox can see keeps the Rust path, so launches that
//! work today are unchanged.

use std::io;
use std::path::Path;
use std::process::Stdio;

use crate::platform::HostPathProbe;

/// Fixed, path-free error text for a failed host-side staging run.
pub(super) const HOST_STAGING_FAILED: &str = "trainer staging on the host failed";

/// Where the trainer is staged from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StagingRoute {
    /// `std::fs` in this process (the trainer is visible here).
    Sandbox,
    /// The host staging script through the gateway.
    Host,
}

/// Picks the route: the host route only under Flatpak, for a trainer the
/// sandbox cannot see but the host reports as a regular file. Anything else
/// keeps the in-sandbox route and its existing errors.
pub(super) fn choose_staging_route(
    trainer_host_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> StagingRoute {
    if !flatpak || trainer_host_path.is_file() {
        return StagingRoute::Sandbox;
    }
    if probe.is_file_on_host(&trainer_host_path.to_string_lossy()) {
        StagingRoute::Host
    } else {
        StagingRoute::Sandbox
    }
}

/// The staging script. Arguments: `$1` trainer path, `$2` trainer source
/// directory, `$3` staged directory, `$4` trainer file name.
const HOST_STAGING_SCRIPT: &str = r#"set -eu
trainer=$1
source_dir=$2
staged=$3
name=$4
rm -rf -- "$staged"
mkdir -p -- "$staged"
cp -- "$trainer" "$staged/$name"
copy_tree() (
  mkdir -p -- "$2"
  for entry in "$1"/* "$1"/.[!.]* "$1"/..?*; do
    if [ -L "$entry" ]; then continue; fi
    if [ ! -e "$entry" ]; then continue; fi
    if [ -d "$entry" ]; then
      copy_tree "$entry" "$2/${entry##*/}"
    else
      cp -- "$entry" "$2/${entry##*/}"
    fi
  done
)
for entry in "$source_dir"/* "$source_dir"/.[!.]* "$source_dir"/..?*; do
  if [ ! -f "$entry" ]; then continue; fi
  base=${entry##*/}
  if [ "$base" = "$name" ]; then continue; fi
  case $base in
    *.*) ;;
    *) continue ;;
  esac
  extension=$(printf '%s' "${base##*.}" | tr '[:upper:]' '[:lower:]')
  case $extension in
    dll|json|config|ini|pak|dat|bin) cp -- "$entry" "$staged/$base" ;;
  esac
done
for directory in assets data lib bin runtimes plugins locales cef resources; do
  if [ -d "$source_dir/$directory" ]; then
    copy_tree "$source_dir/$directory" "$staged/$directory"
  fi
done
"#;

/// Runs [`HOST_STAGING_SCRIPT`] through the gateway: on the host under
/// Flatpak, locally otherwise (which is how tests exercise it). Every path
/// must be absolute. Output is discarded (it would quote paths) and every
/// failure maps to [`HOST_STAGING_FAILED`].
pub(super) fn stage_on_host_with(
    trainer_host_path: &Path,
    trainer_source_dir: &Path,
    staged_directory: &Path,
    trainer_file_name: &std::ffi::OsStr,
    flatpak: bool,
) -> io::Result<()> {
    let failed = || io::Error::other(HOST_STAGING_FAILED);
    if ![trainer_host_path, trainer_source_dir, staged_directory]
        .iter()
        .all(|path| path.is_absolute())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            HOST_STAGING_FAILED,
        ));
    }
    let mut command = crate::platform::host_std_command_with("sh", flatpak);
    command
        .arg("-c")
        .arg(HOST_STAGING_SCRIPT)
        .arg("crosshook-stage-trainer")
        .arg(trainer_host_path)
        .arg(trainer_source_dir)
        .arg(staged_directory)
        .arg(trainer_file_name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        _ => Err(failed()),
    }
}
