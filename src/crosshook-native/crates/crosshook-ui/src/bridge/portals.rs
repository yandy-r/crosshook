//! The xdg-desktop-portal clients for file dialogs (FileChooser) and links
//! (OpenURI), on `ashpd` with its `async-io` backend (zbus 5; no Tokio-backed
//! zbus in the process, see ADR-0002 § Negative). gpui already links the same `ashpd`, so this
//! adds no crate; it is used directly because gpui's file prompts take no
//! filters and its `open_url` runs `xdg-open`/`gio` before the portal.
//!
//! No gtk3/glib and no `rfd` (GitHub #26), and no host process: the portal is
//! the only way a dialog or a link leaves the sandbox. Each request carries
//! the focused CrossHook window as its parent ([`ParentWindow`], exported by
//! `portal_parent`), so the dialog opens modal to it; with no window it is
//! sent without one.
//!
//! OpenURI requests are sent without an XDG activation token, by decision
//! (YAN-2704, Dec 2026): gpui keeps the input serial and its
//! `xdg_activation_v1` global private, so a token tied to the click cannot be
//! requested through its public API, and CrossHook does not wait for one. On
//! compositors with focus-stealing prevention (KWin, Mutter) the browser or
//! file manager may therefore open without being raised. A token would only
//! affect focus: links are still gated by the allow-list
//! (`crosshook_app::external_links::validate`), and folder requests by their
//! filesystem checks (a regular file or directory, opened `O_NOFOLLOW`).

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use ashpd::desktop::file_chooser::{FileFilter as PortalFilter, SelectedFiles};
use ashpd::desktop::open_uri::{OpenDirectoryRequest, OpenFileRequest};
use ashpd::desktop::ResponseError;
use ashpd::zbus;
use crosshook_app::external_links::Url;

use super::portal_parent::ParentWindow;
use crate::platform::dialogs::{DialogKind, FileDialogRequest, FileFilter};

/// A boxed `Send` future, for the portal seams.
pub(crate) type SendFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the FileChooser portal answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PortalPick {
    /// Local paths of the `file://` URIs picked (others are dropped).
    Paths(Vec<PathBuf>),
    /// The user closed the dialog.
    Cancelled,
}

/// Why a portal call did not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PortalError {
    /// No portal service, no session bus, or no such interface.
    Missing,
    /// Any other portal or D-Bus failure.
    Failed,
}

/// The FileChooser portal seam.
pub(crate) trait FilePortal: Send + Sync + 'static {
    /// Shows the dialog for `request`, modal to `parent` when there is one.
    fn pick<'a>(
        &'a self,
        request: &'a FileDialogRequest,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<PortalPick, PortalError>>;
}

/// The OpenURI portal seam. It takes the [`Url`] that
/// `crosshook_app::external_links::validate` returned, so a raw string can
/// not be handed to the portal by mistake.
pub(crate) trait UriOpener: Send + Sync + 'static {
    /// Opens `url` in the user's browser; any chooser the portal shows is
    /// parented to `parent`. A cancelled confirmation is `Ok`.
    fn open_uri<'a>(
        &'a self,
        url: &'a Url,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<(), PortalError>>;
}

/// The OpenURI portal's `OpenDirectory` seam: shows the folder holding a
/// file the user just exported, in their file manager.
pub(crate) trait FolderOpener: Send + Sync + 'static {
    /// Opens the folder holding `file`; any chooser the portal shows is
    /// parented to `parent`. The file is reopened by path (only while it is
    /// a regular file, not a symlink or FIFO) and handed to the portal as a
    /// descriptor.
    fn open_folder<'a>(
        &'a self,
        file: &'a Path,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<(), PortalError>>;
}

/// The session-bus portals, through `ashpd`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AshpdPortals;

impl FilePortal for AshpdPortals {
    fn pick<'a>(
        &'a self,
        request: &'a FileDialogRequest,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<PortalPick, PortalError>> {
        Box::pin(async move {
            match send_file_chooser(request, parent).await {
                Ok(files) => Ok(PortalPick::Paths(
                    files
                        .uris()
                        .iter()
                        .filter_map(|uri| local_path(uri.as_str()))
                        .collect(),
                )),
                Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(PortalPick::Cancelled),
                Err(error) => Err(classify("FileChooser", &error)),
            }
        })
    }
}

impl UriOpener for AshpdPortals {
    fn open_uri<'a>(
        &'a self,
        url: &'a Url,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<(), PortalError>> {
        Box::pin(async move {
            let uri = ashpd::Uri::parse(url.as_str()).map_err(|_| PortalError::Failed)?;
            let result = open_file_request(parent)
                .send_uri(&uri)
                .await
                .and_then(|request| request.response());
            match result {
                Ok(()) | Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(()),
                Err(error) => Err(classify("OpenURI", &error)),
            }
        })
    }
}

impl FolderOpener for AshpdPortals {
    fn open_folder<'a>(
        &'a self,
        file: &'a Path,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<(), PortalError>> {
        Box::pin(async move {
            // One `O_NOFOLLOW | O_NONBLOCK` open, checked on the handle (a
            // symlink or FIFO is refused, the open never blocks), on a
            // blocking thread.
            let path = file.to_path_buf();
            let opened = tokio::task::spawn_blocking(move || {
                crosshook_app::services::export_target::open_exported_file(&path)
            })
            .await;
            let handle = match opened {
                Ok(Ok(handle)) => handle,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "could not open the exported file for OpenDirectory");
                    return Err(PortalError::Failed);
                }
                Err(_) => return Err(PortalError::Failed),
            };
            let result = OpenDirectoryRequest::default()
                .identifier(parent.and_then(ParentWindow::identifier))
                .send(&handle)
                .await
                .and_then(|request| request.response());
            match result {
                Ok(()) | Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(()),
                Err(error) => Err(classify("OpenURI", &error)),
            }
        })
    }
}

/// Opens a mod directory directly, or reveals a regular mod file in its folder.
pub(super) async fn open_mod_location(
    path: PathBuf,
    parent: Option<&ParentWindow>,
) -> Result<(), crate::platform::links::LinkOpenError> {
    use crate::platform::links::LinkOpenError;
    use std::os::unix::fs::OpenOptionsExt as _;

    let candidate = path.clone();
    // The descriptor is opened on Tokio's blocking pool.
    #[allow(clippy::disallowed_methods)]
    let directory = tokio::task::spawn_blocking(move || {
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(candidate)
    })
    .await
    .map_err(|_| LinkOpenError::Failed)?;
    let result = if let Ok(directory) = directory {
        let response = open_file_request(parent)
            .send_file(&directory)
            .await
            .and_then(|request| request.response());
        match response {
            Ok(()) | Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(()),
            Err(error) => Err(classify("OpenURI", &error)),
        }
    } else {
        AshpdPortals.open_folder(&path, parent).await
    };
    result.map_err(|error| match error {
        PortalError::Missing => LinkOpenError::PortalUnavailable,
        PortalError::Failed => LinkOpenError::Failed,
    })
}

/// The OpenURI `OpenFile`/`OpenURI` request: parented to `parent` when there
/// is one, no "choose an application" prompt, and no activation token (module
/// docs, YAN-2704).
fn open_file_request(parent: Option<&ParentWindow>) -> OpenFileRequest {
    OpenFileRequest::default()
        .identifier(parent.and_then(ParentWindow::identifier))
        .ask(false)
}

/// Sends the request and waits for the answer.
async fn send_file_chooser(
    request: &FileDialogRequest,
    parent: Option<&ParentWindow>,
) -> Result<SelectedFiles, ashpd::Error> {
    let filters: Vec<PortalFilter> = request.filters.iter().map(portal_filter).collect();
    let start_dir = request.start_dir.as_deref();
    let pending = match &request.kind {
        DialogKind::OpenFile { .. } | DialogKind::OpenDirectory => {
            let (multiple, directory) = match request.kind {
                DialogKind::OpenFile { multiple } => (multiple, false),
                _ => (false, true),
            };
            SelectedFiles::open_file()
                .identifier(parent.and_then(ParentWindow::identifier))
                .title(request.title.as_str())
                .modal(true)
                .multiple(multiple)
                .directory(directory)
                .filters(filters)
                .current_folder::<&Path>(start_dir)?
                .send()
                .await?
        }
        DialogKind::SaveFile { suggested_name } => {
            SelectedFiles::save_file()
                .identifier(parent.and_then(ParentWindow::identifier))
                .title(request.title.as_str())
                .modal(true)
                .current_name(suggested_name.as_deref())
                .filters(filters)
                .current_folder::<&Path>(start_dir)?
                .send()
                .await?
        }
    };
    pending.response()
}

/// The portal filter for a dialog filter: its case-insensitive globs, then
/// its MIME types (when it has any), under the filter's label.
fn portal_filter(filter: &FileFilter) -> PortalFilter {
    let portal = filter
        .globs()
        .iter()
        .fold(PortalFilter::new(&filter.label), |portal, glob| {
            portal.glob(glob)
        });
    filter
        .mime_types
        .iter()
        .fold(portal, |portal, mime| portal.mimetype(mime))
}

/// The local path of a `file://` URI with no host (or `localhost`); `None`
/// for anything else (GVfs `sftp://`, `smb://`, …).
pub(crate) fn local_path(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    match url.host_str() {
        None | Some("") | Some("localhost") => url.to_file_path().ok(),
        Some(_) => None,
    }
}

/// Maps an `ashpd` error to [`PortalError`], logging it (never the URIs).
fn classify(portal: &'static str, error: &ashpd::Error) -> PortalError {
    let kind = match error {
        ashpd::Error::PortalNotFound(_) => PortalError::Missing,
        ashpd::Error::Zbus(error) if bus_or_service_missing(error) => PortalError::Missing,
        _ => PortalError::Failed,
    };
    tracing::warn!(portal, ?kind, %error, "xdg-desktop-portal call failed");
    kind
}

/// Whether a D-Bus error means there is no session bus, no portal service, or
/// no such interface on it.
fn bus_or_service_missing(error: &zbus::Error) -> bool {
    const MISSING: &[&str] = &[
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.NameHasNoOwner",
        "org.freedesktop.DBus.Error.UnknownInterface",
        "org.freedesktop.DBus.Error.UnknownMethod",
        "org.freedesktop.DBus.Error.UnknownObject",
    ];
    match error {
        zbus::Error::InterfaceNotFound | zbus::Error::Address(_) | zbus::Error::InputOutput(_) => {
            true
        }
        zbus::Error::MethodError(name, _, _) => MISSING.contains(&name.as_str()),
        zbus::Error::FDO(error) => matches!(
            **error,
            zbus::fdo::Error::ServiceUnknown(_)
                | zbus::fdo::Error::NameHasNoOwner(_)
                | zbus::fdo::Error::UnknownInterface(_)
                | zbus::fdo::Error::UnknownMethod(_)
                | zbus::fdo::Error::UnknownObject(_)
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_uri_requests_carry_no_activation_token() {
        // Tokenless by decision (YAN-2704): `ashpd` keeps the options private,
        // so the request's debug form is what can be checked.
        let request = format!("{:?}", open_file_request(None));
        assert!(
            request.contains("activation_token: None"),
            "request: {request}"
        );
        assert!(request.contains("ask: Some(false)"), "request: {request}");
        assert!(request.contains("identifier: None"), "request: {request}");
    }

    #[test]
    fn only_local_file_uris_become_paths() {
        assert_eq!(
            local_path("file:///home/deck/Games/My%20Game/game.exe"),
            Some(PathBuf::from("/home/deck/Games/My Game/game.exe"))
        );
        assert_eq!(
            local_path("file://localhost/home/deck/a.exe"),
            Some(PathBuf::from("/home/deck/a.exe"))
        );
        for uri in [
            "file://nas.local/share/a.exe",
            "sftp://host/home/a.exe",
            "smb://server/share/a.exe",
            "https://www.protondb.com/",
            "not a uri",
            "",
        ] {
            assert_eq!(local_path(uri), None, "uri: {uri:?}");
        }
    }

    #[test]
    fn filters_become_case_insensitive_globs() {
        let filter = FileFilter::new("Windows executables", &["exe", ".BAT"]);
        let portal = portal_filter(&filter);
        assert_eq!(portal.label(), "Windows executables");
        assert_eq!(
            portal.pattern_filters(),
            ["*.[eE][xX][eE]", "*.[bB][aA][tT]"]
        );
        assert!(portal.mimetype_filters().is_empty());
    }

    #[test]
    fn image_filters_reach_the_portal_with_mime_types_and_globs() {
        let filter = FileFilter::new("Images", &["png", "jpg", "webp"]).with_mime_types(&[
            "image/png",
            "image/jpeg",
            "image/webp",
        ]);
        let portal = portal_filter(&filter);
        assert_eq!(portal.label(), "Images");
        assert_eq!(
            portal.mimetype_filters(),
            ["image/png", "image/jpeg", "image/webp"]
        );
        assert_eq!(
            portal.pattern_filters(),
            ["*.[pP][nN][gG]", "*.[jJ][pP][gG]", "*.[wW][eE][bB][pP]"]
        );
    }

    #[test]
    fn the_image_filter_constructor_reaches_the_portal() {
        let portal = portal_filter(&FileFilter::images("Images"));
        assert_eq!(
            portal.mimetype_filters(),
            ["image/png", "image/jpeg", "image/webp"]
        );
        assert_eq!(
            portal.pattern_filters(),
            [
                "*.[pP][nN][gG]",
                "*.[jJ][pP][gG]",
                "*.[jJ][pP][eE][gG]",
                "*.[wW][eE][bB][pP]"
            ]
        );
    }

    #[test]
    fn blank_mime_types_are_dropped_and_mime_types_do_not_change_globs() {
        let filter = FileFilter::new("Art", &["png"]).with_mime_types(&[" ", "image/png", ""]);
        assert_eq!(filter.mime_types, ["image/png"]);
        let portal = portal_filter(&filter);
        assert_eq!(portal.mimetype_filters(), ["image/png"]);
        assert_eq!(portal.pattern_filters(), ["*.[pP][nN][gG]"]);
    }

    #[test]
    fn a_missing_portal_or_bus_is_told_apart_from_a_failure() {
        assert!(bus_or_service_missing(&zbus::Error::Address("none".into())));
        assert!(bus_or_service_missing(&zbus::Error::InterfaceNotFound));
        assert!(bus_or_service_missing(&zbus::Error::FDO(Box::new(
            zbus::fdo::Error::ServiceUnknown("org.freedesktop.portal.Desktop".into())
        ))));
        assert!(!bus_or_service_missing(&zbus::Error::FDO(Box::new(
            zbus::fdo::Error::AccessDenied("no".into())
        ))));
        assert!(!bus_or_service_missing(&zbus::Error::Failure("x".into())));
        assert_eq!(
            classify("FileChooser", &ashpd::Error::Response(ResponseError::Other)),
            PortalError::Failed
        );
    }
}
