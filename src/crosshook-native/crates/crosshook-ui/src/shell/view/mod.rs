//! [`Shell`]: the main window's root view. It owns the route, the navigation history, the
//! focus layer, the persisted layout, the cached [`ShellLayout`] and the controller input
//! source, whose intents it dispatches as the equivalent keyboard input (`gamepad`).
//!
//! The shell never calls the app: persistence and the Classic handoff come in through
//! [`ShellHost`], which `crate::app` fills from the bridge and tests fill with fakes.

mod assist;
#[cfg(test)]
mod assist_tests;
#[cfg(test)]
mod bench_focus_tests;
mod chrome;
#[cfg(test)]
mod chrome_a11y_tests;
mod close_guard;
pub(crate) mod collections;
mod community;
mod construct;
mod compatibility;
mod gamepad;
#[cfg(test)]
mod gamepad_tests;
mod health;
mod hero;
mod hero_launch;
mod host;
mod host_tools;
mod launch;
mod nags;
#[cfg(all(test, feature = "test-support"))]
mod nags_launch_tests;
#[cfg(all(test, feature = "test-support"))]
mod nags_tests;
mod navigation;
mod notifications;
mod onboarding;
mod pages;
mod palette;
#[cfg(test)]
mod palette_tests;
mod panels;
#[cfg(all(test, feature = "test-support"))]
mod prefix_deps_tests;
mod render;
mod reveal;
#[cfg(all(test, feature = "test-support"))]
mod route_sweep_tests;
mod sizing;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use crosshook_view_model::navigation::prompts::PromptContext;
use crosshook_view_model::settings::ControllerChoice;
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::{FocusId, FocusLayer, Nav, Zone};
use crosshook_widgets::overlay::Overlays;
use gpui::{Bounds, Context, Entity, Pixels, ScrollHandle, SharedString, WeakEntity, Window};

use super::history::NavHistory;
use super::layout::{LayoutPrefs, Regions, ShellLayout};
use super::route::Route;
use crate::bridge::ClassicTarget;
use crate::screens::compatibility::CompatibilityScreen;
use crate::screens::console::Console;
use crate::screens::discover::DiscoverScreen;
use crate::screens::hero::HeroScreen;
use crate::screens::install::InstallScreen;
use crate::screens::launch::flow::LaunchFlow;
use crate::screens::library::LibraryScreen;
use crate::screens::nag_board::NagBoard;
use crate::screens::proton_manager::ProtonManagerScreen;
use crate::screens::settings::SettingsScreen;

use gamepad::GamepadLink;

pub use assist::{LEGEND_HEIGHT, SKIP_LINK_ID, SKIP_LINK_LABEL};
pub use host::{OpenClassic, PersistLayout, ShellHost};
pub use launch::ShellLaunchHost;
pub use onboarding::{NoticeClosed, StartupNotice, SETUP_ALREADY_RUNNING};

/// Focus id of the main control of an unported page ("Open in Classic UI"): the route table's
/// constant, the declared default focus of every route the native UI does not have yet.
pub use super::route::OPEN_CLASSIC_ID;

/// Which edge is being dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DragKind {
    Inspector,
    Drawer,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    kind: DragKind,
    /// Pointer position along the drag axis when it started, in window pixels.
    origin: f32,
    /// The preference value when it started, in logical pixels.
    start: u32,
}

/// Regions measured during prepaint, by name (tests compare them with the pure layout).
pub(crate) type RegionProbe = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

/// The navigation shell.
pub struct Shell {
    focus: FocusLayer,
    /// The window's modals, menus, popovers, toasts and tooltip; its stack drives the focus
    /// layer's modal scopes.
    overlays: Overlays,
    /// The window's live regions; screens announce through it.
    announcer: Announcer,
    history: NavHistory<Route>,
    host: ShellHost,
    prefs: LayoutPrefs,
    palette: palette::Palette,
    notifications: notifications::Notifications,
    /// The structure for the last [`LayoutKey`]; rebuilt only when it, the route's inspector or
    /// the collapse preference changes.
    layout: Option<ShellLayout>,
    /// How many times the structure was rebuilt.
    relayouts: u64,
    drag: Option<Drag>,
    /// The last frame's regions and UI scale: drags and keyboard steps start from the drawn
    /// size, which may be smaller than the stored one.
    drawn: Option<(Regions, f32)>,
    sidebar_scroll: ScrollHandle,
    page_scroll: ScrollHandle,
    /// The unguarded-instance warning was dismissed this session (runtime-only;
    /// a restart shows it again, like Classic's `sessionStorage` flag).
    instance_warning_dismissed: bool,
    handoff_error: Option<SharedString>,
    handoff_pending: bool,
    me: WeakEntity<Shell>,
    /// When the current route switch started, logged once the frame that draws it is done.
    switch_started: Option<Instant>,
    probe: Option<RegionProbe>,
    /// The Library page, created at startup (it is the home route).
    library: Option<Entity<LibraryScreen>>,
    /// Built on the first visit to its route (its mount reads the catalog).
    proton_manager: Option<Entity<ProtonManagerScreen>>,
    /// Built lazily when the Community route is first shown.
    community: Option<Entity<crate::screens::community::BrowseScreen>>,
    community_import: community::ImportFlow,
    community_export: Option<Entity<crate::screens::community::ExportPicker>>,
    /// Built on the first visit to Compatibility (its mount reads the trainer reports).
    compatibility: Option<Entity<CompatibilityScreen>>,
    /// Built on the first visit to Discover (its mount reads settings).
    discover: Option<Entity<DiscoverScreen>>,
    /// Built on the first visit to Host Tools (its mount reads the snapshot).
    host_tools: Option<Entity<crate::screens::host_tools::HostToolsScreen>>,
    /// Built on the first visit to Health (its mount reads the cached snapshots).
    health: Option<Entity<crate::screens::health::HealthScreen>>,
    /// Built on the first visit to Install & Run (its mount discovers Proton).
    install: Option<Entity<InstallScreen>>,
    /// Whether the Install route has been shown since the screen was built
    /// (the Community Lutris import can build it off-route).
    install_route_seen: bool,
    /// Hero Detail, created with the Library when its host is given.
    hero: Option<Entity<HeroScreen>>,
    /// A control to focus once it is drawn (entering or leaving Hero Detail).
    pending_focus: Option<hero::PendingFocus>,
    /// A profile the install review just saved: its Hero page opens once
    /// the Library lists it (event-driven, from the Library's observer; never
    /// polled). Cleared by a user navigation.
    pending_open: Option<String>,
    /// The console drawer's sessions and output.
    console: Entity<Console>,
    /// The launch flows, when the launch host was given.
    launch: Option<Entity<LaunchFlow>>,
    /// The Settings page, created at startup with the Library.
    settings: Option<Entity<SettingsScreen>>,
    /// The onboarding wizard and its first-run state, when the onboarding host was given.
    onboarding: Option<onboarding::Onboarding>,
    /// The shell's one nag board (YAN-904), created at startup when its host was given; the
    /// Library draws its banners and Settings › General resets through it.
    nags: Option<Entity<NagBoard>>,
    /// Whether the controller reader should run (startup resolution,
    /// then the Settings page's live choice).
    gamepad_on: bool,
    controller_choice: ControllerChoice,
    /// The controller source, when one was started or attached.
    gamepad: Option<GamepadLink>,
    /// The prompt legend's context in the last frame; `None` when no legend was drawn.
    legend: Option<PromptContext>,
    /// Sidebar collections (YAN-800): rows and the create/edit dialog.
    collections: collections::State,
    /// Last Library collections revision the sidebar has reflected.
    library_collections_seen: u64,
}

impl Shell {
    /// The currently shown polite message (route, launch and info-toast announcement tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn polite_announcement(&self, cx: &gpui::App) -> Option<String> {
        self.announcer
            .current(crosshook_widgets::overlay::Politeness::Polite, cx)
            .map(|message| message.text)
    }

    /// Moves focus to the control `id` (tests and the bench probe). False when it is not drawn
    /// or not focusable.
    pub(crate) fn focus_control(
        &mut self,
        id: &FocusId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let done = self.focus.focus(id, window, cx);
        cx.notify();
        done
    }

    /// Moves focus to the control `id` and scrolls it into view (the bench probes). False when
    /// it is not drawn or not focusable.
    pub(crate) fn reveal_control(
        &mut self,
        id: &FocusId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let done = self.focus.focus_and_reveal(id, window, cx);
        cx.notify();
        done
    }

    /// The page body's rectangle as last drawn (tests).
    #[cfg(test)]
    pub(crate) fn drawn_body(&self) -> Option<super::layout::Rect> {
        self.drawn.map(|(regions, _)| regions.body)
    }

    /// The prompt legend's context as last drawn; `None` outside controller mode.
    pub fn drawn_legend(&self) -> Option<PromptContext> {
        self.legend
    }

    /// The Library page (tests and later panes).
    pub fn library(&self) -> Option<&Entity<LibraryScreen>> {
        self.library.as_ref()
    }

    pub fn route(&self) -> Route {
        self.history.current().route
    }

    pub fn history(&self) -> &NavHistory<Route> {
        &self.history
    }

    pub fn prefs(&self) -> LayoutPrefs {
        self.prefs
    }

    pub fn focus(&self) -> &FocusLayer {
        &self.focus
    }

    /// The window's overlay host: pages open modals, menus and toasts through it.
    pub fn overlays(&self) -> &Overlays {
        &self.overlays
    }

    /// How many times the layout structure was rebuilt (a resize inside a bucket adds none).
    pub fn relayouts(&self) -> u64 {
        self.relayouts
    }

    /// The current layout structure (after the first frame).
    pub fn layout(&self) -> Option<ShellLayout> {
        self.layout
    }

    /// Records every region's bounds during prepaint.
    #[cfg(test)]
    pub(crate) fn set_probe(&mut self, probe: RegionProbe) {
        self.probe = Some(probe);
    }

    /// Focuses the route's declared default control (its gamepad contract), or the first
    /// control of the zone it is declared in.
    pub fn skip_to_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let contract = self.route().info().gamepad;
        let entry = FocusId::from(contract.default_focus);
        if !self.focus.focus_and_reveal(&entry, window, cx) {
            // Bounded: with no reachable control in that zone, cycling never lands there.
            for _ in 0..Zone::CYCLE.len() {
                if self.focus.zones().zone() == contract.default_zone
                    || self.focus.navigate(Nav::NextZone, window, cx).is_none()
                {
                    break;
                }
            }
        }
        cx.notify();
    }

    /// The unguarded-instance warning shows: this process is unguarded and
    /// the user has not dismissed the warning this session.
    pub fn instance_warning_visible(&self) -> bool {
        self.host.instance_unguarded && !self.instance_warning_dismissed
    }

    /// Dismisses the unguarded-instance warning for this session only.
    pub fn dismiss_instance_warning(&mut self, cx: &mut Context<Self>) {
        self.instance_warning_dismissed = true;
        cx.notify();
    }

    /// Hands the instance to Classic, which opens at `target`; shows the reason if that fails.
    fn open_classic(&mut self, target: Option<ClassicTarget>, cx: &mut Context<Self>) {
        if self.handoff_pending {
            return;
        }
        self.handoff_pending = true;
        self.handoff_error = None;
        let me = self.me.clone();
        (self.host.open_classic)(
            target,
            cx,
            // Deferred, so a host that fails synchronously cannot re-enter this update.
            Box::new(move |message, cx| {
                cx.defer(move |cx| {
                    me.update(cx, |shell, cx| {
                        shell.handoff_pending = false;
                        shell.navigation_failed(message.clone(), cx);
                        shell.handoff_error = Some(message.into());
                        cx.notify();
                    })
                    .ok();
                });
            }),
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_scale_tests;
