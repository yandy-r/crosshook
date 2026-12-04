//! CopyToPrefix trainer staging for a trainer or prefix the Flatpak sandbox
//! cannot see.
//!
//! A portal pick resolves to its real host path, which may lie outside the
//! filesystems granted to the sandbox; `std::fs` cannot reach it there. Such a
//! trainer (or a prefix the staged copy must land in) is staged by one POSIX
//! `sh` script run on the host through the lifecycle gateway, with the same
//! rules as the in-sandbox Rust staging in `trainer_staging.rs` (the lists
//! come from its consts): replace the staged directory, copy the trainer, copy
//! sibling files with a shared-dependency extension (symlinks followed), and
//! copy the known support directories recursively, skipping symlinks inside
//! them. When the sandbox sees both, the Rust path runs as before, so
//! launches that work today are unchanged.

use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use super::trainer_staging::{
    SHARED_DEPENDENCY_EXTENSIONS, STAGED_TRAINER_ROOT, SUPPORT_DIRECTORIES,
};
use crate::platform::{host_std_command_lifecycle_with, run_bounded, HostPathProbe};

/// Fixed, path-free error text for a failed host-side staging run.
pub(super) const HOST_STAGING_FAILED: &str = "trainer staging on the host failed";

/// How long the host staging script may run before it is killed. Generous:
/// it copies the trainer's support directories, which can be large.
const HOST_STAGING_TIMEOUT: Duration = Duration::from_secs(120);

/// Where the trainer is staged from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StagingRoute {
    /// `std::fs` in this process (trainer and prefix are visible here).
    Sandbox,
    /// The host staging script through the gateway.
    Host,
}

/// Picks the route. The host route is taken only under Flatpak, when the
/// sandbox cannot see the trainer but the host reports it as a regular file,
/// or when the sandbox cannot see the Wine prefix but the host reports it as
/// a directory. Anything else keeps the in-sandbox route and its existing
/// errors. Both paths must already be normalized.
pub(super) fn choose_staging_route(
    trainer_host_path: &Path,
    wine_prefix_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> StagingRoute {
    if !flatpak {
        return StagingRoute::Sandbox;
    }
    let trainer_only_on_host =
        !trainer_host_path.is_file() && probe.is_file_on_host(&trainer_host_path.to_string_lossy());
    let prefix_only_on_host =
        !wine_prefix_path.is_dir() && probe.is_dir_on_host(&wine_prefix_path.to_string_lossy());
    if trainer_only_on_host || prefix_only_on_host {
        StagingRoute::Host
    } else {
        StagingRoute::Sandbox
    }
}

/// The staging script. Arguments: `$1` trainer path, `$2` trainer source
/// directory, `$3` staged directory, `$4` trainer file name. The staged
/// directory must sit under `drive_c/<STAGED_TRAINER_ROOT>/` or the script
/// refuses to touch it.
fn host_staging_script() -> String {
    let extensions = SHARED_DEPENDENCY_EXTENSIONS.join("|");
    let directories = SUPPORT_DIRECTORIES.join(" ");
    format!(
        r#"set -eu
export LC_ALL=C
trainer=$1
source_dir=$2
staged=$3
name=$4
case $staged in
  */drive_c/{STAGED_TRAINER_ROOT}/?*) ;;
  *) exit 64 ;;
esac
rm -rf -- "$staged"
mkdir -p -- "$staged"
cp -- "$trainer" "$staged/$name"
copy_tree() (
  mkdir -p -- "$2"
  for entry in "$1"/* "$1"/.[!.]* "$1"/..?*; do
    if [ -L "$entry" ]; then continue; fi
    if [ ! -e "$entry" ]; then continue; fi
    if [ -d "$entry" ]; then
      copy_tree "$entry" "$2/${{entry##*/}}"
    else
      cp -- "$entry" "$2/${{entry##*/}}"
    fi
  done
)
for entry in "$source_dir"/* "$source_dir"/.[!.]* "$source_dir"/..?*; do
  if [ ! -f "$entry" ]; then continue; fi
  base=${{entry##*/}}
  if [ "$base" = "$name" ]; then continue; fi
  case $base in
    *.*) ;;
    *) continue ;;
  esac
  extension=$(printf '%s' "${{base##*.}}" | tr '[:upper:]' '[:lower:]')
  case $extension in
    {extensions}) cp -- "$entry" "$staged/$base" ;;
  esac
done
for directory in {directories}; do
  if [ -d "$source_dir/$directory" ]; then
    copy_tree "$source_dir/$directory" "$staged/$directory"
  fi
done
"#
    )
}

/// Runs the staging script through the lifecycle gateway (on the host under
/// Flatpak, bound to this process with `--watch-bus`; locally otherwise, which
/// is how tests exercise it), killed after [`HOST_STAGING_TIMEOUT`]. Every
/// path must be absolute. Output is discarded (it would quote paths) and every
/// failure maps to [`HOST_STAGING_FAILED`].
pub(super) fn stage_on_host_with(
    trainer_host_path: &Path,
    trainer_source_dir: &Path,
    staged_directory: &Path,
    trainer_file_name: &std::ffi::OsStr,
    flatpak: bool,
) -> io::Result<()> {
    if ![trainer_host_path, trainer_source_dir, staged_directory]
        .iter()
        .all(|path| path.is_absolute())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            HOST_STAGING_FAILED,
        ));
    }
    let mut command = host_std_command_lifecycle_with("sh", flatpak);
    command
        .arg("-c")
        .arg(host_staging_script())
        .arg("crosshook-stage-trainer")
        .arg(trainer_host_path)
        .arg(trainer_source_dir)
        .arg(staged_directory)
        .arg(trainer_file_name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    run_bounded(command, HOST_STAGING_TIMEOUT).map_err(|error| {
        tracing::warn!(kind = ?error.kind(), "trainer staging on the host failed");
        io::Error::new(error.kind(), HOST_STAGING_FAILED)
    })
}
