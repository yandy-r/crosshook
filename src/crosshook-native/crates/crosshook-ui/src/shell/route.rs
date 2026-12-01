//! The [`Route`] enum and its registration table: one [`RouteInfo`] per route, the single source
//! of truth for the sidebar, the header, the page banner and the focus zones a route offers.
//!
//! The text matches Classic's `routeMetadata.ts`, so both UIs name and describe pages the same
//! way while Classic ships.

use crosshook_widgets::focus::{RouteKey, Zone};
use crosshook_widgets::icons::Icon;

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
}

impl RouteInfo {
    /// Whether the route shows the inspector rail.
    pub fn has_inspector(&self) -> bool {
        self.zones.contains(&Zone::Inspector)
    }
}

const WITH_INSPECTOR: &[Zone] = &[Zone::Sidebar, Zone::Content, Zone::Inspector];
const NO_INSPECTOR: &[Zone] = &[Zone::Sidebar, Zone::Content];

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
    ported: false,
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
    ported: false,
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
    ported: false,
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
    ported: false,
};

const COMMUNITY: RouteInfo = RouteInfo {
    id: "community",
    nav_label: "Browse",
    section: SidebarSection::Community,
    nav_icon: Icon::Globe,
    eyebrow: "Community",
    banner_title: "Browse",
    summary: "Search shared profiles from your taps and import them into your library.",
    art: Icon::ArtCommunity,
    zones: NO_INSPECTOR,
    ported: false,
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
    ported: false,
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
    ported: false,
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
    ported: false,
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
    fn zone_contracts_start_with_the_sidebar_and_content() {
        for route in Route::ALL {
            let zones = route.info().zones;
            assert_eq!(&zones[..2], &[Zone::Sidebar, Zone::Content], "{route:?}");
            assert!(zones.iter().all(|z| !z.is_modal()), "{route:?}");
        }
        assert!(Route::Library.info().has_inspector());
        assert!(!Route::Settings.info().has_inspector());
    }
}
