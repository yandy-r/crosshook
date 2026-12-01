//! Lexical cleanup and classification of absolute POSIX paths, shared by the
//! picked-path resolver ([`super::picked_path`]) and the persisted-path
//! repair ([`super::detect::normalize_flatpak_host_path`]).
//!
//! Both classify Flatpak `/run/host` and document-portal paths on the cleaned
//! components (empty and `.` components dropped), so every spelling of such a
//! path is classified like its canonical form. `..` is kept: lexical `..`
//! resolution disagrees with the kernel whenever an earlier component is a
//! symlink, so each caller decides what a path with `..` means.

use super::document_portal_path::is_document_portal_path;

/// An absolute POSIX path after lexical cleanup: empty and `.` components
/// dropped, `..` kept.
pub(crate) struct CleanedPath<'a> {
    components: Vec<&'a str>,
}

impl<'a> CleanedPath<'a> {
    pub(crate) fn new(path: &'a str) -> Self {
        Self {
            components: path
                .split('/')
                .filter(|component| !matches!(*component, "" | "."))
                .collect(),
        }
    }

    /// The cleaned path itself, `..` components included.
    pub(crate) fn path(&self) -> String {
        join_absolute(&self.components)
    }

    pub(crate) fn has_parent_component(&self) -> bool {
        self.components.contains(&"..")
    }

    /// `true` when the path starts with `/run/host` (or its `/var/run/host`
    /// alias).
    pub(crate) fn has_host_root_prefix(&self) -> bool {
        self.host_components().len() != self.components.len()
    }

    /// The components after every leading `/run/host` (or its `/var/run/host`
    /// alias), so the result never starts with one.
    fn host_components(&self) -> &[&'a str] {
        let mut rest = self.components.as_slice();
        loop {
            match rest {
                ["run", "host", tail @ ..] | ["var", "run", "host", tail @ ..] => rest = tail,
                _ => return rest,
            }
        }
    }

    /// The cleaned path with every leading `/run/host` stripped.
    pub(crate) fn host_path(&self) -> String {
        join_absolute(self.host_components())
    }

    /// The canonical document-portal path this path names after `/run/host`
    /// stripping, with a leading `/var/run` read as `/run`, or `None` outside
    /// both portal mounts.
    pub(crate) fn document_portal_path(&self) -> Option<String> {
        let path = match self.host_components() {
            ["var", "run", rest @ ..] => format!("/run{}", join_absolute(rest)),
            components => join_absolute(components),
        };
        is_document_portal_path(&path).then_some(path)
    }
}

/// `true` when `host_path`, a value the document portal gave as a host path
/// (xattr or `GetHostPaths`), can be trusted as one: absolute, NUL-free, with
/// no `..` component, and not itself a document-portal location in any
/// spelling.
pub(crate) fn is_trusted_portal_host_path(host_path: &str) -> bool {
    if !host_path.starts_with('/') || host_path.contains('\0') {
        return false;
    }
    let cleaned = CleanedPath::new(host_path);
    !cleaned.has_parent_component() && cleaned.document_portal_path().is_none()
}

fn join_absolute(components: &[&str]) -> String {
    format!("/{}", components.join("/"))
}
