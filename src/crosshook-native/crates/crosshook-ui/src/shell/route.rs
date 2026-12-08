//! The [`Route`] enum and its registration table: one [`RouteInfo`] per route, the single source
//! of truth for the sidebar, the header, the page banner, the focus zones a route offers and its
//! gamepad contract (default focus and B, see [`GamepadRouteContract`]).
//!
//! The text matches Classic's `routeMetadata.ts`, so both UIs name and describe pages the same
//! way while Classic ships.

use crosshook_widgets::focus::{RouteKey, Zone};
use crosshook_widgets::icons::Icon;

/// Focus id of the main control of an unported page ("Open in Classic UI"): the declared default
/// focus of every route the native UI does not have yet.
pub const OPEN_CLASSIC_ID: &str = "page.open-classic";

/// A top-level page. The order of [`Route::ALL`] is the sidebar order (Settings is drawn in the
/// sidebar footer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    Library,
    Install,
    Health,
    HostTools,
    ProtonManager,
    Community,
    Discover,
    Compatibility,
    Settings,
}

/// A titled group of routes in the full sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSection {
    Game,
    Setup,
    Dashboards,
    Community,
    /// Drawn in the sidebar footer, without a heading.
    Footer,
}

impl SidebarSection {
    /// The sections in sidebar order.
    pub const ALL: [SidebarSection; 5] = [
        SidebarSection::Game,
        SidebarSection::Setup,
        SidebarSection::Dashboards,
        SidebarSection::Community,
        SidebarSection::Footer,
    ];

    /// The section heading, or `None` for the footer.
    pub fn heading(self) -> Option<&'static str> {
        match self {
            SidebarSection::Game => Some("Game"),
            SidebarSection::Setup => Some("Setup"),
            SidebarSection::Dashboards => Some("Dashboards"),
            SidebarSection::Community => Some("Community"),
            SidebarSection::Footer => None,
        }
    }
}

/// What gamepad B does once every overlay is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadBackBehavior {
    /// B outside the content zone returns focus to the content zone first (its remembered item,
    /// else its default, else its first item); B at the content root goes back in the route
    /// history. The shell's current behavior, made explicit.
    ContentThenHistory,
}

/// The gamepad contract of a route: where focus lands when the route has no valid memory, and
/// what B does. The shell registers the default with its focus layer at runtime; nothing here is
/// persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GamepadRouteContract {
    /// The focus id that `default_zone` lands on when it has no valid remembered item. It must
    /// be drawn in that zone; a missing or disabled target falls back to the zone's first item.
    pub default_focus: &'static str,
    /// The zone `default_focus` is drawn in: one of the route's zones, never a modal zone.
    pub default_zone: Zone,
    /// What B does once every overlay is closed.
    pub back: GamepadBackBehavior,
}

/// What the shell needs to know about a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteInfo {
    /// Stable identifier: focus memory key, focus id suffix and log field. Matches Classic's
    /// route string.
    pub id: &'static str,
    /// Sidebar label and header title.
    pub nav_label: &'static str,
    pub section: SidebarSection,
    pub nav_icon: Icon,
    /// Banner eyebrow, title, summary and illustration (decorative).
    pub eyebrow: &'static str,
    pub banner_title: &'static str,
    pub summary: &'static str,
    pub art: Icon,
    /// The focus zones the route draws, in F6 order: the zone contract M1-23 builds on.
    pub zones: &'static [Zone],
    /// Whether the native UI has this page. Unported routes show the "Open in Classic UI"
    /// placeholder (so does a ported page whose host the shell was not given).
    pub ported: bool,
    /// The default focus and B behavior (see [`GamepadRouteContract`]).
    pub gamepad: GamepadRouteContract,
}

impl RouteInfo {
    /// Whether the route shows the inspector rail.
    pub fn has_inspector(&self) -> bool {
        self.zones.contains(&Zone::Inspector)
    }
}

const WITH_INSPECTOR: &[Zone] = &[Zone::Sidebar, Zone::Content, Zone::Inspector];
const NO_INSPECTOR: &[Zone] = &[Zone::Sidebar, Zone::Content];

/// The contract of every route the native UI does not have yet: the page's Classic button, and
/// B going back from the content root. A ported route declares its own.
const UNPORTED: GamepadRouteContract = GamepadRouteContract {
    default_focus: OPEN_CLASSIC_ID,
    default_zone: Zone::Content,
    back: GamepadBackBehavior::ContentThenHistory,
};

/// Library's safe native entry point, independent of whether any cards are loaded.
const LIBRARY_GAMEPAD: GamepadRouteContract = GamepadRouteContract {
    default_focus: "library.search",
    ..UNPORTED
};

/// Install & Run opens on the profile name, the first field of its Install
/// tab (the initial tab); the other tabs fall back to the strip's first tab.
const INSTALL_GAMEPAD: GamepadRouteContract = GamepadRouteContract {
    default_focus: "install.game.profile_name",
    ..UNPORTED
};

/// Proton Manager's entry point: the "All providers" chip, drawn once the providers load.
const PROTON_MANAGER_GAMEPAD: GamepadRouteContract = GamepadRouteContract {
    default_focus: "proton-manager.provider.all",
    ..UNPORTED
};

impl Route {
    pub const ALL: [Route; 9] = [
        Route::Library,
        Route::Install,
        Route::Health,
        Route::HostTools,
        Route::ProtonManager,
        Route::Community,
        Route::Discover,
        Route::Compatibility,
        Route::Settings,
    ];

    /// The route the shell opens on.
    pub const HOME: Route = Route::Library;

    /// The registration entry.
    pub const fn info(self) -> &'static RouteInfo {
        match self {
            Route::Library => &LIBRARY,
            Route::Install => &INSTALL,
            Route::Health => &HEALTH,
            Route::HostTools => &HOST_TOOLS,
            Route::ProtonManager => &PROTON_MANAGER,
            Route::Community => &COMMUNITY,
            Route::Discover => &DISCOVER,
            Route::Compatibility => &COMPATIBILITY,
            Route::Settings => &SETTINGS,
        }
    }

    /// The focus memory key of this route.
    pub fn key(self) -> RouteKey {
        RouteKey::new(self.info().id)
    }

    /// The routes of `section`, in sidebar order.
    pub fn in_section(section: SidebarSection) -> impl Iterator<Item = Route> {
        Route::ALL
            .into_iter()
            .filter(move |route| route.info().section == section)
    }
}

/// Checks the zone and gamepad contract of `route`, panicking with the route named on the first
/// violation. Every [`Route::ALL`] entry must pass; a ported route (M2+) runs it in its own
/// tests too.
///
/// - `route` is registered exactly once in [`Route::ALL`];
/// - its zones are nonempty, unique, base zones only, in [`Zone::CYCLE`] order, and begin with
///   the sidebar and the content;
/// - its default focus id is nonempty, and its zone is one of the route's zones and not modal;
/// - [`GamepadBackBehavior::ContentThenHistory`] declares the content zone;
/// - a ported route does not keep the "Open in Classic UI" button as its default focus.
///
/// This proves the table, not the drawing: whether each default is drawn and reachable on its
/// route is an integration check (the shell's headless tests).
pub fn assert_zone_contract(route: Route) {
    assert_eq!(
        Route::ALL.iter().filter(|r| **r == route).count(),
        1,
        "{route:?} is registered exactly once"
    );
    assert_info_contract(route.info());
}

/// The contract checks on one registration entry; failures name its id.
fn assert_info_contract(info: &RouteInfo) {
    let id = info.id;
    let zones = info.zones;
    assert!(!zones.is_empty(), "{id}: declares its zones");
    let cycle_position = |zone: Zone| Zone::CYCLE.iter().position(|cycle| *cycle == zone);
    for (i, zone) in zones.iter().enumerate() {
        assert!(
            cycle_position(*zone).is_some(),
            "{id}: {zone:?} is a base zone"
        );
        for before in &zones[..i] {
            assert_ne!(before, zone, "{id}: {zone:?} is declared once");
            assert!(
                cycle_position(*before) < cycle_position(*zone),
                "{id}: zones are in F6 order"
            );
        }
    }
    assert!(
        zones.starts_with(&[Zone::Sidebar, Zone::Content]),
        "{id}: begins with the sidebar and the content"
    );
    let gamepad = info.gamepad;
    assert!(
        !gamepad.default_focus.is_empty(),
        "{id}: declares a default focus"
    );
    assert!(
        zones.contains(&gamepad.default_zone) && !gamepad.default_zone.is_modal(),
        "{id}: the default zone {:?} is a declared base zone",
        gamepad.default_zone
    );
    if gamepad.back == GamepadBackBehavior::ContentThenHistory {
        assert!(
            zones.contains(&Zone::Content),
            "{id}: ContentThenHistory needs the content zone"
        );
    }
    if info.ported {
        assert_ne!(
            gamepad.default_focus, OPEN_CLASSIC_ID,
            "{id}: a ported route does not default to the Classic button"
        );
    }
}

const LIBRARY: RouteInfo = RouteInfo {
    id: "library",
    nav_label: "Library",
    section: SidebarSection::Game,
    nav_icon: Icon::LayoutGrid,
    eyebrow: "Game",
    banner_title: "Library",
    summary: "Browse your saved profiles, favorites, and launch shortcuts in one place.",
    art: Icon::ArtLibrary,
    zones: WITH_INSPECTOR,
    ported: true,
    gamepad: LIBRARY_GAMEPAD,
};

const INSTALL: RouteInfo = RouteInfo {
    id: "install",
    nav_label: "Install & Run",
    section: SidebarSection::Setup,
    nav_icon: Icon::Download,
    eyebrow: "Setup",
    banner_title: "Install & Run",
    summary: "Install games, apply updates, or run an arbitrary Windows EXE or MSI without \
              committing it to a profile.",
    art: Icon::ArtInstall,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: INSTALL_GAMEPAD,
};

const HEALTH: RouteInfo = RouteInfo {
    id: "health",
    nav_label: "Health",
    section: SidebarSection::Dashboards,
    nav_icon: Icon::HeartPulse,
    eyebrow: "Dashboards",
    banner_title: "Health",
    summary: "Validate profiles, review issues, and track launch health across your library.",
    art: Icon::ArtHealthDashboard,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: GamepadRouteContract {
        default_focus: crate::screens::health::RECHECK_ALL_ID,
        ..UNPORTED
    },
};

const HOST_TOOLS: RouteInfo = RouteInfo {
    id: "host-tools",
    nav_label: "Host Tools",
    section: SidebarSection::Dashboards,
    nav_icon: Icon::Wrench,
    eyebrow: "Dashboards",
    banner_title: "Host Tools",
    summary: "Inspect detected host tools, capability state, and install guidance for \
              everything CrossHook delegates to your host.",
    art: Icon::ArtHostTools,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: GamepadRouteContract {
        default_focus: "host-tools.refresh",
        ..UNPORTED
    },
};

const PROTON_MANAGER: RouteInfo = RouteInfo {
    id: "proton-manager",
    nav_label: "Proton Manager",
    section: SidebarSection::Dashboards,
    nav_icon: Icon::HardDriveDownload,
    eyebrow: "Dashboards",
    banner_title: "Proton Manager",
    summary: "Download, install, and manage Proton compatibility tool versions for your Steam \
              library.",
    art: Icon::ArtProtonManager,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: PROTON_MANAGER_GAMEPAD,
};

const COMMUNITY: RouteInfo = RouteInfo {
    id: "community",
    nav_label: "Browse",
    section: SidebarSection::Community,
    nav_icon: Icon::Globe,
    eyebrow: "Community",
    banner_title: "Browse",
    summary: "Browse shared profiles and manage their sources.",
    art: Icon::ArtCommunity,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: GamepadRouteContract {
        default_focus: "community.search",
        ..UNPORTED
    },
};

/// Discover's entry point: the catalog search input.
const DISCOVER_GAMEPAD: GamepadRouteContract = GamepadRouteContract {
    default_focus: "discover.search",
    ..UNPORTED
};

const DISCOVER: RouteInfo = RouteInfo {
    id: "discover",
    nav_label: "Discover",
    section: SidebarSection::Community,
    nav_icon: Icon::Compass,
    eyebrow: "Community",
    banner_title: "Discover",
    summary: "Search community trainer sources linked from CrossHook (external sites only).",
    art: Icon::ArtDiscover,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: DISCOVER_GAMEPAD,
};

/// Compatibility's entry point: the first tab.
const COMPATIBILITY_GAMEPAD: GamepadRouteContract = GamepadRouteContract {
    default_focus: "compatibility.tab.0",
    ..UNPORTED
};

const COMPATIBILITY: RouteInfo = RouteInfo {
    id: "compatibility",
    nav_label: "Compatibility",
    section: SidebarSection::Community,
    nav_icon: Icon::ShieldCheck,
    eyebrow: "Community",
    banner_title: "Compatibility",
    summary: "Inspect trainer compatibility data and manage Proton installs.",
    art: Icon::ArtCompatibility,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: COMPATIBILITY_GAMEPAD,
};

/// Settings' entry point: its first section's nav entry.
const SETTINGS_GAMEPAD: GamepadRouteContract = GamepadRouteContract {
    default_focus: "settings.nav.general",
    ..UNPORTED
};

const SETTINGS: RouteInfo = RouteInfo {
    id: "settings",
    nav_label: "Settings",
    section: SidebarSection::Footer,
    nav_icon: Icon::Settings,
    eyebrow: "App",
    banner_title: "Settings",
    summary: "Startup behavior, storage paths, integrations, and recent file history.",
    art: Icon::ArtSettings,
    zones: NO_INSPECTOR,
    ported: true,
    gamepad: SETTINGS_GAMEPAD,
};

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_route_is_registered_once_with_a_unique_id() {
        let ids: HashSet<_> = Route::ALL.iter().map(|r| r.info().id).collect();
        assert_eq!(ids.len(), Route::ALL.len());
        let arts: HashSet<_> = Route::ALL.iter().map(|r| r.info().art).collect();
        assert_eq!(arts.len(), Route::ALL.len(), "one banner per route");
    }

    #[test]
    fn every_route_is_in_exactly_one_sidebar_section() {
        let listed: Vec<_> = SidebarSection::ALL
            .into_iter()
            .flat_map(Route::in_section)
            .collect();
        assert_eq!(listed.len(), Route::ALL.len());
        assert_eq!(listed.first(), Some(&Route::HOME));
        assert_eq!(listed.last(), Some(&Route::Settings));
    }

    #[test]
    fn every_route_passes_its_zone_and_gamepad_contract() {
        for route in Route::ALL {
            assert_zone_contract(route);
        }
        assert!(Route::Library.info().has_inspector());
        assert!(!Route::Settings.info().has_inspector());
    }

    #[test]
    fn every_unported_route_shares_the_classic_button_contract() {
        for route in Route::ALL.into_iter().filter(|route| !route.info().ported) {
            assert_eq!(route.info().gamepad, UNPORTED, "{route:?}");
        }
        assert_eq!(UNPORTED.default_focus, OPEN_CLASSIC_ID);
        assert_eq!(UNPORTED.default_zone, Zone::Content);
        assert_eq!(UNPORTED.back, GamepadBackBehavior::ContentThenHistory);
        assert_eq!(LIBRARY_GAMEPAD.default_focus, "library.search");
        assert_eq!(LIBRARY_GAMEPAD.default_zone, Zone::Content);
    }

    #[test]
    fn the_shared_classic_button_id_keeps_its_value() {
        assert_eq!(OPEN_CLASSIC_ID, "page.open-classic");
        // The view keeps its own spelling until the shell wires the contract.
        assert_eq!(OPEN_CLASSIC_ID, crate::shell::view::OPEN_CLASSIC_ID);
    }

    /// A copy of the Library entry with `zones`, `ported` and the gamepad contract replaced. The
    /// contract is pinned to [`UNPORTED`] so the fixture does not track Library's own default.
    fn entry(zones: &'static [Zone], ported: bool) -> RouteInfo {
        RouteInfo {
            zones,
            ported,
            gamepad: UNPORTED,
            ..*Route::Library.info()
        }
    }

    #[test]
    #[should_panic(expected = "zones are in F6 order")]
    fn the_contract_rejects_zones_out_of_f6_order() {
        assert_info_contract(&entry(&[Zone::Content, Zone::Sidebar], false));
    }

    #[test]
    #[should_panic(expected = "is declared once")]
    fn the_contract_rejects_a_duplicated_zone() {
        assert_info_contract(&entry(
            &[Zone::Sidebar, Zone::Content, Zone::Content],
            false,
        ));
    }

    #[test]
    #[should_panic(expected = "is a base zone")]
    fn the_contract_rejects_a_modal_zone() {
        assert_info_contract(&entry(
            &[Zone::Sidebar, Zone::Content, Zone::Overlay],
            false,
        ));
    }

    #[test]
    #[should_panic(expected = "declared base zone")]
    fn the_contract_rejects_a_default_outside_the_declared_zones() {
        let info = RouteInfo {
            gamepad: GamepadRouteContract {
                default_zone: Zone::Inspector,
                ..UNPORTED
            },
            ..entry(&[Zone::Sidebar, Zone::Content], false)
        };
        assert_info_contract(&info);
    }

    #[test]
    #[should_panic(expected = "Classic button")]
    fn the_contract_rejects_a_ported_route_that_still_defaults_to_the_classic_button() {
        assert_info_contract(&entry(NO_INSPECTOR, true));
    }
}
