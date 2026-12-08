//! [`Shell::new`]: builds the shell and wires its pages, flows and the nag board together.

use std::rc::Rc;

use crosshook_view_model::settings::ControllerChoice;
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::Overlays;
use gpui::{AppContext as _, Context, ScrollHandle, Window};

use super::super::history::{NavHistory, RouteState};
use super::super::route::Route;
use super::{
    collections, community, hero, hero_launch, launch, nags, onboarding, Shell, ShellHost,
};
use crate::screens::hero::HeroScreen;
use crate::screens::library::LibraryScreen;
use crate::screens::settings::SettingsScreen;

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
            compatibility: None,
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
}
