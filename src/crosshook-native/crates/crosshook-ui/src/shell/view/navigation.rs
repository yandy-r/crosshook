//! Applies navigation effects to the window and captures the state of its screens.

use std::time::Instant;

use crosshook_view_model::hero::{HeroIntent, TabRequest};
use crosshook_view_model::install::InstallTab;
use crosshook_view_model::library::{LibraryFilter, LibraryIntent};
use crosshook_view_model::ViewModel;
use crosshook_widgets::focus::RouteKey;
use gpui::{point, px, App, Context, Window};

use super::{Route, Shell};
use crate::shell::history::{Navigation, NavigationEffect, RouteState, Viewport};

impl Shell {
    /// The current history entry. The visible screen's latest state is captured on departure.
    pub fn route_state(&self) -> &RouteState<Route> {
        self.history.current()
    }

    /// A user navigation to a top-level page (sidebar, palette, link).
    pub fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        let destination = if route == Route::Library {
            self.library_destination(cx)
        } else if route == Route::Settings {
            self.settings_destination(cx)
        } else {
            RouteState::page(route)
        };
        self.navigate_to(destination, window, cx);
    }

    pub(super) fn settings_destination(&self, cx: &App) -> RouteState<Route> {
        let mut route = RouteState::page(Route::Settings);
        if let Some(settings) = &self.settings {
            route.settings_section = Some(settings.read(cx).view_model().section());
        }
        route
    }

    /// A Settings section selection as a history location, so Back and
    /// Forward move between visited sections (M3-06).
    pub fn navigate_to_settings_section(
        &mut self,
        section: crosshook_view_model::settings::SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut destination = RouteState::page(Route::Settings);
        destination.settings_section = Some(section);
        self.navigate_to(destination, window, cx);
    }

    pub(super) fn library_destination(&self, cx: &App) -> RouteState<Route> {
        let mut route = RouteState::page(Route::Library);
        if let Some(library) = &self.library {
            let screen = library.read(cx);
            route.viewport = screen.navigation_viewport();
            route.library_filter = screen.view_model().filter();
        }
        route
    }

    /// An Install & Run tab selection as a history location, so Back and
    /// Forward move between visited tabs.
    pub fn navigate_to_install_tab(
        &mut self,
        tab: InstallTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut destination = RouteState::page(Route::Install);
        destination.install_tab = tab;
        self.navigate_to(destination, window, cx);
    }

    /// A sidebar quick-filter navigation (YAN-2790): the Library with
    /// `filter`, through the shell history so Back returns to the previous
    /// filter state. Re-selecting the active filter on the Library is a
    /// no-op (the history reducer treats it as the same location).
    pub fn navigate_to_library_filter(
        &mut self,
        filter: LibraryFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut destination = self.library_destination(cx);
        destination.hero = None;
        destination.library_filter = filter;
        self.navigate_to(destination, window, cx);
    }

    pub(super) fn navigate_to(
        &mut self,
        destination: RouteState<Route>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_navigation(Navigation::Push(destination), window, cx);
    }

    pub(super) fn redirect_to(
        &mut self,
        destination: RouteState<Route>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_navigation(Navigation::Redirect(destination), window, cx);
    }

    /// Whether history contains a back entry, for command availability.
    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    /// Whether history contains a forward entry, for command availability.
    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    /// Go back, including when invoked by a palette command after it closes.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_navigation(Navigation::Back, window, cx);
    }

    /// Go forward, including when invoked by a palette command after it closes.
    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_navigation(Navigation::Forward, window, cx);
    }

    pub(super) fn history_input_allowed(&self, window: &Window, cx: &App) -> bool {
        self.overlays.depth(cx) == 0
            && self.focus.zones().modal().is_none()
            && !self.focus.text_input_focused(window, cx)
    }

    /// Hands off a departure to the visible workspace while it settles.
    pub(super) fn defer_profile_departure(
        &self,
        cx: &mut Context<Self>,
        resume: impl FnOnce(&mut App) + 'static,
    ) -> bool {
        if self
            .hero_page(cx)
            .is_some_and(|hero| hero.read(cx).history_writing(cx))
        {
            return true;
        }
        let Some(workspace) = self.active_profile_workspace(cx) else {
            return false;
        };
        workspace.update(cx, |workspace, cx| workspace.defer_departure(cx, resume))
    }

    pub(super) fn apply_navigation(
        &mut self,
        intent: Navigation<Route>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Any user navigation cancels a saved profile's pending destination;
        // a later Library refresh must not reopen it somewhere unexpected.
        self.pending_open = None;
        let from_hero = self.hero_page(cx).is_some();
        self.capture_route(cx);
        if !self.history.will_navigate(&intent) {
            return;
        }
        let handle = window.window_handle();
        let weak = cx.weak_entity();
        let after_save = intent.clone();
        if self.defer_profile_departure(cx, move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    weak.update(cx, |shell, cx| {
                        shell.apply_navigation(after_save, window, cx);
                    })
                    .ok();
                })
                .ok();
        }) {
            return;
        }
        if self
            .history
            .reduce(intent)
            .contains(&NavigationEffect::RestoreRoute)
        {
            self.restore_route(from_hero, window, cx);
        }
    }

    fn capture_route(&mut self, cx: &App) {
        let viewport = if let Some(hero) = self.hero_page(cx).cloned() {
            let screen = hero.read(cx);
            let offset = screen.scroll_handle().offset().y;
            if let Some(tab) = screen.view_model().tab() {
                self.history.reduce(Navigation::RememberHeroTab(tab));
            }
            self.capture_launch_sub_tab(&hero, cx);
            Viewport {
                scroll_y: f32::from(offset),
                selection: None,
            }
        } else if let Some(library) = self.library_page() {
            library.read(cx).navigation_viewport()
        } else {
            Viewport {
                scroll_y: f32::from(self.page_scroll.offset().y),
                selection: None,
            }
        };
        self.history.reduce(Navigation::RememberViewport(viewport));
        // The toolbar can change the filter without a history entry; keep
        // the departing entry's filter current so a later Push or Back
        // restores the filter the user actually left (YAN-2790).
        if self.route() == Route::Library {
            if let Some(library) = &self.library {
                let filter = library.read(cx).view_model().filter();
                self.history
                    .reduce(Navigation::RememberLibraryFilter(filter));
            }
        }
        if self.route() == Route::Settings {
            if let Some(settings) = &self.settings {
                let section = settings.read(cx).view_model().section();
                self.history
                    .reduce(Navigation::RememberSettingsSection(section));
            }
        }
        // The Install page's tab is part of its location, like the Settings
        // section: keep the departing entry's tab so Back restores it.
        if self.route() == Route::Install {
            if let Some(install) = &self.install {
                let tab = install.read(cx).tab();
                self.history.reduce(Navigation::RememberInstallTab(tab));
            }
        }
    }

    fn restore_route(&mut self, from_hero: bool, window: &mut Window, cx: &mut Context<Self>) {
        let from_strip = self.focus_on_hero_strip();
        let mut destination = self.route_state().clone();
        let card = destination
            .hero
            .as_ref()
            .and_then(|location| self.hero_card(&location.profile, cx));
        if destination.hero.is_some() && card.is_none() {
            // Keep the filter this Hero location was saved with, not the
            // live one the list may have moved to since (YAN-2790).
            let saved_filter = destination.library_filter;
            destination = self.library_destination(cx);
            destination.library_filter = saved_filter;
            self.history
                .reduce(Navigation::Redirect(destination.clone()));
        }
        let heading = match (&destination.hero, &card) {
            (Some(_), Some(card)) => {
                crosshook_widgets::text::one_line(crate::screens::library::display_name(card), 120)
            }
            _ => destination.route.info().banner_title.to_owned(),
        };
        self.pending_focus = None;
        let viewport = destination.viewport;
        self.page_scroll
            .set_offset(point(px(0.0), px(viewport.scroll_y)));
        if let Some(community) = self.community_page() {
            community.update(cx, crate::screens::community::BrowseScreen::load);
        }
        if let Some(host_tools) = self.host_tools_page() {
            host_tools.update(cx, crate::screens::host_tools::HostToolsScreen::load);
        }
        self.reload_compatibility(cx);

        let filter = destination.library_filter;
        let mut key = destination.route.key();
        if let (Some(hero), Some(location), Some(card)) =
            (self.hero.clone(), destination.hero.clone(), card)
        {
            // Hero covers the list, but the list behind it keeps the
            // filter this location was opened with, and its selection is the
            // restored game: the inspector beside Hero shows and acts on it
            // (YAN-3229), as `open_hero` does.
            if let Some(library) = self.library.clone() {
                library.update(cx, |screen, cx| {
                    screen.send(LibraryIntent::SetFilter(filter), cx);
                    screen.send(LibraryIntent::Select(Some(card.name.clone())), cx);
                });
            }
            let vm = hero.read(cx).view_model();
            let same_game = vm.game() == Some(card.name.as_str());
            let same_tab = vm.tab() == Some(location.tab);
            hero.update(cx, |screen, cx| {
                if !same_game {
                    screen.open(&card, TabRequest::Tab(location.tab), cx);
                } else if !same_tab {
                    screen.send(HeroIntent::SelectTab(location.tab), cx);
                }
                // Rename Undo can change the active profile while Hero is hidden.
                screen.sync_editor(cx);
                screen
                    .scroll_handle()
                    .set_offset(point(px(0.0), px(viewport.scroll_y)));
            });
            key = RouteKey::new("library.hero");
            self.restore_hero_tab_and_focus(&hero, &location, from_strip, cx);
        } else if destination.route == Route::Settings {
            if let Some(section) = destination.settings_section {
                if let Some(settings) = self.settings.clone() {
                    settings.update(cx, |screen, cx| screen.restore_section(section, cx));
                }
            }
        } else if destination.route == Route::Install {
            if let Some(install) = self.install.clone() {
                install.update(cx, |screen, cx| {
                    screen.restore_tab(destination.install_tab, cx);
                });
            }
        } else if destination.route == Route::Library {
            if let Some(hero) = &self.hero {
                hero.update(cx, |screen, cx| screen.send(HeroIntent::Close, cx));
            }
            if let Some(library) = self.library.clone() {
                library.update(cx, |screen, cx| {
                    // Filter first: the restored selection's position and
                    // the visible list both depend on it.
                    screen.send(LibraryIntent::SetFilter(filter), cx);
                    screen.restore_navigation_viewport(&viewport, cx);
                });
                if from_hero {
                    self.request_focus(Some(library.read(cx).items_focus_id()));
                }
            }
        }
        self.switch_started = Some(Instant::now());
        self.handoff_error = None;
        self.focus.set_route(key, window, cx);
        // Navigation, not initial construction, announces the visible level-one heading.
        self.announcer.polite(&heading, cx);
        // A favorite rollback while Hero was hidden skipped its actions bar.
        self.sync_hero_favorite(cx);
        cx.notify();
    }
}
