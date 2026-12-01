//! Checks and writes for files exported to a user-chosen path (TOML and
//! community profile exports, YAN-861).
//!
//! A target must be absolute, carry the export's extension, sit in an
//! existing folder, be a regular file if it exists (after following
//! symlinks), and both the entry (its folder resolved) and what it resolves
//! to lie outside every CrossHook store: the profiles,
//! config, data and state directories. A store root that exists but cannot
//! be resolved fails closed. The write is atomic (`write_atomic`: a temp
//! file renamed over the target, so a FIFO is replaced, never opened).
//! Errors carry no paths.
//!
//! Not race-free: the folder is resolved before `write_atomic` resolves it
//! again (no `openat2` pinned handles), the same limit as the containment
//! checks elsewhere.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crosshook_core::fs_util::write_atomic;

use crate::{AppError, AppErrorKind};

fn invalid(message: &'static str) -> AppError {
    AppError::validation("path", message)
}

/// A path-free error for a failed file operation; the detail is logged.
pub(crate) fn io_error(error: &std::io::Error, action: &str) -> AppError {
    tracing::warn!(%error, action, "export file operation failed");
    let kind = if error.kind() == ErrorKind::NotFound {
        AppErrorKind::NotFound
    } else {
        AppErrorKind::Io
    };
    AppError::new(kind, format!("could not {action} the file"))
}

/// CrossHook's own directories plus `stores` (the services' base paths,
/// which tests and fixtures point elsewhere).
pub(crate) fn protected_roots(stores: &[&Path]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = stores.iter().map(|path| path.to_path_buf()).collect();
    if let Some(dirs) = crosshook_core::platform::base_dirs() {
        roots.push(dirs.config_dir().join("crosshook"));
        roots.push(dirs.data_local_dir().join("crosshook"));
        if let Some(state) = dirs.state_dir() {
            roots.push(state.join("crosshook"));
        }
    }
    roots
}

/// Checks `output` as an export target with `extension` (see the module
/// docs).
pub(crate) fn check_export_target(
    roots: &[PathBuf],
    output: &Path,
    extension: &str,
) -> Result<(), AppError> {
    if !output.is_absolute() {
        return Err(invalid("the export path must be absolute"));
    }
    let matches = output
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(extension));
    if !matches {
        return Err(invalid("the export path has the wrong file extension"));
    }
    let (Some(parent), Some(file_name)) = (output.parent(), output.file_name()) else {
        return Err(invalid("the export path must name a file"));
    };
    // The entry's folder: a symlink entry inside a store (say a profile
    // linked to an outside file) must not be written through.
    let entry = fs::canonicalize(parent)
        .map_err(|error| io_error(&error, "find the folder for"))?
        .join(file_name);
    // What a write lands on after following a symlink entry.
    let target = match fs::canonicalize(output) {
        Ok(target) => {
            let meta = fs::metadata(&target).map_err(|error| io_error(&error, "inspect"))?;
            if !meta.is_file() {
                return Err(invalid("the export path is not a regular file"));
            }
            target
        }
        Err(error) if error.kind() == ErrorKind::NotFound => entry.clone(),
        Err(error) => return Err(io_error(&error, "resolve")),
    };
    for root in roots {
        let root = match fs::canonicalize(root) {
            Ok(root) => root,
            // Nothing there yet: nothing to protect.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(io_error(&error, "check the folder for")),
        };
        if entry.starts_with(&root) || target.starts_with(&root) {
            return Err(invalid(
                "choose a folder outside CrossHook's own folders for exports",
            ));
        }
    }
    Ok(())
}

/// Opens an exported file read-only for the "Open folder" portal call:
/// `O_NOFOLLOW | O_NONBLOCK`, then the handle itself must be a regular file,
/// so a symlink or a FIFO swapped in after the export is refused and the open
/// never blocks.
///
/// # Errors
/// The open fails, or the handle is not a regular file.
pub fn open_exported_file(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK | nix::libc::O_CLOEXEC)
        .open(path)?;
    if file.metadata()?.file_type().is_file() {
        Ok(file)
    } else {
        Err(std::io::Error::other("not a regular file"))
    }
}

/// Writes `bytes` to `output` atomically.
pub(crate) fn write_export(output: &Path, bytes: &[u8]) -> Result<(), AppError> {
    write_atomic(output, bytes).map_err(|error| io_error(&error, "write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_inside_a_store_or_of_the_wrong_kind_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let profiles = config.join("profiles");
        fs::create_dir_all(&profiles).unwrap();
        fs::write(config.join("settings.toml"), "x").unwrap();
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        std::os::unix::fs::symlink(&config, out.join("alias")).unwrap();
        std::os::unix::fs::symlink(config.join("settings.toml"), out.join("link.toml")).unwrap();
        fs::create_dir(out.join("dir.toml")).unwrap();
        nix::unistd::mkfifo(&out.join("pipe.toml"), nix::sys::stat::Mode::S_IRWXU).unwrap();
        // A profile entry that links to an outside file.
        fs::write(out.join("outside.toml"), "kept").unwrap();
        std::os::unix::fs::symlink(out.join("outside.toml"), profiles.join("linked.toml")).unwrap();
        let roots = vec![profiles.clone(), config.clone(), dir.path().join("missing")];

        for target in [
            config.join("settings.toml"),
            profiles.join("planted.toml"),
            profiles.join("linked.toml"),
            out.join("alias/settings.toml"),
            out.join("link.toml"),
            out.join("dir.toml"),
            out.join("pipe.toml"),
            out.join("x.json"),
            PathBuf::from("relative.toml"),
        ] {
            let error = check_export_target(&roots, &target, "toml").unwrap_err();
            assert!(
                matches!(error.kind(), AppErrorKind::Validation { field: "path" }),
                "{}: {error:?}",
                target.display()
            );
            assert!(!error.message().contains('/'), "{}", error.message());
        }
        assert_eq!(
            check_export_target(&roots, &out.join("nope/x.toml"), "toml")
                .unwrap_err()
                .kind(),
            AppErrorKind::NotFound
        );
        check_export_target(&roots, &out.join("ok.TOML"), "toml").unwrap();
        assert!(open_exported_file(&out.join("pipe.toml")).is_err());
        assert!(open_exported_file(&out.join("link.toml")).is_err());
        fs::write(out.join("existing.toml"), "old").unwrap();
        check_export_target(&roots, &out.join("existing.toml"), "toml").unwrap();
    }
}
