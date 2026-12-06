//! Pinned-root reads: both resolvers, symlink handling and ancestor swaps.

use super::{fallback_for, open_beneath, Fallback, PinnedRoot, Resolver};
use crate::fs_util::WorkspacePathError;
use nix::errno::Errno;
use nix::fcntl::ResolveFlag;
use std::fs;
use std::io::Read;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use tempfile::{tempdir, TempDir};

const RESOLVERS: [Resolver; 2] = [Resolver::Openat2, Resolver::Walk];

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    outside: PathBuf,
}

/// `root/a/b/target.json` (inside) and `outside/b/target.json` (outside).
fn fixture() -> Fixture {
    let temp = tempdir().unwrap();
    let root = temp.path().join("root");
    let outside = temp.path().join("outside");
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::create_dir_all(outside.join("b")).unwrap();
    fs::write(root.join("a/b/target.json"), "inside").unwrap();
    fs::write(outside.join("b/target.json"), "outside").unwrap();
    Fixture {
        _temp: temp,
        root,
        outside,
    }
}

fn read(mut file: fs::File) -> String {
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    text
}

fn openat2_available(pinned: &PinnedRoot) -> bool {
    pinned
        .open_file_with(Path::new("a/b/target.json"), Resolver::Openat2, |_| {})
        .is_ok()
}

fn is_outside(result: Result<super::ContainedFile, WorkspacePathError>) -> bool {
    matches!(result, Err(WorkspacePathError::OutsideWorkspace))
}

#[test]
fn reads_contained_file_with_each_resolver() {
    let fx = fixture();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    for resolver in RESOLVERS {
        if resolver == Resolver::Openat2 && !openat2_available(&pinned) {
            continue;
        }
        let opened = pinned
            .open_file_with(Path::new("a/b/target.json"), resolver, |_| {})
            .unwrap();
        assert_eq!(
            opened.path,
            fs::canonicalize(fx.root.join("a/b/target.json")).unwrap()
        );
        assert_eq!(read(opened.file), "inside");
    }
}

#[test]
fn accepts_absolute_candidate_under_supplied_root() {
    let fx = fixture();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    let opened = pinned.open_file(&fx.root.join("a/b/target.json")).unwrap();
    assert_eq!(read(opened.file), "inside");
}

#[test]
fn in_root_symlink_resolves_with_each_resolver() {
    let fx = fixture();
    symlink("a/b", fx.root.join("link")).unwrap();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    for resolver in RESOLVERS {
        if resolver == Resolver::Openat2 && !openat2_available(&pinned) {
            continue;
        }
        let opened = pinned
            .open_file_with(Path::new("link/target.json"), resolver, |_| {})
            .unwrap();
        assert_eq!(read(opened.file), "inside");
    }
}

#[test]
fn rejects_outward_symlink() {
    let fx = fixture();
    symlink(&fx.outside, fx.root.join("escape")).unwrap();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    assert!(is_outside(
        pinned.open_file(Path::new("escape/b/target.json"))
    ));
}

#[test]
fn strict_open_distinguishes_dangling_symlinks_from_missing_entries() {
    let fx = fixture();
    symlink("missing.json", fx.root.join("a/b/link.json")).unwrap();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    for resolver in RESOLVERS {
        let open = |path: &str| {
            open_beneath(
                &pinned.fd,
                Path::new(path),
                resolver,
                ResolveFlag::RESOLVE_NO_SYMLINKS,
            )
        };
        assert_eq!(open("a/b/missing.json").unwrap_err(), Errno::ENOENT);
        assert_eq!(open("a/b/link.json").unwrap_err(), Errno::ELOOP);
    }
}

#[test]
fn rejects_parent_traversal_and_missing_files() {
    let fx = fixture();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    assert!(matches!(
        pinned.open_file(Path::new("a/../a/b/target.json")),
        Err(WorkspacePathError::Traversal)
    ));
    assert!(matches!(
        pinned.open_file(Path::new("a/b/missing.json")),
        Err(WorkspacePathError::NotFound)
    ));
}

#[test]
fn missing_root_is_invalid() {
    let temp = tempdir().unwrap();
    assert!(matches!(
        PinnedRoot::open(&temp.path().join("absent")),
        Err(WorkspacePathError::InvalidRoot)
    ));
}

/// Regression: an ancestor directory is swapped for a symlink to an outside
/// tree after the path check passed and before the open. The read must not
/// leave the pinned root, whichever resolver runs.
#[test]
fn ancestor_swap_after_check_cannot_escape_root() {
    for resolver in RESOLVERS {
        let fx = fixture();
        let pinned = PinnedRoot::open(&fx.root).unwrap();
        if resolver == Resolver::Openat2 && !openat2_available(&pinned) {
            continue;
        }
        let root = fx.root.clone();
        let outside = fx.outside.clone();
        let result = pinned.open_file_with(Path::new("a/b/target.json"), resolver, move |_| {
            fs::rename(root.join("a"), root.join("a-old")).unwrap();
            symlink(&outside, root.join("a")).unwrap();
        });
        match result {
            Ok(opened) => panic!(
                "{resolver:?} read through a swapped ancestor: {:?}",
                read(opened.file)
            ),
            Err(error) => assert!(
                matches!(error, WorkspacePathError::OutsideWorkspace),
                "{resolver:?} returned {error:?}"
            ),
        }
    }
}

/// Regression: a relative in-root ancestor link swapped to climb out with
/// `..` is refused by both resolvers.
#[test]
fn relative_climbing_ancestor_swap_cannot_escape_root() {
    for resolver in RESOLVERS {
        let fx = fixture();
        let pinned = PinnedRoot::open(&fx.root).unwrap();
        if resolver == Resolver::Openat2 && !openat2_available(&pinned) {
            continue;
        }
        let root = fx.root.clone();
        let result = pinned.open_file_with(Path::new("a/b/target.json"), resolver, move |_| {
            fs::rename(root.join("a"), root.join("a-old")).unwrap();
            symlink("../outside", root.join("a")).unwrap();
        });
        assert!(
            is_outside(result),
            "{resolver:?} must refuse a climbing ancestor link"
        );
    }
}

/// The pinned root keeps naming the directory that was opened even when its
/// path is later replaced by a link to somewhere else.
#[test]
fn root_swap_after_pin_fails_closed() {
    let fx = fixture();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    fs::rename(&fx.root, fx.root.with_file_name("root-old")).unwrap();
    symlink(&fx.outside, &fx.root).unwrap();
    fs::create_dir_all(fx.outside.join("a/b")).unwrap();
    fs::write(fx.outside.join("a/b/target.json"), "outside").unwrap();
    match pinned.open_file(Path::new("a/b/target.json")) {
        Ok(opened) => assert_eq!(read(opened.file), "inside"),
        Err(error) => assert!(matches!(error, WorkspacePathError::OutsideWorkspace)),
    }
}

#[test]
fn fifo_opens_without_blocking() {
    let fx = fixture();
    nix::unistd::mkfifo(
        &fx.root.join("a/pipe.json"),
        nix::sys::stat::Mode::S_IRUSR | nix::sys::stat::Mode::S_IWUSR,
    )
    .unwrap();
    let pinned = PinnedRoot::open(&fx.root).unwrap();
    for resolver in RESOLVERS {
        if resolver == Resolver::Openat2 && !openat2_available(&pinned) {
            continue;
        }
        let opened = pinned
            .open_file_with(Path::new("a/pipe.json"), resolver, |_| {})
            .unwrap();
        assert!(!opened.file.metadata().unwrap().is_file());
    }
}

#[test]
fn only_missing_or_denied_openat2_falls_back_to_the_walk() {
    assert_eq!(fallback_for(Errno::ENOSYS), Fallback::Process);
    assert_eq!(fallback_for(Errno::EPERM), Fallback::ThisCall);
    for errno in [
        Errno::EXDEV,
        Errno::ELOOP,
        Errno::ENOENT,
        Errno::EACCES,
        Errno::EAGAIN,
    ] {
        assert_eq!(
            fallback_for(errno),
            Fallback::None,
            "{errno} must not fall back"
        );
    }
}
