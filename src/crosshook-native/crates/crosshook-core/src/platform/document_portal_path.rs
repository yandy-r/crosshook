//! Lexical parsing of Flatpak document-portal paths
//! (`<mount>/<doc_id>/<entry>[/rest]`). No I/O.

/// Per-user document-portal mount: `/run/user/<uid>/doc`.
const RUN_USER_PREFIX: &str = "/run/user/";
const RUN_USER_DOCUMENT_PORTAL_DIR: &str = "doc";
/// Document-portal mount that Flatpak binds into every sandbox; newer
/// xdg-desktop-portal releases hand out paths in this form.
const FLATPAK_DOCUMENT_PORTAL_ROOT: &str = "/run/flatpak/doc";

/// The document id and the components after the entry name of a
/// document-portal path (`<mount>/<doc_id>/<entry>[/rest]`).
pub(crate) struct DocumentPortalPath<'a> {
    pub(crate) doc_id: &'a str,
    /// Components below the entry, with empty and `.` components dropped.
    pub(crate) rest: Vec<&'a str>,
}

/// Returns the part of `path` after its document-portal mount (empty or
/// starting with `/`), or `None` when `path` is not inside a document-portal
/// mount. Recognises `/run/user/<digits>/doc` and `/run/flatpak/doc`.
pub(crate) fn document_portal_tail(path: &str) -> Option<&str> {
    let tail = match path.strip_prefix(FLATPAK_DOCUMENT_PORTAL_ROOT) {
        Some(tail) => tail,
        None => {
            let (uid, after_uid) = path.strip_prefix(RUN_USER_PREFIX)?.split_once('/')?;
            if uid.is_empty() || !uid.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            after_uid.strip_prefix(RUN_USER_DOCUMENT_PORTAL_DIR)?
        }
    };
    (tail.is_empty() || tail.starts_with('/')).then_some(tail)
}

/// `true` when `path` lies inside a document-portal mount (well-formed or not).
pub(crate) fn is_document_portal_path(path: &str) -> bool {
    document_portal_tail(path).is_some()
}

/// Parses a document-portal tail returned by [`document_portal_tail`].
/// Returns `None` for an empty or dot document id or entry, or for `..`
/// anywhere below the entry.
pub(crate) fn parse_document_portal_tail(tail: &str) -> Option<DocumentPortalPath<'_>> {
    let mut segments = tail.split('/').skip(1);
    let doc_id = segments.next().filter(|segment| is_name(segment))?;
    segments.next().filter(|segment| is_name(segment))?;

    let mut rest = Vec::new();
    for segment in segments {
        match segment {
            "" | "." => {}
            ".." => return None,
            name => rest.push(name),
        }
    }
    Some(DocumentPortalPath { doc_id, rest })
}

fn is_name(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
}
