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
mod gamepad;
#[cfg(test)]
mod gamepad_tests;
mod health;
mod hero;
mod hero_launch;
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

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use crosshook_view_model::navigation::prompts::PromptContext;
use crosshook_view_model::settings::ControllerChoice;
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::{FocusId, FocusLayer, Nav, Zone};
use crosshook_widgets::icons::PadLayout;
use crosshook_widgets::overlay::Overlays;
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Pixels, ScrollHandle, SharedString, WeakEntity,
    Window,
};

use super::history::{NavHistory, RouteState};
use super::layout::{LayoutKey, LayoutLimits, LayoutPrefs, Regions, ShellLayout};
use super::route::Route;
use crate::bridge::ClassicTarget;
use crate::screens::console::Console;
use crate::screens::discover::{DiscoverHost, DiscoverScreen};
use crate::screens::hero::{HeroHost, HeroScreen};
use crate::screens::install::{InstallHost, InstallScreen};
use crate::screens::launch::flow::LaunchFlow;
use crate::screens::library::{LibraryHost, LibraryScreen};
use crate::screens::nag_board::{NagBoard, NagBoardHost};
use crate::screens::onboarding::OnboardingHost;
use crate::screens::proton_manager::{ProtonManagerHost, ProtonManagerScreen};
use crate::screens::settings::{SettingsHost, SettingsScreen};

use gamepad::GamepadLink;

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

pub use assist::{LEGEND_HEIGHT, SKIP_LINK_ID, SKIP_LINK_LABEL};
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
    /// The shell on the home route with `host`'s layout (clamped to its limits).
    ///
    /// Every route's gamepad contract is registered before the first draw.
    pub fn new(host: ShellHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let controller_mode = host.controller_mode;
        let prefs = host.limits.clamp(host.prefs);
        // Toasts and alerts are spoken through the window's live regions (M1-51).
        let announcer = Announcer::new(cx);
        // Toggles of expandable controls are spoken too: AT-SPI maps no expanded state (YAN-3231).
        crosshook_widgets::a11y::install_expanded_announcer(&announcer, cx);
        let overlays = Overlays::new(cx).with_announcer(announcer.clone(), cx);
        overlays.attach(window, cx, |shell: &mut Shell| &mut shell.focus);
        let onboarding = onboarding::Onboarding::create(&host);
        let open_wizard = onboarding
            .is_some()
            .then(|| onboarding::open_wizard_fn(cx.weak_entity()));
        let mut library_host = host.library.clone();
        if let (Some(library), Some(open)) = (library_host.as_mut(), open_wizard.clone()) {
            library.add_game = Some(open);
        }
        // Before Hero (its launch options read the gamescope session flag) and the
        // Settings page (it resets the dismissed tips through the board).
        let nags = nags::create(&host, &overlays, cx);
        let hero = match (library_host.as_mut(), host.hero.clone()) {
            (Some(library), Some(hero_host)) => {
                let hero_host =
                    hero_launch::wire_host(hero_host, &overlays, &announcer, nags.as_ref(), cx);
                let screen = cx.new(|cx| HeroScreen::new(hero_host, cx));
                screen.update(cx, |hero, cx| {
                    hero.set_overlays(overlays.clone(), cx);
                });
                hero_launch::route_tabs(&screen, cx);
                let factory = library.crud.clone();
                cx.observe_in(&screen, window, move |shell, screen, window, cx| {
                    shell.sync_hero_editor(&screen, factory.as_ref(), window, cx);
                    cx.notify();
                })
                .detach();
                cx.subscribe_in(&screen, window, Self::on_hero_event)
                    .detach();
                library.open_detail = Some(hero::open_detail_fn(cx.entity().downgrade()));
                Some(screen)
            }
            _ => None,
        };
        let library = library_host.map(|library| {
            let overlays = overlays.clone();
            let speaker: Rc<dyn crosshook_widgets::overlay::Announcer> = Rc::new(announcer.clone());
            let screen = cx.new(|cx| {
                let mut screen = LibraryScreen::new(library, overlays, window, cx);
                screen.set_announcer(speaker);
                screen
            });
            // `observe_in`: a saved install profile opens its page from here,
            // once the Library lists it, which needs the window.
            cx.observe_in(&screen, window, |shell, screen, window, cx| {
                shell.sync_hero_favorite(cx);
                shell.open_pending_profile(window, cx);
                let revision = screen.read(cx).collections_revision();
                if revision != shell.library_collections_seen {
                    shell.library_collections_seen = revision;
                    shell.reload_collections(cx);
                }
                shell.rejoin_collection_members(cx);
                cx.notify();
            })
            .detach();
            screen
        });
        let settings = host.settings.clone().map(|mut settings_host| {
            if open_wizard.is_some() {
                settings_host.setup_wizard = open_wizard;
            }
            let shell = cx.weak_entity();
            settings_host.on_section = Some(Rc::new(move |section, window, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.navigate_to_settings_section(section, window, cx);
                    })
                    .ok();
            }));
            let overlays = overlays.clone();
            let nags = nags.clone();
            cx.new(|cx| {
                let screen = SettingsScreen::new(settings_host, overlays, window, cx);
                match nags {
                    Some(board) => screen.with_nags(board, cx),
                    None => screen,
                }
            })
        });
        // The Install page reports its tab (a history push) and the profiles
        // its review saves (opened once the Library lists them).
        let mut install_host = host.install.clone();
        if let Some(install) = install_host.as_mut() {
            let shell = cx.weak_entity();
            install.on_tab = Some(Rc::new(move |tab, window, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.navigate_to_install_tab(tab, window, cx);
                    })
                    .ok();
            }));
            if hero.is_some() {
                let shell = cx.weak_entity();
                let window_handle = window.window_handle();
                install.on_saved = Some(Rc::new(move |name, cx| {
                    let shell = shell.clone();
                    window_handle
                        .update(cx, |_, window, cx| {
                            shell
                                .update(cx, |shell, cx| {
                                    shell.record_saved_profile(name, window, cx);
                                })
                                .ok();
                        })
                        .ok();
                }));
            }
        }
        // The board exists before the launch flows, which draw the launch area's banners from it.
        let (console, launch) =
            launch::create(&host, &overlays, &announcer, &hero, nags.as_ref(), cx);
        let mut focus = FocusLayer::new(Route::HOME.key(), cx);
        // Where focus lands on each route when its zone has no valid memory there: the route's
        // declared default (memory → default → first item), registered before any route is drawn.
        for route in Route::ALL {
            let contract = route.info().gamepad;
            focus.register_default(
                route.key(),
                contract.default_zone,
                FocusId::from(contract.default_focus),
            );
        }
        let mut host = host;
        host.install = install_host;
        let mut shell = Self {
            focus,
            overlays,
            announcer,
            history: NavHistory::new(RouteState::page(Route::HOME)),
            host,
            prefs,
            palette: Default::default(),
            notifications: Default::default(),
            layout: None,
            relayouts: 0,
            drag: None,
            drawn: None,
            sidebar_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            instance_warning_dismissed: false,
            handoff_error: None,
            handoff_pending: false,
            me: cx.entity().downgrade(),
            switch_started: None,
            probe: None,
            library,
            proton_manager: None,
            community: None,
            community_import: community::ImportFlow::default(),
            community_export: None,
            discover: None,
            host_tools: None,
            health: None,
            install: None,
            install_route_seen: false,
            hero,
            pending_focus: None,
            pending_open: None,
            console,
            launch,
            settings,
            onboarding,
            nags,
            gamepad_on: controller_mode,
            controller_choice: ControllerChoice::Auto,
            gamepad: None,
            legend: None,
            collections: collections::State::new(window, cx),
            library_collections_seen: 0,
        };
        shell.reload_collections(cx);
        shell.start_first_run(window, cx);
        if shell.hero.is_some() {
            shell.install_close_guard(window, cx);
        }
        shell
    }

    /// The page drawn on the current route, when it is ported and its host was given.
    pub(crate) fn library_page(&self) -> Option<&Entity<LibraryScreen>> {
        (self.route() == Route::Library && self.route().info().ported)
            .then_some(self.library.as_ref())
            .flatten()
    }

    /// The Settings page on its route, when ported and hosted.
    pub(crate) fn settings_page(&self) -> Option<&Entity<SettingsScreen>> {
        (self.route() == Route::Settings && self.route().info().ported)
            .then_some(self.settings.as_ref())
            .flatten()
    }

    /// The Settings page (tests).
    pub fn settings(&self) -> Option<&Entity<SettingsScreen>> {
        self.settings.as_ref()
    }

    /// The Proton Manager page, when it is the current route and its host was given.
    pub(crate) fn proton_manager_page(&self) -> Option<&Entity<ProtonManagerScreen>> {
        (self.route() == Route::ProtonManager && self.route().info().ported)
            .then_some(self.proton_manager.as_ref())
            .flatten()
    }

    /// The Install & Run page, when it is the current route and its host was given.
    pub(crate) fn install_page(&self) -> Option<&Entity<InstallScreen>> {
        (self.route() == Route::Install && self.route().info().ported)
            .then_some(self.install.as_ref())
            .flatten()
    }

    /// The Discover page, when it is the current route and its host was given.
    pub(crate) fn discover_page(&self) -> Option<&Entity<DiscoverScreen>> {
        (self.route() == Route::Discover && self.route().info().ported)
            .then_some(self.discover.as_ref())
            .flatten()
    }

    /// The Discover page, once built (tests).
    #[cfg(test)]
    pub(crate) fn discover(&self) -> Option<&Entity<DiscoverScreen>> {
        self.discover.as_ref()
    }

    /// Builds the Discover page the first time its route is shown.
    fn ensure_discover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Discover || self.discover.is_some() {
            return;
        }
        if let Some(host) = self.host.discover.clone() {
            let overlays = self.overlays.clone();
            let screen = cx.new(|cx| DiscoverScreen::new(host, overlays, window, cx));
            cx.observe(&screen, |shell, _, cx| {
                if shell.route() == Route::Discover {
                    cx.notify();
                }
            })
            .detach();
            self.discover = Some(screen);
        }
    }

    /// Builds the Proton Manager page the first time its route is shown.
    fn ensure_proton_manager(&mut self, cx: &mut Context<Self>) {
        if self.route() != Route::ProtonManager || self.proton_manager.is_some() {
            return;
        }
        if let Some(host) = self.host.proton_manager.clone() {
            let overlays = self.overlays.clone();
            let screen = cx.new(|cx| ProtonManagerScreen::new(host, overlays, cx));
            cx.observe(&screen, |_, _, cx| cx.notify()).detach();
            self.proton_manager = Some(screen);
        }
    }

    /// Builds the Install & Run page the first time its route is shown.
    fn ensure_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Install || self.install_route_seen {
            return;
        }
        let built_off_route = self.install.is_some();
        if let Some(screen) = self.install_screen(window, cx) {
            self.install_route_seen = true;
            if built_off_route {
                // Its Proton discovery ran when Community built it; refresh
                // for the first visit of the page itself.
                screen.update(cx, |screen, cx| {
                    screen.reload_proton(crate::screens::install::Flow::Install, cx);
                });
            }
        }
    }

    /// The Install & Run screen, built on first use: its route, or the
    /// Community page's Lutris import, which drives the same Lutris flow
    /// on the shared overlays (Classic opens it from Community).
    pub(super) fn install_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<InstallScreen>> {
        if let Some(screen) = &self.install {
            return Some(screen.clone());
        }
        let host = self.host.install.clone()?;
        let overlays = self.overlays.clone();
        let screen = cx.new(|cx| InstallScreen::new(host, overlays, window, cx));
        cx.observe(&screen, |shell, screen, cx| {
            // Community draws the Lutris button and outcome from it too, and
            // an open Lutris modal repaints on any route.
            let lutris_active = screen.read(cx).lutris_model().stage()
                != crosshook_view_model::install::LutrisImportStage::Idle;
            if lutris_active || matches!(shell.route(), Route::Install | Route::Community) {
                cx.notify();
            }
        })
        .detach();
        self.install = Some(screen.clone());
        Some(screen)
    }

    /// Whether the current route draws its native page (a ported route whose host was given).
    #[cfg(test)]
    pub(crate) fn page_hosted(&self) -> bool {
        match self.route() {
            Route::Library => self.library_page().is_some(),
            Route::ProtonManager => self.host.proton_manager.is_some(),
            Route::Community => self.host.community.is_some(),
            Route::Discover => self.host.discover.is_some(),
            Route::HostTools => self.host.host_tools.is_some() && self.nags.is_some(),
            Route::Health => self.host.health.is_some(),
            Route::Settings => self.settings_page().is_some(),
            Route::Install => self.host.install.is_some(),
            _ => false,
        }
    }

    /// The Proton Manager page, once built (tests).
    #[cfg(test)]
    pub(crate) fn proton_manager(&self) -> Option<&Entity<ProtonManagerScreen>> {
        self.proton_manager.as_ref()
    }

    /// The Install & Run page, once built (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn install(&self) -> Option<&Entity<InstallScreen>> {
        self.install.as_ref()
    }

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

    /// Rebuilds the layout structure if the window size crossed a threshold or the route or
    /// collapse preference changed. Returns the structure for this frame.
    fn ensure_layout(&mut self, viewport: (f32, f32)) -> ShellLayout {
        let key = LayoutKey::from_viewport(viewport.0, viewport.1);
        let route = self.route().info();
        let next = ShellLayout::compute(key, route, self.prefs.sidebar_collapsed);
        match self.layout {
            Some(current) if current == next => current,
            _ => {
                self.relayouts += 1;
                tracing::debug!(bucket = key.bucket.as_str(), ?next, "shell layout");
                self.layout = Some(next);
                next
            }
        }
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

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
        self.persist();
        cx.notify();
    }

    /// Sets the inspector width (logical pixels, clamped). Persists when `commit`.
    fn set_inspector_width(&mut self, width: i64, commit: bool, cx: &mut Context<Self>) {
        let (min, max) = self.host.limits.inspector_width;
        self.prefs.inspector_width = width.clamp(min.into(), max.into()) as u32;
        if commit {
            self.persist();
        }
        cx.notify();
    }

    /// Sets the console drawer height (logical pixels, clamped). Persists when `commit`.
    fn set_drawer_height(&mut self, height: i64, commit: bool, cx: &mut Context<Self>) {
        let (min, max) = self.host.limits.console_drawer_height;
        self.prefs.console_drawer_height = height.clamp(min.into(), max.into()) as u32;
        if commit {
            self.persist();
        }
        cx.notify();
    }

    /// The inspector width or drawer height as drawn in the last frame, in logical pixels
    /// (the stored preference before the first frame).
    fn drawn_size(&self, kind: DragKind) -> u32 {
        let stored = match kind {
            DragKind::Inspector => self.prefs.inspector_width,
            DragKind::Drawer => self.prefs.console_drawer_height,
        };
        let Some((regions, scale)) = self.drawn else {
            return stored;
        };
        let drawn = match kind {
            DragKind::Inspector => regions.inspector.map(|r| r.w),
            DragKind::Drawer => Some(regions.console.h),
        };
        drawn.map_or(stored, |px| (px / scale).round() as u32)
    }

    fn persist(&self) {
        (self.host.persist)(self.prefs);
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
