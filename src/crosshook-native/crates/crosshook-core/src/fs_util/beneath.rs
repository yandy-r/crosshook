//! Open files beneath a held root directory handle.
//!
//! [`ensure_within_workspace`] is a point-in-time path check. [`PinnedRoot`]
//! keeps a descriptor of the root and opens each checked candidate relative to
//! it, so a directory swapped between the check and the open cannot move the
//! open outside the root:
//!
//! - `openat2(2)` with `RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS` (Linux 5.6+)
//!   lets the kernel refuse any resolution step that leaves the root.
//! - Where `openat2` is unavailable, the open falls back to a
//!   component-by-component `openat(O_NOFOLLOW)` walk from the held root. The
//!   walk follows no symlink at all, so it is stricter, never looser. `ENOSYS`
//!   (Linux < 5.6, or a seccomp filter such as Flatpak's for unknown
//!   syscalls) switches the process to the walk; `EPERM` (a seccomp filter
//!   that denies the call, or a real per-path denial) falls back for that call
//!   only.
//!
//! The root itself is trusted: it is canonicalized and opened by path once,
//! when it is pinned.
//!
//! [`PinnedRoot::open_file`] resolves its candidate with
//! [`ensure_within_workspace`] before opening the canonical, root-relative
//! path. [`PinnedRoot::open_file_no_symlinks`] opens a root-relative path
//! directly under the pinned handle and rejects symlinks during resolution.

use std::fs::File;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use nix::errno::Errno;
use nix::fcntl::{open, openat, openat2, OFlag, OpenHow, ResolveFlag};
use nix::sys::stat::Mode;

use super::pinned_entry::open_dir_at;
use super::{ensure_within_workspace, WorkspacePathError};

/// Flags of every file open: read-only, never a controlling terminal, and
/// non-blocking so a FIFO cannot stall the caller (regular-file reads ignore
/// `O_NONBLOCK`).
const FILE_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_CLOEXEC)
    .union(OFlag::O_NOCTTY)
    .union(OFlag::O_NONBLOCK);

const OPEN: &str = "open workspace file";

/// Set once `openat2` returned `ENOSYS` in this process.
static OPENAT2_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// How a relative path is opened beneath the held root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resolver {
    /// `openat2` with beneath resolution, falling back to [`Resolver::Walk`]
    /// when the syscall is unavailable.
    Openat2,
    /// Component-by-component `openat(O_NOFOLLOW)` from the root only (the
    /// fallback, forced so tests cover it on kernels with `openat2`).
    #[cfg(test)]
    Walk,
}

/// A file opened inside a [`PinnedRoot`].
#[derive(Debug)]
pub struct ContainedFile {
    /// Canonical path of the file at check time (for display and naming).
    pub path: PathBuf,
    /// The opened file. Callers check its type with `metadata()` (`fstat`),
    /// never with a second lookup of `path`.
    pub file: File,
}

/// A root directory held open for contained reads.
#[derive(Debug)]
pub struct PinnedRoot {
    fd: OwnedFd,
    supplied: PathBuf,
    canonical: PathBuf,
}

impl PinnedRoot {
    /// Opens `root` (a trusted root symlink resolves once, here) and holds it.
    ///
    /// # Errors
    /// [`WorkspacePathError::InvalidRoot`] when `root` is missing or not a
    /// directory; [`WorkspacePathError::Io`] for other failures.
    pub fn open(root: &Path) -> Result<Self, WorkspacePathError> {
        let canonical = std::fs::canonicalize(root).map_err(|source| match source.kind() {
            std::io::ErrorKind::NotFound => WorkspacePathError::InvalidRoot,
            _ => io_error(source),
        })?;
        let fd = open(
            &canonical,
            OFlag::O_PATH | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )
        .map_err(|errno| match errno {
            Errno::ENOENT | Errno::ENOTDIR | Errno::ELOOP => WorkspacePathError::InvalidRoot,
            other => io_error(other.into()),
        })?;
        Ok(Self {
            fd,
            supplied: root.to_path_buf(),
            canonical,
        })
    }

    /// Canonical path of the root when it was pinned.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.canonical
    }

    /// Checks `candidate` with [`ensure_within_workspace`] and opens it
    /// read-only beneath the held root.
    ///
    /// # Errors
    /// The check's errors; [`WorkspacePathError::OutsideWorkspace`] when the
    /// tree changed so that the open would leave the root;
    /// [`WorkspacePathError::NotFound`] when the file vanished.
    pub fn open_file(&self, candidate: &Path) -> Result<ContainedFile, WorkspacePathError> {
        self.open_file_with(candidate, Resolver::Openat2, |_| {})
    }

    /// Opens a root-relative file without traversing symlinks.
    ///
    /// Use this when inspecting a specific entry, so a dangling symlink
    /// returns a refusal instead of [`WorkspacePathError::NotFound`].
    pub(crate) fn open_file_no_symlinks(
        &self,
        relative: &Path,
    ) -> Result<File, WorkspacePathError> {
        open_beneath(
            &self.fd,
            relative,
            Resolver::Openat2,
            ResolveFlag::RESOLVE_NO_SYMLINKS,
        )
        .map(File::from)
        .map_err(map_errno)
    }

    /// [`Self::open_file`] with an explicit resolver and a hook that runs
    /// between the path check and the open (tests swap directories there).
    pub(crate) fn open_file_with(
        &self,
        candidate: &Path,
        resolver: Resolver,
        after_check: impl FnOnce(&Path),
    ) -> Result<ContainedFile, WorkspacePathError> {
        let resolved = ensure_within_workspace(&self.supplied, candidate)?;
        // A root replaced after pinning resolves elsewhere: fail closed.
        let relative = resolved
            .strip_prefix(&self.canonical)
            .map_err(|_| WorkspacePathError::OutsideWorkspace)?
            .to_path_buf();
        after_check(&resolved);
        let fd =
            open_beneath(&self.fd, &relative, resolver, ResolveFlag::empty()).map_err(map_errno)?;
        Ok(ContainedFile {
            path: resolved,
            file: File::from(fd),
        })
    }
}

/// The held root descriptor (`O_PATH`), e.g. for an inotify watch through
/// `/proc/self/fd/<fd>` that stays on the pinned directory.
impl AsFd for PinnedRoot {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

fn io_error(source: std::io::Error) -> WorkspacePathError {
    WorkspacePathError::Io {
        operation: OPEN,
        source,
    }
}

/// `ELOOP` (a link refused by the walk or `O_NOFOLLOW`) and `EXDEV` (a step
/// that left the root under `RESOLVE_BENEATH`) mean the tree no longer keeps
/// the candidate inside the root.
fn map_errno(errno: Errno) -> WorkspacePathError {
    match errno {
        Errno::ENOENT => WorkspacePathError::NotFound,
        Errno::ELOOP | Errno::EXDEV => WorkspacePathError::OutsideWorkspace,
        other => io_error(other.into()),
    }
}

/// Opens `relative` (normal components only; empty means the root itself)
/// beneath `root`.
fn open_beneath(
    root: &OwnedFd,
    relative: &Path,
    resolver: Resolver,
    extra_resolve: ResolveFlag,
) -> nix::Result<OwnedFd> {
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(Errno::EINVAL);
    }
    if relative.as_os_str().is_empty() {
        return openat(root, ".", FILE_FLAGS, Mode::empty());
    }
    if resolver == Resolver::Openat2 && !OPENAT2_UNAVAILABLE.load(Ordering::Relaxed) {
        let result = open_with_openat2(root, relative, extra_resolve);
        match result
            .as_ref()
            .err()
            .map_or(Fallback::None, |&errno| fallback_for(errno))
        {
            Fallback::None => return result,
            Fallback::Process => {
                OPENAT2_UNAVAILABLE.store(true, Ordering::Relaxed);
                tracing::debug!("openat2 unavailable; using the O_NOFOLLOW walk");
            }
            Fallback::ThisCall => tracing::debug!("openat2 denied; using the O_NOFOLLOW walk"),
        }
    }
    open_with_walk(root, relative)
}

/// What an `openat2` error means for the open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fallback {
    /// A real answer about the path: return it.
    None,
    /// `EPERM`: a seccomp filter denying the call, or a real per-path denial
    /// (an LSM or FUSE). Walk for this call only; never disable `openat2`.
    ThisCall,
    /// `ENOSYS`: no `openat2` in this process (Linux < 5.6, or a seccomp
    /// filter for unknown syscalls). Walk from now on.
    Process,
}

fn fallback_for(errno: Errno) -> Fallback {
    match errno {
        Errno::ENOSYS => Fallback::Process,
        Errno::EPERM => Fallback::ThisCall,
        _ => Fallback::None,
    }
}

fn open_with_openat2(
    root: &OwnedFd,
    relative: &Path,
    extra_resolve: ResolveFlag,
) -> nix::Result<OwnedFd> {
    let how = OpenHow::new()
        .flags(FILE_FLAGS)
        .resolve(ResolveFlag::RESOLVE_BENEATH | ResolveFlag::RESOLVE_NO_MAGICLINKS | extra_resolve);
    // EAGAIN: a concurrent rename raced a `..` step; retry a bounded number
    // of times, then report it.
    let mut attempts = 0;
    loop {
        match openat2(root, relative, how) {
            Err(Errno::EAGAIN) if attempts < 3 => attempts += 1,
            result => return result,
        }
    }
}

fn open_with_walk(root: &OwnedFd, relative: &Path) -> nix::Result<OwnedFd> {
    let mut parts: Vec<_> = relative.components().collect();
    let Some(Component::Normal(last)) = parts.pop() else {
        return Err(Errno::EINVAL);
    };
    let mut held: Option<OwnedFd> = None;
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(Errno::EINVAL);
        };
        let parent = held.as_ref().unwrap_or(root);
        held = Some(open_dir_at(parent, name, OFlag::O_PATH)?);
    }
    let parent = held.as_ref().unwrap_or(root);
    openat(parent, last, FILE_FLAGS | OFlag::O_NOFOLLOW, Mode::empty())
}

#[cfg(test)]
#[path = "beneath_tests.rs"]
mod tests;
