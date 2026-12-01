//! Validates and publishes user-chosen TOML and community profile exports.
//! Exports must live outside CrossHook's stores. Existing entries must be
//! regular files. Publication uses a same-directory temporary file, with
//! no replacement unless the chooser authorized it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crosshook_core::fs_util::write_atomic_regular_file;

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
) -> Result<PathBuf, AppError> {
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
    let entry = fs::canonicalize(parent)
        .map_err(|error| io_error(&error, "find the folder for"))?
        .join(file_name);
    inspect_export_entry(&entry)?;
    for root in roots {
        let root = match fs::canonicalize(root) {
            Ok(root) => root,
            // Nothing there yet: nothing to protect.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(io_error(&error, "check the folder for")),
        };
        if entry.starts_with(&root) {
            return Err(invalid(
                "choose a folder outside CrossHook's own folders for exports",
            ));
        }
    }
    Ok(entry)
}

/// Checks the final component without following a link. Returns whether a
/// regular file already occupies the destination.
///
/// # Errors
/// Refuses symlinks and other non-regular entries and reports I/O failures
/// with path-free messages.
pub fn inspect_export_entry(path: &Path) -> Result<bool, AppError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(meta) if meta.is_symlink() => Err(invalid("the export path is a symbolic link")),
        Ok(_) => Err(invalid("the export path is not a regular file")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(&error, "inspect")),
    }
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
pub(crate) fn write_export(
    output: &Path,
    bytes: &[u8],
    replace_existing: bool,
) -> Result<(), AppError> {
    write_atomic_regular_file(output, bytes, replace_existing).map_err(|error| {
        if error.kind() == ErrorKind::AlreadyExists {
            AppError::new(
                AppErrorKind::Conflict,
                "a file already exists there. Choose the path again to confirm replacement",
            )
        } else {
            io_error(&error, "write")
        }
    })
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
