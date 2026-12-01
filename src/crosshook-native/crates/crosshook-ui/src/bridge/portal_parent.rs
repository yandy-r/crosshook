//! The parent window sent with a portal request, so the FileChooser dialog
//! opens modal to CrossHook's window and OpenURI's chooser stacks above it.
//!
//! The identifier comes from gpui's public raw window handle through
//! `ashpd`'s `raw_handle` support: on Wayland an `xdg-foreign` export of the
//! window's surface (`wayland:<handle>`), on X11 the window's XID
//! (`x11:<xid>`). The portal call on the tokio runtime only gets that
//! string ([`ParentWindow`]); `ashpd`'s request builders take a fresh
//! identifier made from it ([`ParentWindow::identifier`]).
//!
//! **One export per window.** `ashpd` makes a Wayland export on a temporary
//! connection to gpui's display and drops that connection once it has the
//! handle, so dropping the identifier can no longer withdraw the export: it
//! lasts as long as the window's surface. Each window is therefore exported
//! once, the first time it parents a dialog, and its handle is reused
//! ([`ExportedWindows`]); a closed window's surface, and with it the export,
//! goes away with the window. Only the portal backend learns the handle.
//!
//! No window (none focused, a headless test, a platform with no raw handle,
//! a compositor without `xdg-foreign`, or no answer within
//! [`EXPORT_TIMEOUT`]) means no parent: the dialog still opens, just not
//! modal. A failed export is not remembered, so the next dialog tries again.

use std::collections::HashMap;
use std::str::FromStr as _;
use std::time::Duration;

use ashpd::{WindowIdentifier, WindowIdentifierType};
use futures_util::future::{select, Either};
use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Global, Window, WindowId};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use tokio::sync::oneshot;

use super::LocalFuture;

/// How long the compositor gets to export a window before the request is
/// sent without a parent.
pub(crate) const EXPORT_TIMEOUT: Duration = Duration::from_secs(2);

/// The `wayland:<handle>` / `x11:<xid>` string a portal request carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParentWindow(String);

impl ParentWindow {
    /// `None` for anything the portal would not take as a parent: an
    /// unknown kind, an empty Wayland handle (no `handle` event arrived) or
    /// XID 0.
    pub(crate) fn parse(handle: &str) -> Option<Self> {
        match WindowIdentifierType::from_str(handle).ok()? {
            WindowIdentifierType::Wayland(exported) if exported.is_empty() => None,
            WindowIdentifierType::X11(0) => None,
            _ => Some(Self(handle.to_owned())),
        }
    }

    /// The handle string sent to the portal.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// A fresh identifier for one request; the request may drop it.
    pub(crate) fn identifier(&self) -> Option<WindowIdentifier> {
        WindowIdentifierType::from_str(self.as_str())
            .ok()
            .map(WindowIdentifier::from)
    }
}

/// The handle each window was exported under, by window.
#[derive(Default)]
struct ExportedWindows(HashMap<WindowId, ParentWindow>);

impl Global for ExportedWindows {}

/// The parent for a dialog the user just asked for: the focused CrossHook
/// window, the one they clicked in. Resolves to `None` when no window is
/// focused, it cannot be exported, or the export takes longer than
/// [`EXPORT_TIMEOUT`].
///
/// A first export runs in a detached task, so dropping the returned future
/// (an abandoned flow) never cuts `ashpd`'s export thread off from its
/// answer, and a late export is still remembered for the next dialog.
pub(crate) fn parent_for_active_window(cx: &mut App) -> LocalFuture<Option<ParentWindow>> {
    let Some(window) = cx.active_window() else {
        tracing::debug!("no focused window: the portal request gets no parent");
        return Box::pin(async { None });
    };
    if let Some(parent) = remembered(cx, window.window_id()) {
        return Box::pin(async move { Some(parent) });
    }
    let (sender, receiver) = oneshot::channel();
    cx.spawn(async move |cx| {
        let parent = export(cx.clone(), window).await;
        if let Some(parent) = &parent {
            let parent = parent.clone();
            cx.update(|cx| {
                cx.default_global::<ExportedWindows>()
                    .0
                    .insert(window.window_id(), parent);
            });
        }
        let _ = sender.send(parent);
    })
    .detach();
    let timeout = cx.background_executor().timer(EXPORT_TIMEOUT);
    Box::pin(async move {
        match select(receiver, timeout).await {
            Either::Left((parent, _)) => parent.ok().flatten(),
            Either::Right(_) => {
                tracing::debug!("the window export timed out: the portal request gets no parent");
                None
            }
        }
    })
}

fn remembered(cx: &App, window: WindowId) -> Option<ParentWindow> {
    cx.try_global::<ExportedWindows>()?.0.get(&window).cloned()
}

/// Reads `window`'s raw handles and starts the export in the same
/// foreground turn, so the window cannot close in between: `ashpd` takes
/// its own reference to the surface before its first await, and runs the
/// Wayland roundtrip on a thread of its own.
async fn export(mut cx: AsyncApp, window: AnyWindowHandle) -> Option<ParentWindow> {
    let (window_handle, display_handle) = cx
        .update_window(window, |_, window, _| raw_handles(window))
        .ok()
        .flatten()?;
    // Dropping the identifier cannot withdraw a Wayland export (see the
    // module docs), so only its handle is kept.
    let parent = WindowIdentifier::from_raw_handle(&window_handle, display_handle.as_ref())
        .await
        .and_then(|identifier| ParentWindow::parse(&identifier.to_string()));
    if parent.is_none() {
        tracing::debug!("the window could not be exported: the portal request gets no parent");
    }
    parent
}

/// The window's raw handles; `None` when the platform has none (the test
/// platform, a window being torn down).
fn raw_handles(window: &Window) -> Option<(RawWindowHandle, Option<RawDisplayHandle>)> {
    // `Window::window_handle` (gpui's own handle) shadows the trait method.
    let window_handle = HasWindowHandle::window_handle(window).ok()?.as_raw();
    let display_handle = HasDisplayHandle::display_handle(window)
        .ok()
        .map(|handle| handle.as_raw());
    Some((window_handle, display_handle))
}

#[cfg(test)]
#[path = "portal_parent_tests.rs"]
mod tests;
