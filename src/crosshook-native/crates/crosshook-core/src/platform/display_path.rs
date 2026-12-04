//! Lexical formatting for user-facing paths.

use std::path::{Component, Path};

/// Shortens an absolute home path to `~/` for display, comparing whole path
/// components. Recognizes the Fedora `/var/home` alias and Flatpak host mounts.
/// Paths outside home (including document-portal paths) keep their spelling.
/// This performs no I/O and the result is only suitable for display.
#[must_use]
pub fn home_to_tilde(path: &str, home: &str) -> String {
    let suffix = home_comparison_path(Path::new(path)).and_then(|path| {
        let home = home_comparison_path(Path::new(home))?;
        path.strip_prefix(home).ok()
    });

    match suffix {
        Some(suffix) => format!("~/{}", suffix.display()),
        None => path.to_owned(),
    }
}

fn home_comparison_path(path: &Path) -> Option<&Path> {
    // Resolving a parent component lexically can disagree with the filesystem
    // when a preceding component is a symlink.
    if path.components().any(|part| part == Component::ParentDir) {
        return None;
    }

    let mut path = path.strip_prefix("/").ok()?;
    while let Ok(host_path) = path
        .strip_prefix("run/host")
        .or_else(|_| path.strip_prefix("var/run/host"))
    {
        path = host_path;
    }
    if path.starts_with("var/home") {
        path = path.strip_prefix("var").ok()?;
    }
    Some(path)
}
