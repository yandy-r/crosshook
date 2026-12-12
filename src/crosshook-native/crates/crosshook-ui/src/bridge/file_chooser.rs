//! Single-path chooser for forms with an editable path field.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, AsyncApp};

use crosshook_view_model::profile::editor::{PickerSpec, PickerTarget};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::{file_dialogs, LocalFuture, Session};
use crate::platform::dialogs::{FileDialogRequest, FileDialogs, FileFilter, PickOutcome};

/// Shown when no file chooser is available.
pub const CHOOSER_UNAVAILABLE: &str = "The file chooser is not available.";

/// Opens a chooser and returns one resolved host path (`None` on cancel).
/// Implementations must not block the caller.
pub trait FileChooser: 'static {
    /// Shows the chooser described by `spec`.
    fn choose(&self, spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>>;
}

/// A chooser backed by the desktop portal and the shared host-path resolver.
pub struct PortalFileChooser {
    dialogs: Rc<dyn FileDialogs>,
    /// Reads the focused window when a chooser opens, to parent the portal
    /// dialog to it.
    cx: AsyncApp,
}

impl PortalFileChooser {
    /// Creates a chooser that runs portal work on the session's app runtime.
    pub fn new(session: &Session, cx: &App) -> Self {
        Self {
            dialogs: file_dialogs(session),
            cx: cx.to_async(),
        }
    }
}

impl FileChooser for PortalFileChooser {
    fn choose(&self, spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        let request = match spec.target {
            PickerTarget::Directory => FileDialogRequest::open_directory(spec.title),
            PickerTarget::File { filter } => {
                let request = FileDialogRequest::open_file(spec.title);
                match filter {
                    Some(filter) => request.filter(
                        FileFilter::new(filter.name, filter.extensions)
                            .with_mime_types(filter.mime_types),
                    ),
                    None => request,
                }
            }
        };
        let request = match spec.recent {
            Some(list) => request.remember_in(list),
            None => request,
        };
        let recent = request.recent;
        let dialogs = self.dialogs.clone();
        let cx = self.cx.clone();
        Box::pin(async move {
            // Read the focused window once polled: `choose` runs inside an
            // effect dispatch that already holds the app.
            let pick = cx.update(|cx| dialogs.pick(request, cx));
            match pick.await {
                PickOutcome::Cancelled => Ok(None),
                PickOutcome::PortalUnavailable(_) => Err(unavailable()),
                PickOutcome::Picked(paths) => {
                    let path = paths
                        .into_iter()
                        .next()
                        .and_then(|path| path.into_host_path().into_os_string().into_string().ok())
                        .ok_or_else(unresolved)?;
                    // Remember only an accepted pick, as the typed-path
                    // fallback does.
                    if let Some(list) = recent {
                        dialogs.remember(list, vec![PathBuf::from(&path)]);
                    }
                    Ok(Some(path))
                }
                PickOutcome::Unresolved => Err(unresolved()),
            }
        })
    }
}

/// A test chooser that always falls back to typing.
#[cfg(feature = "test-support")]
pub struct UnavailableChooser;

#[cfg(feature = "test-support")]
impl FileChooser for UnavailableChooser {
    fn choose(&self, _: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(std::future::ready(Err(unavailable())))
    }
}

fn unavailable() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Unavailable, CHOOSER_UNAVAILABLE)
}

fn unresolved() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Io,
        "The selected path could not be resolved for host use.",
    )
}

#[cfg(test)]
mod tests;
