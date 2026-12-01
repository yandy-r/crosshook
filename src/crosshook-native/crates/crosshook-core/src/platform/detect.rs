use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::cleaned_path::{is_trusted_portal_host_path, CleanedPath};
use super::document_portal_path::{document_portal_tail, parse_document_portal_tail};
use super::portal_xattr::{decode_portal_host_path, read_document_portal_host_path_xattr_bounded};

const FLATPAK_ID_ENV: &str = "FLATPAK_ID";
const FLATPAK_INFO_PATH: &str = "/.flatpak-info";

/// Returns `true` when running inside a Flatpak sandbox.
///
/// Detection uses the two signals documented by the Flatpak runtime:
/// the `FLATPAK_ID` environment variable (set automatically by `flatpak run`)
/// and the presence of `/.flatpak-info` (always mounted inside the sandbox).
pub fn is_flatpak() -> bool {
    is_flatpak_with(FLATPAK_ID_ENV, Path::new(FLATPAK_INFO_PATH))
}

/// Normalizes a Flatpak host-mount path like `/run/host/usr/bin/foo` back to
/// the corresponding host path (`/usr/bin/foo`).
///
/// This repair is applied unconditionally so paths persisted by the Flatpak
/// build continue to work when reused later by host/dev tooling.
/// Non-Unix paths (for example `C:\Games\foo.exe`) and relative paths are
/// returned unchanged aside from trimming outer whitespace.
///
/// Absolute paths are classified on their lexically cleaned form (repeated
/// separators and `.` components dropped), so every
/// spelling of a `/run/host` or document-portal path is handled like its
/// canonical form:
///
/// - A path with a `..` component is returned trimmed, never rewritten:
///   stripping `/run/host` before a `..` would change what it names, and
///   lexical `..` resolution cannot account for symlinks.
/// - A document-portal path (after `/run/host` stripping, with a leading
///   `/var/run` read as `/run`) resolves through the
///   `user.document-portal.host-path` xattr of its canonical form, with the
///   nested-entry safeguard for directory exports. The read is bounded (1 s
///   timeout, skipped while earlier reads are stalled or too many are
///   running, a `PATH_MAX`-sized
///   value) and the value is decoded strictly (one trailing NUL stripped,
///   nothing trimmed). A value that times out, is too large, is not UTF-8,
///   or is not an absolute, NUL-free, `..`-free, non-portal path counts as
///   unreadable. A hung portal therefore delays a caller by
///   at most the timeout, and once two reads are stalled later reads are
///   skipped at once until one returns. The call still blocks its thread for
///   up to the timeout, so async code should call it off the runtime's
///   worker threads (for example with `spawn_blocking`).
/// - Otherwise every leading `/run/host` (or `/var/run/host`) is stripped and
///   the cleaned remainder returned (`/run/host` alone is `/`; a trailing `/`
///   is dropped). Stripping repeats, like the picked-path resolver, so this
///   result never starts with `/run/host`.
/// - Any other path is returned trimmed, so paths outside the Flatpak mounts
///   are never rewritten.
///
/// # vs `resolve_picked_host_path_default`
///
/// This function is a best-effort, infallible repair for paths that were
/// already persisted: a document-portal path whose xattr cannot be read or
/// is not a trusted host path is handled like any other path (returned
/// trimmed, or cleaned with its leading `/run/host` stripped). Fresh picks
/// from a file dialog go through
/// [`resolve_picked_host_path_default`](super::resolve_picked_host_path_default)
/// instead, which also asks the document portal over D-Bus and returns an
/// error rather than handing a sandbox-only path to the host.
pub fn normalize_flatpak_host_path(path: &str) -> String {
    normalize_flatpak_host_path_with(path, &read_document_portal_host_path_xattr_bounded)
}

/// [`normalize_flatpak_host_path`] with the xattr read injected. `read_xattr`
/// is called only with a canonical document-portal path and returns the raw
/// xattr value, or `None` when it cannot be read.
pub(crate) fn normalize_flatpak_host_path_with(
    path: &str,
    read_xattr: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> String {
    let trimmed = path.trim();
    if !trimmed.starts_with('/') {
        return trimmed.to_string();
    }

    let cleaned = CleanedPath::new(trimmed);
    if cleaned.has_parent_component() {
        return trimmed.to_string();
    }
    if let Some(host_path) = cleaned
        .document_portal_path()
        .and_then(|portal_path| document_portal_host_path(&portal_path, read_xattr))
    {
        return host_path;
    }
    if cleaned.has_host_root_prefix() {
        return cleaned.host_path();
    }
    trimmed.to_string()
}

/// Xattr-based host path of the canonical document-portal `path`, with the
/// nested-entry safeguard of [`nested_document_portal_host_path`] applied to
/// well-formed portal paths. A value that does not decode strictly (see
/// [`decode_portal_host_path`]) or cannot be trusted as a host path (see
/// [`is_trusted_portal_host_path`]) counts as unreadable.
fn document_portal_host_path(
    path: &str,
    read_xattr: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Option<String> {
    let tail = document_portal_tail(path)?;
    let raw = read_xattr(path)?;
    let host_path =
        decode_portal_host_path(&raw).filter(|value| is_trusted_portal_host_path(value))?;
    match parse_document_portal_tail(tail) {
        Some(parsed) => Some(
            nested_document_portal_host_path(Path::new(host_path), &parsed.rest)
                .to_string_lossy()
                .into_owned(),
        ),
        None => Some(host_path.to_string()),
    }
}

/// Host path of a document-portal file from its xattr value `host_path` and
/// the components `rest` below the exported entry.
///
/// xdg-desktop-portal 1.19.0–1.19.2 answer the xattr of every inode inside a
/// directory export with the host path of the exported entry itself, not of
/// the inode. So when `rest` is non-empty and `host_path` does not already
/// end with the `rest` components, `rest` is appended. A correct xattr always
/// ends with `rest`, so it is returned unchanged. (The rule cannot tell an
/// entry path that happens to end with `rest` from a correct value; such a
/// value is taken as correct.)
pub(crate) fn nested_document_portal_host_path<'a>(
    host_path: &'a Path,
    rest: &[&str],
) -> Cow<'a, Path> {
    let rest: PathBuf = rest.iter().collect();
    if host_path.ends_with(&rest) {
        Cow::Borrowed(host_path)
    } else {
        Cow::Owned(host_path.join(rest))
    }
}

pub(crate) fn is_flatpak_with(env_key: &str, info_path: &Path) -> bool {
    std::env::var_os(env_key).is_some() || info_path.exists()
}
