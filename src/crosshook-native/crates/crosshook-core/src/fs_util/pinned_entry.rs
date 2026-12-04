//! Resolve and remove entries relative to verified directory descriptors.

use std::ffi::OsString;
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Component, Path, PathBuf};

use nix::dir::Dir;
use nix::errno::Errno;
use nix::fcntl::{open, openat, AtFlags, OFlag};
use nix::sys::stat::{fstat, fstatat, FileStat, Mode, SFlag};
use nix::unistd::{unlinkat, UnlinkatFlags};
use nix::{NixPath, Result};

pub(crate) const DIR_FLAGS: OFlag = OFlag::O_CLOEXEC.union(OFlag::O_DIRECTORY);

pub(crate) fn open_dir_at<P: NixPath + ?Sized>(
    parent: impl AsFd,
    name: &P,
    access: OFlag,
) -> Result<OwnedFd> {
    let stat = stat_at(&parent, name)?;
    if kind(&stat) == SFlag::S_IFLNK {
        return Err(Errno::ELOOP);
    }
    open_verified_dir(parent, name, &stat, access)
}

fn stat_at<P: NixPath + ?Sized>(parent: impl AsFd, name: &P) -> Result<FileStat> {
    fstatat(parent, name, AtFlags::AT_SYMLINK_NOFOLLOW)
}

fn kind(stat: &FileStat) -> SFlag {
    SFlag::from_bits_truncate(stat.st_mode) & SFlag::S_IFMT
}

fn io_errno(error: std::io::Error) -> Errno {
    Errno::try_from(error).unwrap_or(Errno::EIO)
}

fn verify_identity(actual: &FileStat, expected: &FileStat) -> Result<()> {
    if actual.st_dev != expected.st_dev || actual.st_ino != expected.st_ino {
        return Err(Errno::ESTALE);
    }
    Ok(())
}

fn verify_name<P: NixPath + ?Sized>(
    parent: impl AsFd,
    name: &P,
    expected: &FileStat,
) -> Result<()> {
    let current = stat_at(parent, name).map_err(|error| match error {
        Errno::ENOENT => Errno::ESTALE,
        _ => error,
    })?;
    verify_identity(&current, expected)
}

fn open_verified_dir<P: NixPath + ?Sized>(
    parent: impl AsFd,
    name: &P,
    expected: &FileStat,
    access: OFlag,
) -> Result<OwnedFd> {
    let fd = openat(
        parent,
        name,
        DIR_FLAGS | OFlag::O_NOFOLLOW | access,
        Mode::empty(),
    )?;
    verify_identity(&fstat(&fd)?, expected)?;
    Ok(fd)
}

struct Directory {
    name: OsString,
    fd: OwnedFd,
}

/// Keeps each ancestor and the final entry alive until verification and removal.
pub(crate) struct PinnedEntry {
    path: PathBuf,
    root: OwnedFd,
    ancestors: Vec<Directory>,
    name: OsString,
    entry: OwnedFd,
}

pub(crate) fn absolute_cleanup_path(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).map_err(io_errno)?;
    if absolute
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(Errno::EINVAL);
    }
    Ok(absolute.components().collect())
}

impl PinnedEntry {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let path = absolute_cleanup_path(path)?;
        let name = path.file_name().ok_or(Errno::EINVAL)?.to_owned();
        let root = open("/", DIR_FLAGS | OFlag::O_PATH, Mode::empty())?;
        let mut ancestors = Vec::<Directory>::new();
        for part in path.parent().ok_or(Errno::EINVAL)?.components() {
            if let Component::Normal(name) = part {
                let parent = ancestors.last().map_or(&root, |dir| &dir.fd);
                let fd = open_dir_at(parent, name, OFlag::O_PATH)?;
                ancestors.push(Directory {
                    name: name.to_owned(),
                    fd,
                });
            }
        }
        let parent = ancestors.last().map_or(&root, |dir| &dir.fd);
        let stat = stat_at(parent, name.as_os_str())?;
        // O_PATH pins every entry type, including a link itself.
        let entry = openat(
            parent,
            name.as_os_str(),
            OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?;
        verify_identity(&fstat(&entry)?, &stat)?;
        Ok(Self {
            path,
            root,
            ancestors,
            name,
            entry,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn file_type(&self) -> Result<SFlag> {
        Ok(kind(&fstat(&self.entry)?))
    }

    pub(crate) fn require_subdirectories(
        &self,
        names: &[&str],
    ) -> std::result::Result<(), (usize, Errno)> {
        let mut parent = None;
        for (index, name) in names.iter().enumerate() {
            parent = Some(
                open_dir_at(parent.as_ref().unwrap_or(&self.entry), *name, OFlag::O_PATH)
                    .map_err(|error| (index, error))?,
            );
        }
        Ok(())
    }

    fn verified_parent(&self) -> Result<&OwnedFd> {
        let mut parent = &self.root;
        for dir in &self.ancestors {
            verify_name(parent, dir.name.as_os_str(), &fstat(&dir.fd)?)?;
            parent = &dir.fd;
        }
        Ok(parent)
    }

    pub(crate) fn remove(self) -> Result<u64> {
        self.remove_inner(
            #[cfg(test)]
            || {},
        )
    }

    fn remove_inner(self, #[cfg(test)] before_delete: impl FnOnce()) -> Result<u64> {
        #[cfg(test)]
        before_delete();
        let parent = self.verified_parent()?;
        let name = self.name.as_os_str();
        let expected = fstat(&self.entry)?;
        verify_name(parent, name, &expected)?;
        remove_entry_at(parent, name, &expected)
    }
}

/// Removes an entry, recursively for directories, with no symlink traversal.
/// The caller supplies the policy for which entries may be removed.
pub fn remove_entry_no_follow(path: &Path) -> std::io::Result<()> {
    // After pinning, a missing entry may be a child of a partially removed
    // tree. Report a failed removal so callers can retry the whole target.
    PinnedEntry::open(path)?
        .remove()
        .map_err(|error| match error {
            Errno::ENOENT => Errno::ESTALE,
            _ => error,
        })?;
    Ok(())
}

fn remove_entry_at<P: NixPath + ?Sized>(
    parent: impl AsFd,
    name: &P,
    stat: &FileStat,
) -> Result<u64> {
    let mut bytes = 0u64;
    let flags = match kind(stat) {
        SFlag::S_IFDIR => {
            let child = open_verified_dir(&parent, name, stat, OFlag::O_RDONLY)?;
            let mut entries = Dir::from_fd(child.try_clone().map_err(io_errno)?)?;
            for entry in entries.iter() {
                let entry = entry?;
                let name = entry.file_name();
                if matches!(name.to_bytes(), b"." | b"..") {
                    continue;
                }
                let stat = stat_at(&child, name)?;
                bytes = bytes.saturating_add(remove_entry_at(&child, name, &stat)?);
            }
            verify_name(&parent, name, stat)?;
            // Keep the descriptor alive through the final identity check and
            // unlink so its inode cannot be recycled.
            unlinkat(parent, name, UnlinkatFlags::RemoveDir)?;
            return Ok(bytes);
        }
        SFlag::S_IFREG => {
            bytes = u64::try_from(stat.st_size).unwrap_or_default();
            UnlinkatFlags::NoRemoveDir
        }
        _ => UnlinkatFlags::NoRemoveDir,
    };
    verify_name(&parent, name, stat)?;
    unlinkat(parent, name, flags)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn changed_directory_identity_refuses_removal() {
        let workspace = tempfile::tempdir().unwrap();
        let parent = workspace.path().join("parent");
        let original_target = parent.join("target");
        fs::create_dir_all(&original_target).unwrap();
        let pinned = PinnedEntry::open(&original_target).unwrap();

        let moved_parent = workspace.path().join("original");
        fs::rename(&parent, &moved_parent).unwrap();
        fs::create_dir_all(&original_target).unwrap();

        assert_eq!(pinned.remove(), Err(Errno::ESTALE));
        assert!(original_target.is_dir());
        assert!(moved_parent.join("target").is_dir());
    }

    #[test]
    fn pinned_cleanup_refuses_a_symlink_in_place_of_an_ancestor() {
        let workspace = tempfile::tempdir().unwrap();
        let parent = workspace.path().join("parent");
        let original_target = parent.join("target");
        fs::create_dir_all(&original_target).unwrap();
        let pinned = PinnedEntry::open(&original_target).unwrap();

        let moved_parent = workspace.path().join("original");
        let result = pinned.remove_inner(|| {
            fs::rename(&parent, &moved_parent).unwrap();
            symlink(workspace.path().join("absent"), &parent).unwrap();
        });

        assert_eq!(result, Err(Errno::ESTALE));
        assert!(fs::symlink_metadata(&parent).unwrap().is_symlink());
        assert!(moved_parent.join("target").is_dir());
    }
}
