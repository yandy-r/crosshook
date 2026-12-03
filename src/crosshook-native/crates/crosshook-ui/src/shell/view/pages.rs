//! The shell's pages: the accessors for the page drawn on each route and the builders of the
//! pages created on their route's first visit.

use gpui::{AppContext as _, Context, Entity, Window};

use super::super::route::Route;
use super::Shell;
use crate::screens::discover::DiscoverScreen;
use crate::screens::install::InstallScreen;
use crate::screens::library::LibraryScreen;
use crate::screens::proton_manager::ProtonManagerScreen;
use crate::screens::settings::SettingsScreen;

impl Shell {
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
    pub(super) fn ensure_discover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn ensure_proton_manager(&mut self, cx: &mut Context<Self>) {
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
    pub(super) fn ensure_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            Route::Compatibility => self.host.compatibility.is_some(),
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
}
