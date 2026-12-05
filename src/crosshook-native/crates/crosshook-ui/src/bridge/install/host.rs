//! [`install_host`]: the native Install & Run screen over the bootstrapped app.

use std::rc::Rc;

use gpui::App;

use crate::bridge::{PortalFileChooser, Session};
use crate::platform::clipboard::SystemClipboard;
use crate::screens::install::InstallHost;

use super::{AppInstall, AppInstallReview, AppLutris};

/// Builds the production Install & Run host: the Run EXE/MSI, Install and
/// Update ports share one window owner, the review saves through the profile
/// editor port, and the file chooser is the shared XDG portal adapter
/// (including typed-path fallback). No UI code calls app or core directly.
pub fn install_host(session: &Session, cx: &App) -> InstallHost {
    let port = Rc::new(AppInstall::new(session));
    InstallHost {
        run: port.clone(),
        install: port.clone(),
        update: port,
        review: Rc::new(AppInstallReview::new(session)),
        review_editor: Some(super::review_editor_factory(session)),
        lutris: Some(Rc::new(AppLutris::new(session))),
        chooser: Rc::new(PortalFileChooser::new(session, cx)),
        clipboard: Rc::new(SystemClipboard),
        on_tab: None,
        on_saved: None,
    }
}
