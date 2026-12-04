//! What the host hands [`super::LaunchSubTabs`]: its service seams
//! ([`LaunchOptionsHost`]) and the shown profile ([`LaunchProfile`]).

use std::rc::Rc;

use crosshook_view_model::launch::options::LaunchSubTab;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::overlay::{Announcer, Overlays};

use gpui::{App, Entity, Window};

use crate::bridge::{LaunchOptionsPort, ProtonDbPort};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;
use crate::screens::nag_board::NagBoard;

/// Routes a sub-tab the user picked through the shell's navigation history.
pub type SelectSubTabFn = Rc<dyn Fn(LaunchSubTab, &mut Window, &mut App)>;

/// What the launch options sub-tabs need from the host.
#[derive(Clone)]
pub struct LaunchOptionsHost {
    /// The service calls of the ported tabs.
    pub port: Rc<dyn LaunchOptionsPort>,
    /// Where Steam Options' Copy and the "Copy install command" actions write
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
    /// Opens "Open in ProtonDB" and MangoHud's and gamescope's "Open docs"
    /// (the shell's portal links).
    pub links: Option<Rc<dyn ExternalLinks>>,
    /// The shell's nag board (the launch flow's `nags()`): its platform
    /// facts say whether the session runs inside gamescope, for the
    /// Gamescope tab's warning. Read only; `None` never warns.
    pub nags: Option<Entity<NagBoard>>,
    /// Takes a sub-tab the user picks (M3-08): the shell pushes it as a
    /// history location and shows it with
    /// [`super::LaunchSubTabs::restore_tab`]. `None` selects in place.
    pub on_select: Option<SelectSubTabFn>,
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
    /// Whether the profile has a Steam App ID, including one outside the active method.
    pub has_steam_app_id: bool,
    /// The trainer version the health metadata records, if any.
    pub trainer_version: Option<String>,
}
