//! The app side of file dialogs and external links (M1-22): portal call,
//! host-path resolution, existence checks, recent files and the link
//! allow-list. Views reach it through [`file_dialogs`] and
//! [`external_links`], which hand back the UI-owned `platform` seams.
//!
//! Every picked or typed path goes through core's
//! `resolve_picked_host_path_default`; a link goes through
//! `crosshook_app::external_links::validate` before the OpenURI portal sees
//! it. All of it runs on the app's tokio runtime, never gpui's thread,
//! except reading the focused window to parent the portal request to it
//! ([`parent_for_active_window`]), which needs gpui's thread.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::App;

use crosshook_app::external_links;
use crosshook_app::services::export_target::inspect_export_entry;
use crosshook_app::services::{RecentFileKind, RecentFilesService};
use crosshook_app::AppErrorKind;
use crosshook_core::platform::{
    normalized_path_is_dir_on_host, normalized_path_is_file_on_host,
    resolve_picked_host_path_default, HostPathError,
};
use crosshook_view_model::file_dialog::TypedPath;

pub use crosshook_app::services::ExchangeFile as PickedFile;

use super::portal_parent::{parent_for_active_window, ParentWindow};
use super::portals::{AshpdPortals, FilePortal, PortalError, PortalPick, SendFuture, UriOpener};
use super::{LocalFuture, Session};
use crate::platform::dialogs::{
    check_typed_path, is_canonical_absolute, DialogKind, FileDialogRequest, FileDialogs,
    PickOutcome, PortalProblem, RecentList, TypedPathError,
};
use crate::platform::links::{ExternalLinks, LinkOpenError};

/// The portal-backed [`FileDialogs`] for `session`.
pub fn file_dialogs(session: &Session) -> Rc<dyn FileDialogs> {
    Rc::new(PortalDialogs {
        session: session.clone(),
        portal: Arc::new(AshpdPortals),
    })
}

/// The allow-listed, portal-backed [`ExternalLinks`] for `session`.
pub fn external_links(session: &Session) -> Rc<dyn ExternalLinks> {
    Rc::new(PortalLinks {
        session: session.clone(),
        opener: Arc::new(AshpdPortals),
    })
}

struct PortalDialogs {
    session: Session,
    portal: Arc<dyn FilePortal>,
}

impl FileDialogs for PortalDialogs {
    fn pick(&self, request: FileDialogRequest, cx: &mut App) -> LocalFuture<PickOutcome> {
        let parent = parent_for_active_window(cx);
        let portal = self.portal.clone();
        let session = self.session.clone();
        Box::pin(async move {
            let parent = parent.await;
            let work = session.run(async move { pick_with(&*portal, request, parent).await });
            // App shutdown cancels the work: report nothing picked.
            work.await.unwrap_or(PickOutcome::Cancelled)
        })
    }

    fn resolve_typed(
        &self,
        request: FileDialogRequest,
        input: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        let work = self
            .session
            .run(async move { resolve_typed_with(request, input).await });
        Box::pin(async move { work.await.unwrap_or(Err(TypedPathError::NotFound)) })
    }

    fn remember(&self, list: RecentList, paths: Vec<PathBuf>) {
        let recents = AppRecents(self.session.app().services().recent_files.clone());
        // Fire and forget: the app runtime finishes the write even when the
        // view is gone; shutdown cancels it.
        drop(
            self.session
                .run(async move { remember_with(&recents, list, &paths).await }),
        );
    }
}

struct PortalLinks {
    session: Session,
    opener: Arc<dyn UriOpener>,
}

impl ExternalLinks for PortalLinks {
    fn open(&self, url: String, cx: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        let parent = parent_for_active_window(cx);
        let opener = self.opener.clone();
        let session = self.session.clone();
        Box::pin(async move {
            let parent = parent.await;
            let work = session.run(async move { open_link_with(&*opener, &url, parent).await });
            work.await.unwrap_or(Err(LinkOpenError::Failed))
        })
    }
}

/// Where successful picks are remembered.
pub(crate) trait RecentSink: Send + Sync {
    /// Adds `path` to the front of `list`. Failures are logged, not returned:
    /// a pick still succeeds when `recent.toml` cannot be written.
    fn remember<'a>(&'a self, list: RecentList, path: &'a Path) -> SendFuture<'a, ()>;
}

struct AppRecents(RecentFilesService);

impl RecentSink for AppRecents {
    fn remember<'a>(&'a self, list: RecentList, path: &'a Path) -> SendFuture<'a, ()> {
        Box::pin(async move {
            let Some(path) = path.to_str() else {
                tracing::debug!("not remembering a non-UTF-8 path in recent files");
                return;
            };
            if let Err(error) = self.0.push(recent_kind(list), path).await {
                tracing::warn!(%error, "could not update recent files");
            }
        })
    }
}

fn recent_kind(list: RecentList) -> RecentFileKind {
    match list {
        RecentList::Game => RecentFileKind::Game,
        RecentList::Trainer => RecentFileKind::Trainer,
        RecentList::Dll => RecentFileKind::Dll,
    }
}

/// Adds `paths` to `list`. Each push goes to the front, so they are pushed
/// last to first and `paths[0]` ends up newest.
pub(crate) async fn remember_with(recents: &dyn RecentSink, list: RecentList, paths: &[PathBuf]) {
    for path in paths.iter().rev() {
        recents.remember(list, path).await;
    }
}

/// Shows the portal dialog and resolves every pick to a host path, retaining
/// its document-portal path when the sandbox has a separate grant. Any pick
/// that is not canonical or does not resolve fails the whole pick
/// ([`PickOutcome::Unresolved`]). Nothing is remembered here: the caller
/// does that once the paths are accepted ([`FileDialogs::remember`]).
/// The dialog is modal to `parent` when there is one.
pub(crate) async fn pick_with(
    portal: &dyn FilePortal,
    request: FileDialogRequest,
    parent: Option<ParentWindow>,
) -> PickOutcome {
    let mut picked = match portal.pick(&request, parent.as_ref()).await {
        Ok(PortalPick::Paths(paths)) => paths,
        Ok(PortalPick::Cancelled) => return PickOutcome::Cancelled,
        Err(PortalError::Missing) => return PickOutcome::PortalUnavailable(PortalProblem::Missing),
        Err(PortalError::Failed) => return PickOutcome::PortalUnavailable(PortalProblem::Failed),
    };
    if !matches!(request.kind, DialogKind::OpenFile { multiple: true }) {
        picked.truncate(1);
    }
    if picked.is_empty() {
        return PickOutcome::Unresolved;
    }
    let mut resolved = Vec::with_capacity(picked.len());
    for path in &picked {
        let Some(path) = path.to_str() else {
            tracing::warn!("picked path is not UTF-8");
            return PickOutcome::Unresolved;
        };
        if !is_canonical_absolute(path) {
            tracing::warn!("picked path is not canonical");
            return PickOutcome::Unresolved;
        }
        match PickedFile::resolve_pick(path).await {
            Ok(pick) => resolved.push(pick),
            Err(error) => {
                tracing::warn!(%error, "picked path does not resolve to a host path");
                return PickOutcome::Unresolved;
            }
        }
    }
    PickOutcome::Picked(resolved)
}

/// Checks a typed path, resolves it like a pick, and checks it exists on the
/// host (for a save: its folder).
pub(crate) async fn resolve_typed_with(
    request: FileDialogRequest,
    input: String,
) -> Result<TypedPath, TypedPathError> {
    let typed = check_typed_path(&request, &input)?;
    let host = resolve_picked_host_path_default(typed)
        .await
        .map_err(|error| match error {
            HostPathError::Empty => TypedPathError::Empty,
            _ => TypedPathError::Unresolved,
        })?;
    check_exists_on_host(request.kind, host).await
}

/// The host-side existence check, on a blocking thread (under Flatpak it runs
/// `test` on the host through the gateway).
async fn check_exists_on_host(
    kind: DialogKind,
    path: PathBuf,
) -> Result<TypedPath, TypedPathError> {
    tokio::task::spawn_blocking(move || {
        let text = path.to_str().ok_or(TypedPathError::Unresolved)?;
        match kind {
            DialogKind::OpenFile { .. } if normalized_path_is_file_on_host(text) => {
                Ok(TypedPath::Ready(path))
            }
            DialogKind::OpenDirectory if normalized_path_is_dir_on_host(text) => {
                Ok(TypedPath::Ready(path))
            }
            DialogKind::OpenFile { .. } | DialogKind::OpenDirectory => {
                Err(TypedPathError::NotFound)
            }
            DialogKind::SaveFile { .. } => {
                let parent = path.parent().and_then(Path::to_str);
                if path.file_name().is_none() {
                    return Err(TypedPathError::NotFound);
                }
                if !parent.is_some_and(normalized_path_is_dir_on_host) {
                    return Err(TypedPathError::FolderNotFound);
                }
                // Inspect in the same filesystem namespace as the export writer.
                match inspect_export_entry(&path) {
                    Ok(true) => Ok(TypedPath::ExistingFile(path)),
                    Ok(false) => Ok(TypedPath::Ready(path)),
                    Err(error) if matches!(error.kind(), AppErrorKind::Validation { .. }) => {
                        Err(TypedPathError::InvalidSaveTarget)
                    }
                    Err(_) => Err(TypedPathError::InspectionFailed),
                }
            }
        }
    })
    .await
    .unwrap_or(Err(TypedPathError::NotFound))
}

/// Checks `input` against the link allow-list and opens the checked URL. A
/// refused link never reaches `opener`, and `parent` only places the
/// portal's chooser: it never changes what is allowed.
pub(crate) async fn open_link_with(
    opener: &dyn UriOpener,
    input: &str,
    parent: Option<ParentWindow>,
) -> Result<(), LinkOpenError> {
    let url = external_links::validate(input).map_err(|reason| {
        tracing::warn!(%reason, "refused to open an external link");
        LinkOpenError::NotAllowed
    })?;
    opener
        .open_uri(&url, parent.as_ref())
        .await
        .map_err(|error| match error {
            PortalError::Missing => LinkOpenError::PortalUnavailable,
            PortalError::Failed => LinkOpenError::Failed,
        })
}

#[cfg(test)]
#[path = "dialogs_tests.rs"]
mod tests;
