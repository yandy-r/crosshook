//! Small private state files in the per-user runtime directory.
//!
//! The native UI's renderer crash marker (M5-03) lives here: in
//! `$XDG_RUNTIME_DIR/app/<app id>/crosshook/` under Flatpak, otherwise in
//! `$XDG_RUNTIME_DIR/crosshook/`. Unlike the log directory there is no
//! `$XDG_STATE_HOME` fallback: these files must disappear at logout, so a
//! crash loop never outlives the login session.
//!
//! Files are opened relative to the verified [`PrivateDir`] handle with
//! `O_NOFOLLOW`, and must be regular files owned by the current user.

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;

use nix::errno::Errno;
use nix::fcntl::{openat, OFlag};
use nix::sys::stat::Mode;
use nix::unistd::{geteuid, unlinkat, UnlinkatFlags};

use super::location::{CandidateRoot, LogDirCandidate, RuntimeDirInputs};
use super::{open_private_dir, PrivateDir, RuntimeDirError, FLATPAK_APP_ID, NATIVE_SUBDIR};

/// Permission bits of a state file (owner read/write only).
const STATE_FILE_MODE: u32 = 0o600;

/// Opens (creating its last component) the private runtime state directory.
///
/// [`RuntimeDirError::NoUsableDir`] when `$XDG_RUNTIME_DIR` is unset, not
/// absolute, or not a private directory of the current user.
pub fn runtime_state_dir() -> Result<PrivateDir, RuntimeDirError> {
    let candidate =
        state_dir_candidate(&RuntimeDirInputs::detect()).ok_or(RuntimeDirError::NoUsableDir)?;
    open_private_dir(&candidate)
}

/// The state directory for `inputs`, or `None` without a runtime directory.
pub(crate) fn state_dir_candidate(inputs: &RuntimeDirInputs) -> Option<LogDirCandidate> {
    let runtime = inputs
        .runtime_dir
        .as_ref()
        .filter(|path| path.is_absolute())?;
    let root = if inputs.flatpak {
        runtime.join("app").join(FLATPAK_APP_ID)
    } else {
        runtime.clone()
    };
    Some(LogDirCandidate {
        root,
        relative: vec![NATIVE_SUBDIR],
        kind: CandidateRoot::Runtime,
    })
}

/// Creates or replaces `name` in `dir` with `contents`.
pub fn write_state_file(
    dir: &PrivateDir,
    name: &str,
    contents: &str,
) -> Result<(), RuntimeDirError> {
    let fd = open_state(dir, name, OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_TRUNC)?;
    let mut file = checked(fd)?;
    file.write_all(contents.as_bytes())?;
    Ok(())
}

/// Reads at most `max` bytes of `name` (lossy UTF-8); `None` when it does
/// not exist.
pub fn read_state_file(
    dir: &PrivateDir,
    name: &str,
    max: u64,
) -> Result<Option<String>, RuntimeDirError> {
    let fd = match open_state(dir, name, OFlag::O_RDONLY) {
        Ok(fd) => fd,
        Err(RuntimeDirError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None)
        }
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    checked(fd)?.take(max).read_to_end(&mut bytes)?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// Removes `name` from `dir`; `Ok(false)` when it did not exist.
pub fn remove_state_file(dir: &PrivateDir, name: &str) -> Result<bool, RuntimeDirError> {
    check_name(name)?;
    match unlinkat(dir, name, UnlinkatFlags::NoRemoveDir) {
        Ok(()) => Ok(true),
        Err(Errno::ENOENT) => Ok(false),
        Err(errno) => Err(std::io::Error::from_raw_os_error(errno as i32).into()),
    }
}

fn open_state(dir: &PrivateDir, name: &str, flags: OFlag) -> Result<OwnedFd, RuntimeDirError> {
    check_name(name)?;
    openat(
        dir,
        name,
        flags | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC,
        Mode::from_bits_truncate(STATE_FILE_MODE),
    )
    .map_err(|errno| match errno {
        Errno::ELOOP => RuntimeDirError::UnsafeFile,
        other => std::io::Error::from_raw_os_error(other as i32).into(),
    })
}

/// A plain file name directly inside the directory.
fn check_name(name: &str) -> Result<(), RuntimeDirError> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\0']) {
        Err(RuntimeDirError::UnsafeFile)
    } else {
        Ok(())
    }
}

fn checked(fd: OwnedFd) -> Result<File, RuntimeDirError> {
    let file = File::from(fd);
    let metadata = file.metadata()?;
    if metadata.is_file() && metadata.uid() == geteuid().as_raw() {
        Ok(file)
    } else {
        Err(RuntimeDirError::UnsafeFile)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::PathBuf;

    use super::*;

    fn private_dir() -> (tempfile::TempDir, PrivateDir) {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))
            .expect("chmod");
        let candidate = LogDirCandidate {
            root: root.path().to_path_buf(),
            relative: vec![NATIVE_SUBDIR],
            kind: CandidateRoot::Runtime,
        };
        let dir = open_private_dir(&candidate).expect("private dir");
        (root, dir)
    }

    #[test]
    fn candidate_follows_the_flatpak_and_native_layouts() {
        let inputs = |flatpak| RuntimeDirInputs {
            runtime_dir: Some(PathBuf::from("/run/user/1000")),
            state_dir: Some(PathBuf::from("/home/u/.local/state")),
            flatpak,
        };
        assert_eq!(
            state_dir_candidate(&inputs(false)).unwrap().path(),
            PathBuf::from("/run/user/1000/crosshook")
        );
        assert_eq!(
            state_dir_candidate(&inputs(true)).unwrap().path(),
            PathBuf::from(format!("/run/user/1000/app/{FLATPAK_APP_ID}/crosshook"))
        );
        let no_runtime = RuntimeDirInputs {
            runtime_dir: None,
            ..inputs(false)
        };
        assert!(state_dir_candidate(&no_runtime).is_none());
        let relative = RuntimeDirInputs {
            runtime_dir: Some(PathBuf::from("run/user")),
            ..inputs(false)
        };
        assert!(state_dir_candidate(&relative).is_none());
    }

    #[test]
    fn write_read_replace_and_remove() {
        let (_root, dir) = private_dir();
        assert_eq!(read_state_file(&dir, "marker", 64).unwrap(), None);
        write_state_file(&dir, "marker", "renderer=gl\n").unwrap();
        write_state_file(&dir, "marker", "x").unwrap();
        assert_eq!(
            read_state_file(&dir, "marker", 64).unwrap().as_deref(),
            Some("x")
        );
        let mode = std::fs::metadata(dir.path().join("marker"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(remove_state_file(&dir, "marker").unwrap());
        assert!(!remove_state_file(&dir, "marker").unwrap());
    }

    #[test]
    fn reads_are_bounded() {
        let (_root, dir) = private_dir();
        write_state_file(&dir, "big", &"a".repeat(1000)).unwrap();
        assert_eq!(read_state_file(&dir, "big", 10).unwrap().unwrap().len(), 10);
    }

    #[test]
    fn symlinks_and_odd_names_are_refused() {
        let (root, dir) = private_dir();
        let target = root.path().join("target");
        std::fs::write(&target, "secret").unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join("link")).unwrap();
        assert!(matches!(
            read_state_file(&dir, "link", 64),
            Err(RuntimeDirError::UnsafeFile)
        ));
        assert!(matches!(
            write_state_file(&dir, "link", "x"),
            Err(RuntimeDirError::UnsafeFile)
        ));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "secret");
        for name in ["", ".hidden", "a/b", "nul\0"] {
            assert!(matches!(
                write_state_file(&dir, name, "x"),
                Err(RuntimeDirError::UnsafeFile)
            ));
        }
    }
}
