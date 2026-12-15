//! The shell's pages: the accessors for the page drawn on each route and the builders of the
//! pages created on their route's first visit.

use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, AppContext as _, Context, Entity, Window};

use super::super::route::Route;
use super::Shell;
use crate::screens::discover::DiscoverScreen;
use crate::screens::install::InstallScreen;
use crate::screens::library::LibraryScreen;
use crate::screens::proton_manager::ProtonManagerScreen;
use crate::screens::settings::SettingsScreen;

impl Shell {
    /// The current route's page, built on its first visit, with its controls registered in the
    /// shell's focus layer.
    pub(super) fn build_page(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.route() {
            Route::Library => {
                let screen = self.library.clone();
                crate::screens::library::build(&screen, &mut self.focus, window, cx)
            }
            Route::Settings => {
                let screen = self.settings.clone();
                crate::screens::settings::build(&screen, &mut self.focus, window, cx)
            }
            Route::ProtonManager => {
                let screen = self.proton_manager_screen(cx);
                let scroll = screen.read(cx).scroll_handle().clone();
                self.focus.track_scroll(&scroll, |id| {
                    id.as_str()
                        .starts_with(crate::screens::proton_manager::FOCUS_PREFIX)
                });
                crate::screens::proton_manager::build(&screen, &mut self.focus, window, cx)
            }
            Route::Install => {
                let screen = self.install_screen(window, cx);
                let scroll = screen.read(cx).scroll_handle().clone();
                self.focus.track_scroll(&scroll, |id| {
                    id.as_str()
                        .starts_with(crate::screens::install::FOCUS_PREFIX)
                });
                crate::screens::install::build(&screen, &mut self.focus, window, cx)
            }
            Route::Discover => {
                let screen = self.discover_screen(window, cx);
                let scroll = screen.read(cx).scroll_handle().clone();
                self.focus.track_scroll(&scroll, |id| {
                    id.as_str()
                        .starts_with(crate::screens::discover::FOCUS_PREFIX)
                });
                crate::screens::discover::build(&screen, &mut self.focus, window, cx)
            }
            Route::Community => self.build_community(theme, window, cx),
            Route::HostTools => self.build_host_tools(window, cx),
            Route::Health => self.build_health(theme, window, cx),
            Route::Compatibility => self.build_compatibility(theme, window, cx),
        }
    }

    /// The Library page, when it is the current route.
    pub(crate) fn library_page(&self) -> Option<&Entity<LibraryScreen>> {
        (self.route() == Route::Library).then_some(&self.library)
    }

    /// The Settings page, when it is the current route.
    pub(crate) fn settings_page(&self) -> Option<&Entity<SettingsScreen>> {
        (self.route() == Route::Settings).then_some(&self.settings)
    }

    /// The Settings page (tests).
    pub fn settings(&self) -> &Entity<SettingsScreen> {
        &self.settings
    }

    /// The Discover page, once built (tests).
    #[cfg(test)]
    pub(crate) fn discover(&self) -> Option<&Entity<DiscoverScreen>> {
        self.discover.as_ref()
    }

    /// The Discover page, built the first time its route is shown.
    pub(super) fn discover_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<DiscoverScreen> {
        if let Some(screen) = &self.discover {
            return screen.clone();
        }
        let host = self.host.discover.clone();
        let overlays = self.overlays.clone();
        let screen = cx.new(|cx| DiscoverScreen::new(host, overlays, window, cx));
        cx.observe(&screen, |shell, _, cx| {
            if shell.route() == Route::Discover {
                cx.notify();
            }
        })
        .detach();
        self.discover = Some(screen.clone());
        screen
    }

    /// The Proton Manager page, built the first time its route is shown (its mount reads the
    /// catalog).
    pub(super) fn proton_manager_screen(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Entity<ProtonManagerScreen> {
        if let Some(screen) = &self.proton_manager {
            return screen.clone();
        }
        let host = self.host.proton_manager.clone();
        let overlays = self.overlays.clone();
        let screen = cx.new(|cx| ProtonManagerScreen::new(host, overlays, cx));
        cx.observe(&screen, |_, _, cx| cx.notify()).detach();
        self.proton_manager = Some(screen.clone());
        screen
    }

    /// Builds the Install & Run page the first time its route is shown.
    pub(super) fn ensure_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Install || self.install_route_seen {
            return;
        }
        let built_off_route = self.install.is_some();
        let screen = self.install_screen(window, cx);
        self.install_route_seen = true;
        if built_off_route {
            // Its Proton discovery ran when Community built it; refresh
            // for the first visit of the page itself.
            screen.update(cx, |screen, cx| {
                screen.reload_proton(crate::screens::install::Flow::Install, cx);
            });
        } else {
            // The navigation that showed the route ran before the page
            // existed, so its tab restore found nothing: apply it now, or
            // the page opens on Install while history records another tab.
            let tab = self.route_state().install_tab;
            screen.update(cx, |screen, cx| screen.restore_tab(tab, cx));
        }
    }

    /// The Install & Run screen, built on first use: its route, or the
    /// Community page's Lutris import, which drives the same Lutris flow
    /// on the shared overlays.
    pub(super) fn install_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InstallScreen> {
        if let Some(screen) = &self.install {
            return screen.clone();
        }
        let host = self.host.install.clone();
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
        screen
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
