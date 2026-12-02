//! Opening external links (M1-22).
//!
//! Views hand a link to [`open_link`]; the bridge checks it against the
//! `crosshook-app` allow-list (https on its listed hosts, or a subdomain; see its
//! `external_links` module) before anything leaves the process, then opens the checked URL
//! through the OpenURI portal. Never gpui's `open_url`, which runs `xdg-open`
//! and `gio` before trying the portal (`scripts/check-host-gateway.sh` and the
//! crate `clippy.toml` reject it).

use std::rc::Rc;

use crosshook_widgets::overlay::{Overlays, ToastSpec};
use gpui::{App, Task};

use crate::bridge::LocalFuture;

/// Why a link was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkOpenError {
    /// The link is not on the allow-list; nothing was sent to the desktop.
    NotAllowed,
    /// No xdg-desktop-portal, or no OpenURI in its backend.
    PortalUnavailable,
    /// The portal answered with an error.
    Failed,
}

impl LinkOpenError {
    /// Fixed toast title; never echoes the link.
    pub fn title(self) -> &'static str {
        match self {
            Self::NotAllowed => "This link cannot be opened",
            Self::PortalUnavailable => "Cannot open links",
            Self::Failed => "The link could not be opened",
        }
    }

    /// Fixed toast body.
    pub fn body(self) -> &'static str {
        match self {
            Self::NotAllowed => {
                "CrossHook only opens secure links to a short list of trusted sites."
            }
            Self::PortalUnavailable => {
                "The system link handler (xdg-desktop-portal) is not available."
            }
            Self::Failed => "The system link handler reported an error.",
        }
    }
}

/// The link backend views use: the portal through the bridge in the app
/// (`bridge::PortalLinks`), a fake in tests.
pub trait ExternalLinks: 'static {
    /// Checks `url` against the allow-list and opens it. A user who cancels
    /// the desktop's own confirmation is not an error. Any chooser the
    /// desktop shows is parented to the focused window (`cx` reads it).
    fn open(&self, url: String, cx: &mut App) -> LocalFuture<Result<(), LinkOpenError>>;
}

/// Opens `url`, showing an error toast when it is refused or fails. Keep the
/// returned task, or detach it.
pub fn open_link(
    links: Rc<dyn ExternalLinks>,
    overlays: &Overlays,
    url: impl Into<String>,
    cx: &mut App,
) -> Task<()> {
    let open = links.open(url.into(), cx);
    let overlays = overlays.downgrade();
    cx.spawn(async move |cx| {
        if let Err(error) = open.await {
            cx.update(|cx| {
                if let Some(overlays) = overlays.upgrade() {
                    overlays.toast(ToastSpec::error(error.title()).body(error.body()), cx);
                }
            });
        }
    })
}
