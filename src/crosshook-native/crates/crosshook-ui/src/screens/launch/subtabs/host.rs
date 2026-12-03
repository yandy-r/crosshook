//! What the host hands [`super::LaunchSubTabs`]: its service seams
//! ([`LaunchOptionsHost`]) and the shown profile ([`LaunchProfile`]).

use std::rc::Rc;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::overlay::{Announcer, Overlays};

use crate::bridge::{LaunchOptionsPort, ProtonDbPort};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;

/// What the launch options sub-tabs need from the host.
#[derive(Clone)]
pub struct LaunchOptionsHost {
    /// The service calls of the ported tabs.
    pub port: Rc<dyn LaunchOptionsPort>,
    /// Where Steam Options' Copy and MangoHud's "Copy install command" write
    /// (the shell's `SystemClipboard`).
    pub clipboard: Rc<dyn Clipboard>,
    /// Speaks the chip's status (the window's `a11y::Announcer`); `None` is silent.
    pub announcer: Option<Rc<dyn Announcer>>,
    /// The window's overlays: the Environment tab's conflict prompt, the
    /// argument tooltips and the Copy toast.
    pub overlays: Option<Overlays>,
    /// The ProtonDB calls of the Environment tab's guidance card; `None`
    /// hides the card.
    pub protondb: Option<Rc<dyn ProtonDbPort>>,
    /// Opens "Open in ProtonDB" and MangoHud's "Open docs" (the shell's
    /// portal links).
    pub links: Option<Rc<dyn ExternalLinks>>,
}

/// The shown profile as the host knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchProfile {
    /// Saved profile name.
    pub name: String,
    /// Its launch method, which decides the visible tabs.
    pub method: LaunchMethod,
    /// The trainer host path of its launch request; blank without a trainer.
    pub trainer_host_path: String,
    /// Its Steam App ID; blank without one (no ProtonDB guidance).
    pub steam_app_id: String,
    /// The trainer version the health metadata records, if any.
    pub trainer_version: Option<String>,
}
