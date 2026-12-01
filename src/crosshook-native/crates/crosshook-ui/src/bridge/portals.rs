//! The xdg-desktop-portal clients for file dialogs (FileChooser) and links
//! (OpenURI), on `ashpd` with its `async-io` backend (the zbus rule in
//! `crosshook-core/Cargo.toml`). gpui already links the same `ashpd`, so this
//! adds no crate; it is used directly because gpui's file prompts take no
//! filters and its `open_url` runs `xdg-open`/`gio` before the portal.
//!
//! No gtk3/glib and no `rfd` (GitHub #26), and no host process: the portal is
//! the only way a dialog or a link leaves the sandbox. The window is not
//! passed as the dialog's parent yet (gpui keeps its portal window
//! identifier private), so the dialog is not modal to CrossHook's window.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use ashpd::desktop::file_chooser::{FileFilter as PortalFilter, SelectedFiles};
use ashpd::desktop::open_uri::{OpenDirectoryRequest, OpenFileRequest};
use ashpd::desktop::ResponseError;
use ashpd::zbus;
use crosshook_app::external_links::Url;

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
    /// Shows the dialog for `request`.
    fn pick<'a>(
        &'a self,
        request: &'a FileDialogRequest,
    ) -> SendFuture<'a, Result<PortalPick, PortalError>>;
}

/// The OpenURI portal seam. It takes the [`Url`] that
/// `crosshook_app::external_links::validate` returned, so a raw string can
/// not be handed to the portal by mistake.
pub(crate) trait UriOpener: Send + Sync + 'static {
    /// Opens `url` in the user's browser. A cancelled confirmation is `Ok`.
    fn open_uri<'a>(&'a self, url: &'a Url) -> SendFuture<'a, Result<(), PortalError>>;
}

/// The OpenURI portal's `OpenDirectory` seam: shows the folder holding a
/// file the user just exported, in their file manager.
pub(crate) trait FolderOpener: Send + Sync + 'static {
    /// Opens the folder holding `file`. The file is reopened by path (only
    /// while it is a regular file, not a symlink or FIFO) and handed to the
    /// portal as a descriptor.
    fn open_folder<'a>(&'a self, file: &'a Path) -> SendFuture<'a, Result<(), PortalError>>;
}

/// The session-bus portals, through `ashpd`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AshpdPortals;

impl FilePortal for AshpdPortals {
    fn pick<'a>(
        &'a self,
        request: &'a FileDialogRequest,
    ) -> SendFuture<'a, Result<PortalPick, PortalError>> {
        Box::pin(async move {
            match send_file_chooser(request).await {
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
    fn open_uri<'a>(&'a self, url: &'a Url) -> SendFuture<'a, Result<(), PortalError>> {
        Box::pin(async move {
            let uri = ashpd::Uri::parse(url.as_str()).map_err(|_| PortalError::Failed)?;
            let result = OpenFileRequest::default()
                .ask(false)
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
    fn open_folder<'a>(&'a self, file: &'a Path) -> SendFuture<'a, Result<(), PortalError>> {
        Box::pin(async move {
            // The file CrossHook just wrote (through a symlink the user picked,
            // if any); read-only, close-on-exec, on a blocking thread.
            let path = file.to_path_buf();
            #[allow(clippy::disallowed_methods)] // runs on tokio's blocking pool
            let opened = tokio::task::spawn_blocking(move || {
                // A symlink or a FIFO (whose open would block) is refused.
                let meta = std::fs::symlink_metadata(&path)?;
                if !meta.file_type().is_file() {
                    return Err(std::io::Error::other("not a regular file"));
                }
                std::fs::File::open(path)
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

async fn send_file_chooser(request: &FileDialogRequest) -> Result<SelectedFiles, ashpd::Error> {
    let filters: Vec<PortalFilter> = request.filters.iter().map(portal_filter).collect();
    let start_dir = request.start_dir.as_deref();
    let pending = match &request.kind {
        DialogKind::OpenFile { .. } | DialogKind::OpenDirectory => {
            let (multiple, directory) = match request.kind {
                DialogKind::OpenFile { multiple } => (multiple, false),
                _ => (false, true),
            };
            SelectedFiles::open_file()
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

fn portal_filter(filter: &FileFilter) -> PortalFilter {
    filter
        .globs()
        .iter()
        .fold(PortalFilter::new(&filter.label), |portal, glob| {
            portal.glob(glob)
        })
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
