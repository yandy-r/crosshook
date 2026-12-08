//! [`ShellHost`]: what the shell needs from outside the view, and its callback types.

use std::rc::Rc;

use crosshook_widgets::icons::PadLayout;
use gpui::{App, SharedString};

use super::super::layout::{LayoutLimits, LayoutPrefs};
use super::launch::ShellLaunchHost;
use crate::bridge::ClassicTarget;
use crate::screens::discover::DiscoverHost;
use crate::screens::hero::HeroHost;
use crate::screens::install::InstallHost;
use crate::screens::library::LibraryHost;
use crate::screens::nag_board::NagBoardHost;
use crate::screens::onboarding::OnboardingHost;
use crate::screens::proton_manager::ProtonManagerHost;
use crate::screens::settings::SettingsHost;

/// Persists a layout change (the bridge coalesces and writes it off the UI thread).
pub type PersistLayout = Rc<dyn Fn(LayoutPrefs)>;
/// Starts the Classic handoff at a page (or the Library); the callback gets a message to show if it fails.
pub type OpenClassic =
    Rc<dyn Fn(Option<ClassicTarget>, &mut App, Box<dyn FnOnce(String, &mut App)>)>;

/// What the shell needs from outside the view.
#[derive(Clone)]
pub struct ShellHost {
    /// The layout `settings.toml` held at startup.
    pub prefs: LayoutPrefs,
    pub limits: LayoutLimits,
    pub persist: PersistLayout,
    pub open_classic: OpenClassic,
    /// One line about the running preview (renderer and adapter), shown by the console.
    pub detail: SharedString,
    /// The Library page's link to the app. `None` (tests of the shell alone) keeps the
    /// unported placeholder on the Library route.
    pub library: Option<LibraryHost>,
    /// Hero Detail's link to the app. `None` keeps the Library's "not in the native preview"
    /// toast for its detail actions (and needs `library`).
    pub hero: Option<HeroHost>,
    /// The launch flows and the console's link to the app. `None` (tests of the shell alone)
    /// keeps the Launch button's "not in the native preview" toast.
    pub launch: Option<ShellLaunchHost>,
    /// The Settings page's link to the app. `None` keeps the unported
    /// placeholder on the Settings route.
    pub settings: Option<SettingsHost>,
    /// The Proton Manager page's link to the app. `None` (tests of the shell alone) keeps the
    /// unported placeholder on its route. The page is built on its first visit.
    pub proton_manager: Option<ProtonManagerHost>,
    /// The Community route's native connection to the tap service.
    pub community: Option<Rc<crate::bridge::community::AppCommunity>>,
    /// The Compatibility page's link to the app. `None` (tests of the shell alone) keeps the
    /// unported placeholder on its route. The page is built on its first visit.
    pub compatibility: Option<crate::screens::compatibility::CompatibilityHost>,
    /// The Discover page's link to the app. `None` keeps the unported
    /// placeholder on its route. The page is built on its first visit.
    pub discover: Option<DiscoverHost>,
    /// The Host Tools page's link to the app. `None` keeps the unported
    /// placeholder on its route. The page is built on its first visit.
    pub host_tools: Option<crate::screens::host_tools::HostToolsHost>,
    /// The Health dashboard's link to the app. `None` keeps the unported
    /// placeholder on its route. The page is built on its first visit.
    pub health: Option<crate::screens::health::HealthHost>,
    /// The Install & Run page's link to the app. `None` keeps the unported
    /// placeholder on its route. The page is built on its first visit.
    pub install: Option<InstallHost>,
    /// The onboarding wizard's link to the app: opens on a fresh install, from the Library's Add
    /// game and from Settings > General. `None` (tests of the shell alone) leaves Add game
    /// disabled and hides the Settings row.
    pub onboarding: Option<OnboardingHost>,
    /// Whether neither single-instance guard protects this process (the startup report's
    /// `degraded.instance_unguarded`): the shell shows its dismissible warning while this
    /// is true (YAN-1939, Classic's `InstanceGuardBanner` parity).
    pub instance_unguarded: bool,
    /// The nag registry's link to the app (YAN-904). `None` (tests of the shell alone) shows
    /// no nag or platform banner.
    pub nags: Option<NagBoardHost>,
    /// Collections for the sidebar (YAN-800). `None` hides user collections.
    pub collections: Option<Rc<dyn crate::bridge::CollectionsPort>>,
    /// The initial layout mode, shared with the theme. The application attaches the reader
    /// after construction; tests can attach a synthetic input source.
    pub controller_mode: bool,
    /// Whose button glyphs the controller prompt legend shows (the Deck's on a Steam Deck).
    pub pad_layout: PadLayout,
}
