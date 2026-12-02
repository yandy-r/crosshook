//! [`install_host`]: the native Install & Run screen over the bootstrapped app.

use std::rc::Rc;

use gpui::App;

use crate::bridge::{PortalFileChooser, Session};
use crate::platform::clipboard::SystemClipboard;
use crate::screens::install::InstallHost;

use super::AppInstall;

/// Builds the production Install & Run host. The file chooser is the shared
/// XDG portal adapter (including typed-path fallback); no UI code calls app or
/// core directly.
pub fn install_host(session: &Session, cx: &App) -> InstallHost {
    InstallHost {
        run: Rc::new(AppInstall::new(session)),
        chooser: Rc::new(PortalFileChooser::new(session, cx)),
        clipboard: Rc::new(SystemClipboard),
    }
}
