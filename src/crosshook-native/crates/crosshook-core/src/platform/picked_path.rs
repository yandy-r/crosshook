//! Strict resolution of paths returned by a native file or folder picker.
//!
//! Under Flatpak, a pick can come back as a sandbox-only path: a `/run/host`
//! mount or a document-portal FUSE path (`/run/user/<uid>/doc/<id>/<entry>` or
//! `/run/flatpak/doc/<id>/<entry>`). Host-executed processes cannot open
//! those, so a pick meant for host use is resolved to the real host path or
//! rejected with a [`HostPathError`]. A pick meant for sandbox use keeps its
//! document-portal path, which is the one the sandbox can read.
//!
//! Every rule is applied to the lexically cleaned path (duplicate separators
//! and `.` components removed), so a non-canonical spelling of a portal or
//! `/run/host` path is classified like its canonical form. A host pick with a
//! `..` component is rejected rather than resolved lexically: lexical `..`
//! resolution disagrees with the kernel whenever an earlier component is a
//! symlink, so it cannot prove where the path points. `/var/run` is treated as
//! the `/run` alias that both the sandbox and systemd hosts provide. Other
//! symlinks are not followed; a pick is a host path, which the sandbox cannot
//! canonicalize.
//!
//! Compare [`normalize_flatpak_host_path`], the best-effort, infallible repair
//! applied to already-persisted paths.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use super::detect::normalize_flatpak_host_path;
use super::detect::{
    document_portal_tail, is_document_portal_path, nested_document_portal_host_path,
    parse_document_portal_tail, read_document_portal_host_path_xattr_bytes, DocumentPortalPath,
};
use super::portals::documents::{DocumentsPortal, ZbusDocumentsPortal};

/// Upper bound for reading the document-portal xattr, which goes through the
/// portal's FUSE daemon and can stall when that daemon hangs.
const XATTR_READ_TIMEOUT: Duration = Duration::from_secs(1);

/// Maximum number of xattr reads that may be outstanding at once. A read that
/// times out keeps its blocking thread until `getxattr(2)` returns, so a hung
/// portal could otherwise fill the shared blocking pool with repeated picks.
const MAX_IN_FLIGHT_XATTR_READS: usize = 2;

static XATTR_READ_PERMITS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(MAX_IN_FLIGHT_XATTR_READS);

/// What a picked path will be used for. Sent by the frontend as `pathUse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickedPathUse {
    /// Consumed by a host-executed process or the host desktop; resolved with
    /// [`resolve_picked_host_path_default`].
    Host,
    /// Read or written by CrossHook itself inside the sandbox; resolved with
    /// [`resolve_picked_sandbox_path`].
    Sandbox,
}

/// Why a picked path could not be turned into a host path.
///
/// Variants carry only the file name (last path component), never the full
/// sandbox path, so messages stay readable and do not leak portal internals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostPathError {
    /// The picked path is empty or whitespace only.
    Empty,
    /// A document-portal path that neither the xattr nor the portal mapped to
    /// a host path, or one that is malformed (no document id, no entry, or
    /// `..` components).
    UnresolvedDocumentPortalPath {
        /// Last component of the picked path.
        file_name: String,
    },
    /// The document portal's `GetHostPaths` call failed or timed out.
    DocumentPortalUnavailable {
        /// Last component of the picked path.
        file_name: String,
    },
    /// An absolute path with a `..` component outside a document-portal
    /// mount. It is rejected because it cannot be resolved lexically.
    ParentDirectoryComponent {
        /// Last component of the picked path.
        file_name: String,
    },
    /// The picked path contains a NUL character.
    ContainsNul,
    /// The document portal answered with a host path that is not absolute,
    /// contains NUL bytes, is not UTF-8, contains `..`, or still names a
    /// document-portal location.
    InvalidPortalReply {
        /// Last component of the picked path.
        file_name: String,
    },
}

impl fmt::Display for HostPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the selected path is empty"),
            Self::ContainsNul => f.write_str("the selected path contains a NUL character"),
            Self::UnresolvedDocumentPortalPath { file_name } => write!(
                f,
                "CrossHook could not find the real location of \"{file_name}\". Grant CrossHook \
                 access to its folder (for example with Flatseal, or `flatpak override --user \
                 --filesystem=<folder> dev.crosshook.CrossHook`) and pick it again."
            ),
            Self::DocumentPortalUnavailable { file_name } => write!(
                f,
                "CrossHook could not find the real location of \"{file_name}\" because the \
                 desktop document portal did not answer (it needs xdg-desktop-portal 1.19 or \
                 newer). Update xdg-desktop-portal, or grant CrossHook access to the file's \
                 folder (for example with Flatseal) and pick it again."
            ),
            Self::ParentDirectoryComponent { file_name } => write!(
                f,
                "CrossHook cannot use the location of \"{file_name}\" because it contains \"..\". \
                 Pick it again, or enter its full path without \"..\"."
            ),
            Self::InvalidPortalReply { file_name } => write!(
                f,
                "the desktop document portal returned an invalid location for \"{file_name}\""
            ),
        }
    }
}

impl std::error::Error for HostPathError {}

/// Reads the `user.document-portal.host-path` xattr of a document-portal file.
pub(crate) trait XattrReader: Send + Sync {
    /// Returns the raw xattr value stored on `path`, or `None` when it is
    /// absent or unreadable.
    fn document_portal_host_path(&self, path: &str) -> Option<Vec<u8>>;
}

/// Serves an xattr value read ahead of time on a blocking thread. Answers
/// only for the path it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrefetchedXattr {
    pub(crate) path: String,
    pub(crate) value: Option<Vec<u8>>,
}

impl PrefetchedXattr {
    /// Reads the xattr of `path` with `getxattr(2)` on a blocking thread,
    /// giving up after [`XATTR_READ_TIMEOUT`]. A timed-out read leaves its
    /// thread to finish in the background and yields `None`. At most
    /// [`MAX_IN_FLIGHT_XATTR_READS`] reads run at once; past that cap the read
    /// is skipped (yielding `None`, so resolution falls back to D-Bus).
    async fn read(path: &str) -> Self {
        let Ok(permit) = XATTR_READ_PERMITS.try_acquire() else {
            tracing::warn!(
                max_in_flight = MAX_IN_FLIGHT_XATTR_READS,
                "document-portal xattr reads still stalled; skipping xattr lookup"
            );
            return Self {
                path: path.to_string(),
                value: None,
            };
        };
        let owned = path.to_string();
        let read = tokio::task::spawn_blocking(move || {
            // Held until the syscall returns, even after the caller times out.
            let _permit = permit;
            read_document_portal_host_path_xattr_bytes(&owned)
        });
        let value = match tokio::time::timeout(XATTR_READ_TIMEOUT, read).await {
            Ok(Ok(value)) => value,
            Ok(Err(error)) => {
                tracing::debug!(%error, "document-portal xattr read task failed");
                None
            }
            Err(_) => {
                tracing::warn!(
                    timeout_ms = XATTR_READ_TIMEOUT.as_millis(),
                    "document-portal xattr read timed out"
                );
                None
            }
        };
        Self {
            path: path.to_string(),
            value,
        }
    }
}

impl XattrReader for PrefetchedXattr {
    fn document_portal_host_path(&self, path: &str) -> Option<Vec<u8>> {
        if path == self.path {
            self.value.clone()
        } else {
            None
        }
    }
}

/// A trimmed, non-empty pick, classified before any I/O.
enum ClassifiedPick {
    /// Already a host path (or Windows-style / relative input passed through).
    Resolved(PathBuf),
    /// A well-formed document-portal path in canonical form, which needs the
    /// xattr or the portal.
    DocumentPortal(String),
}

/// An absolute POSIX path after lexical cleanup: empty and `.` components
/// dropped, `..` kept.
struct CleanedPick<'a> {
    components: Vec<&'a str>,
}

impl<'a> CleanedPick<'a> {
    fn new(path: &'a str) -> Self {
        Self {
            components: path
                .split('/')
                .filter(|component| !matches!(*component, "" | "."))
                .collect(),
        }
    }

    fn has_parent_component(&self) -> bool {
        self.components.contains(&"..")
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
    fn host_path(&self) -> String {
        join_absolute(self.host_components())
    }

    /// The canonical document-portal path this pick names after `/run/host`
    /// stripping, with a leading `/var/run` read as `/run`, or `None` outside
    /// both portal mounts.
    fn document_portal_path(&self) -> Option<String> {
        let path = match self.host_components() {
            ["var", "run", rest @ ..] => format!("/run{}", join_absolute(rest)),
            components => join_absolute(components),
        };
        is_document_portal_path(&path).then_some(path)
    }
}

fn join_absolute(components: &[&str]) -> String {
    format!("/{}", components.join("/"))
}

/// Applies every purely lexical rule to a trimmed pick: empty input, NUL
/// rejection, lexical cleanup, `/run/host` stripping, document-portal detection (rejecting
/// malformed portal paths), and `..` rejection.
fn classify_pick(trimmed: &str) -> Result<ClassifiedPick, HostPathError> {
    if trimmed.is_empty() {
        return Err(HostPathError::Empty);
    }
    if trimmed.contains('\0') {
        return Err(HostPathError::ContainsNul);
    }
    // Any path starting with `/` is a POSIX path; Windows-style input
    // (`C:\…`, `Z:/…`) never does, so it passes through unchanged.
    if !trimmed.starts_with('/') {
        return Ok(ClassifiedPick::Resolved(PathBuf::from(trimmed)));
    }

    let cleaned = CleanedPick::new(trimmed);
    if let Some(portal_path) = cleaned.document_portal_path() {
        return match parse_portal_path(&portal_path) {
            Some(_) => Ok(ClassifiedPick::DocumentPortal(portal_path)),
            None => Err(HostPathError::UnresolvedDocumentPortalPath {
                file_name: file_name(trimmed),
            }),
        };
    }
    if cleaned.has_parent_component() {
        return Err(HostPathError::ParentDirectoryComponent {
            file_name: file_name(trimmed),
        });
    }
    Ok(ClassifiedPick::Resolved(PathBuf::from(cleaned.host_path())))
}

/// Parses a canonical document-portal path; `None` when it is malformed (no
/// document id, no entry, or `..` components).
fn parse_portal_path(path: &str) -> Option<DocumentPortalPath<'_>> {
    document_portal_tail(path).and_then(parse_document_portal_tail)
}

/// Last component of `path` that is not empty, `.` or `..`, for user-facing
/// messages; `/` when there is none.
fn file_name(path: &str) -> String {
    path.rsplit('/')
        .find(|segment| !matches!(*segment, "" | "." | ".."))
        .unwrap_or("/")
        .to_string()
}

/// Collapses duplicate slashes and drops `.` components of an absolute host
/// path read from the xattr or the portal. `..` is kept as-is.
fn clean_absolute(path: &str) -> PathBuf {
    Path::new(path).components().collect()
}

/// Validates a raw host path from the xattr or a `GetHostPaths` reply: one
/// trailing NUL is stripped; the rest must be NUL-free, UTF-8 and absolute.
/// Nothing is trimmed, since whitespace is a legal file-name byte.
fn decode_portal_host_path(raw: &[u8]) -> Option<&str> {
    let raw = raw.strip_suffix(b"\0").unwrap_or(raw);
    if raw.contains(&0) {
        return None;
    }
    std::str::from_utf8(raw)
        .ok()
        .filter(|path| path.starts_with('/'))
}

/// `true` when a host path from the xattr or the portal still has a `..`
/// component or names a document-portal location, so it cannot be trusted as
/// a host path.
fn is_unusable_portal_reply(host_path: &Path) -> bool {
    let text = host_path.to_string_lossy();
    let cleaned = CleanedPick::new(&text);
    cleaned.has_parent_component() || cleaned.document_portal_path().is_some()
}

/// Resolves a freshly picked path to a path valid on the host.
///
/// Order: trim → empty is [`HostPathError::Empty`] → Windows-style and
/// relative input passes through trimmed → the rest is lexically cleaned
/// (duplicate slashes and `.` removed) → a NUL is
/// [`HostPathError::ContainsNul`] → every leading `/run/host` (or
/// `/var/run/host`) is stripped (`/run/host` alone is `/`) → a leading
/// `/var/run` is read as `/run` for portal detection → malformed document-portal paths (including any `..`
/// below the mount) are rejected → any other `..` is
/// [`HostPathError::ParentDirectoryComponent`] → document-portal paths resolve
/// through the `user.document-portal.host-path` xattr of the canonical path
/// (appending the remainder inside an exported directory when the value does
/// not already end with it, see
/// [`nested_document_portal_host_path`]), then through `GetHostPaths`
/// (appending the remainder inside an exported directory); a reply that still
/// has `..` or names a portal location is not trusted → anything else is
/// returned cleaned.
///
/// A document-portal path is never returned as-is: it resolves or fails with
/// a [`HostPathError`].
pub(crate) async fn resolve_picked_host_path(
    path: &str,
    xattr: &dyn XattrReader,
    portal: &dyn DocumentsPortal,
) -> Result<PathBuf, HostPathError> {
    match classify_pick(path.trim())? {
        ClassifiedPick::Resolved(resolved) => Ok(resolved),
        ClassifiedPick::DocumentPortal(portal_path) => {
            resolve_document_portal_path(&portal_path, xattr, portal).await
        }
    }
}

/// Resolves a canonical, well-formed document-portal `path`.
async fn resolve_document_portal_path(
    path: &str,
    xattr: &dyn XattrReader,
    portal: &dyn DocumentsPortal,
) -> Result<PathBuf, HostPathError> {
    let parsed =
        parse_portal_path(path).ok_or_else(|| HostPathError::UnresolvedDocumentPortalPath {
            file_name: file_name(path),
        })?;
    if let Some(raw) = xattr.document_portal_host_path(path) {
        match decode_portal_host_path(&raw) {
            Some(host_path) => {
                let host_path = clean_absolute(host_path);
                let host_path = nested_document_portal_host_path(&host_path, &parsed.rest);
                if !is_unusable_portal_reply(&host_path) {
                    return Ok(host_path.into_owned());
                }
                tracing::debug!(
                    doc_id = parsed.doc_id,
                    "document-portal xattr is not a usable host path; asking the portal"
                );
            }
            None => tracing::debug!(
                doc_id = parsed.doc_id,
                "document-portal xattr is not a valid host path; asking the portal"
            ),
        }
    }

    let doc_ids = [parsed.doc_id.to_string()];
    let mut replies = portal.get_host_paths(&doc_ids).await.map_err(|error| {
        tracing::warn!(
            doc_id = parsed.doc_id,
            %error,
            "document portal GetHostPaths failed"
        );
        HostPathError::DocumentPortalUnavailable {
            file_name: file_name(path),
        }
    })?;
    let raw = replies.remove(parsed.doc_id).ok_or_else(|| {
        tracing::debug!(
            doc_id = parsed.doc_id,
            "document portal does not know the document id"
        );
        HostPathError::UnresolvedDocumentPortalPath {
            file_name: file_name(path),
        }
    })?;
    let entry_host_path =
        decode_portal_host_path(&raw).ok_or_else(|| HostPathError::InvalidPortalReply {
            file_name: file_name(path),
        })?;

    let mut host_path = clean_absolute(entry_host_path);
    host_path.extend(parsed.rest);
    if is_unusable_portal_reply(&host_path) {
        return Err(HostPathError::InvalidPortalReply {
            file_name: file_name(path),
        });
    }
    Ok(host_path)
}

/// [`resolve_picked_host_path`] with the real xattr and the session-bus
/// document portal.
///
/// Lexical rules run first, so non-portal and malformed portal paths make no
/// syscall. For a well-formed portal path the xattr of its canonical form is
/// read on a blocking thread with a 1 s timeout, because a FUSE `getxattr` can
/// stall on the portal daemon.
pub async fn resolve_picked_host_path_default(path: &str) -> Result<PathBuf, HostPathError> {
    let trimmed = path.trim();
    let xattr = match classify_pick(trimmed)? {
        ClassifiedPick::Resolved(resolved) => return Ok(resolved),
        ClassifiedPick::DocumentPortal(portal_path) => PrefetchedXattr::read(&portal_path).await,
    };
    // Re-classifying is a cheap string scan and keeps a single code path
    // shared with the unit-tested resolver.
    resolve_picked_host_path(trimmed, &xattr, &ZbusDocumentsPortal).await
}

/// Resolves a freshly picked path for use inside the sandbox.
///
/// Lexically cleaned like a host pick. A document-portal path (in any
/// spelling, `/run/host` and `/var/run` prefixes included) is returned in its
/// canonical form, since that is the path the sandbox can read; another
/// absolute path is returned cleaned with every leading `/run/host` stripped.
/// A path with a `..` component is returned cleaned but not rewritten: the
/// kernel resolves it inside the sandbox, and stripping `/run/host` before it
/// would change its meaning. Windows-style and relative input is returned
/// trimmed. Nothing is read from disk.
pub fn resolve_picked_sandbox_path(path: &str) -> String {
    let trimmed = path.trim();
    if !trimmed.starts_with('/') {
        return trimmed.to_string();
    }
    let cleaned = CleanedPick::new(trimmed);
    if cleaned.has_parent_component() {
        return join_absolute(&cleaned.components);
    }
    cleaned
        .document_portal_path()
        .unwrap_or_else(|| cleaned.host_path())
}
