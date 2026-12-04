//! Hero Detail's tabs and the Launch options tab inside the shell (M3-08):
//! tab and sub-tab picks as history locations, focus on entering the tab,
//! B and Escape one level up, and the launch flow's advisories for the
//! Offline sub-tab.
//!
//! - **History.** A Hero tab or launch options sub-tab the user picks is
//!   pushed as a [`HeroLocation`]; Back and Forward walk them. Leaving Hero
//!   (its Back button, Escape, B on the tab strip) skips every tab entry of
//!   the game in one step ([`Navigation::BackBy`]).
//! - **Focus.** Entering the Launch options tab from outside its strip (a
//!   card's Launch, the Overview's jump buttons, Enter or A on its tab, Back
//!   and Forward) focuses the sub-tab strip; moving along the Hero strip keeps
//!   focus there. B or Escape inside the tab returns to the Hero strip.

use std::rc::Rc;

use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::launch::options::LaunchSubTab;
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::Zone;
use crosshook_widgets::overlay::Overlays;
use gpui::{App, Context, Entity, Window};

use super::Shell;
use crate::screens::hero::{self, HeroHost, HeroScreen};
use crate::screens::nag_board::NagBoard;
use crate::shell::history::{HeroLocation, Navigation, RouteState, Viewport};
use crate::shell::Route;

/// Fills the launch options host with the shell's overlays, announcer and nag
/// board, and routes sub-tab picks through the history.
pub(super) fn wire_host(
    mut host: HeroHost,
    overlays: &Overlays,
    announcer: &Announcer,
    nags: Option<&Entity<NagBoard>>,
    cx: &mut Context<Shell>,
) -> HeroHost {
    if let Some(options) = host.launch_options.as_mut() {
        options.overlays = Some(overlays.clone());
        options.announcer = Some(Rc::new(announcer.clone()));
        options.nags = nags.cloned();
        let shell = cx.weak_entity();
        options.on_select = Some(Rc::new(move |tab, window, cx| {
            let shell = shell.clone();
            // Deferred: the pick runs inside the sub-tabs' update.
            window.defer(cx, move |window, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.navigate_to_launch_sub_tab(tab, window, cx);
                    })
                    .ok();
            });
        }));
    }
    host
}

/// Routes the Hero's tab picks through the history.
pub(super) fn route_tabs(screen: &Entity<HeroScreen>, cx: &mut Context<Shell>) {
    let shell = cx.weak_entity();
    screen.update(cx, |screen, _| {
        screen.set_tab_router(Rc::new(move |tab, window, cx| {
            let shell = shell.clone();
            // Deferred: the pick runs inside the hero's update.
            window.defer(cx, move |window, cx| {
                shell
                    .update(cx, |shell, cx| shell.navigate_to_hero_tab(tab, window, cx))
                    .ok();
            });
        }));
    });
}

impl Shell {
    /// A Hero tab pick as a history location.
    pub fn navigate_to_hero_tab(
        &mut self,
        tab: HeroTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((mut destination, location)) = self.hero_destination(cx) else {
            return;
        };
        if location.tab == tab {
            return;
        }
        destination.hero = Some(HeroLocation::new(location.profile, tab));
        self.navigate_to(destination, window, cx);
    }

    /// A launch options sub-tab pick as a history location.
    pub fn navigate_to_launch_sub_tab(
        &mut self,
        sub_tab: LaunchSubTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((mut destination, location)) = self.hero_destination(cx) else {
            return;
        };
        if location.tab != HeroTab::LaunchOptions {
            return;
        }
        destination.hero = Some(
            HeroLocation::new(location.profile, HeroTab::LaunchOptions).with_launch_tab(sub_tab),
        );
        self.navigate_to(destination, window, cx);
    }

    /// The current Hero location as a new destination at the page's scroll
    /// offset, with its location; `None` while Hero is hidden. The tab is the
    /// shown one: Launch and a cancelled handoff switch tabs without a
    /// history entry, and the entry only learns that on departure.
    fn hero_destination(&self, cx: &App) -> Option<(RouteState<Route>, HeroLocation)> {
        let hero = self.hero_page(cx)?;
        let mut destination = self.route_state().clone();
        let mut location = destination.hero.clone()?;
        if let Some(shown) = hero.read(cx).view_model().tab() {
            if shown != location.tab {
                location = HeroLocation::new(location.profile, shown);
            }
        }
        destination.viewport = Viewport {
            scroll_y: f32::from(hero.read(cx).scroll_handle().offset().y),
            selection: None,
        };
        Some((destination, location))
    }

    /// Records the shown sub-tab in the departing entry.
    pub(super) fn capture_launch_sub_tab(&mut self, hero: &Entity<HeroScreen>, cx: &App) {
        let screen = hero.read(cx);
        let Some(options) = screen.launch_options() else {
            return;
        };
        let options = options.read(cx);
        let shown = options
            .profile()
            .is_some_and(|p| Some(p.name.as_str()) == screen.view_model().active_profile());
        if let (true, Some(selected)) = (shown, options.selected()) {
            self.history
                .reduce(Navigation::RememberLaunchSubTab(selected));
        }
    }

    /// Shows a restored location's sub-tab (or drops a waiting one) and
    /// focuses the restored Hero tab: the sub-tab strip when entering Launch
    /// options from outside the Hero strip.
    pub(super) fn restore_hero_tab_and_focus(
        &mut self,
        hero: &Entity<HeroScreen>,
        location: &HeroLocation,
        from_strip: bool,
        cx: &mut Context<Self>,
    ) {
        let (options, active) = {
            let screen = hero.read(cx);
            (
                screen.launch_options().cloned(),
                screen
                    .view_model()
                    .active_profile()
                    .unwrap_or_default()
                    .to_owned(),
            )
        };
        if let Some(options) = options {
            let sub_tab = location
                .launch_tab
                .filter(|_| location.tab == HeroTab::LaunchOptions);
            options.update(cx, |options, cx| options.restore_tab(&active, sub_tab, cx));
        }
        if location.tab == HeroTab::LaunchOptions && !from_strip {
            self.request_launch_options_focus();
        } else {
            self.request_focus(hero::selected_tab_focus_id(hero.read(cx)));
        }
    }

    /// Whether focus is on the Hero tab strip.
    pub(super) fn focus_on_hero_strip(&self) -> bool {
        self.focus
            .zones()
            .focused()
            .and_then(|id| id.as_str().strip_prefix(hero::TABS_PREFIX))
            .is_some_and(|rest| rest.starts_with('.'))
    }

    /// B or Escape inside the Launch options tab: back to the Hero strip.
    /// `false` when focus is elsewhere.
    pub(super) fn launch_options_up(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(hero) = self.hero_page(cx).cloned() else {
            return false;
        };
        if hero.read(cx).view_model().tab() != Some(HeroTab::LaunchOptions) {
            return false;
        }
        let inside = self.focus.zones().zone() == Zone::Content
            && self
                .focus
                .zones()
                .focused()
                .is_some_and(|id| !id.as_str().starts_with("hero."));
        if !inside {
            return false;
        }
        if let Some(id) = hero::selected_tab_focus_id(hero.read(cx)) {
            self.focus.focus_and_reveal(&id, window, cx);
            cx.notify();
        }
        true
    }

    /// Leaves Hero for the entry before its game's tab entries, or the
    /// Library when history has none.
    pub(super) fn leave_hero(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = self
            .route_state()
            .hero
            .as_ref()
            .map(|location| location.profile.clone());
        let steps = self.history.back_steps_to(|entry| {
            entry.hero.as_ref().map(|location| &location.profile) != game.as_ref()
        });
        match steps {
            Some(steps) => self.apply_navigation(Navigation::BackBy(steps), window, cx),
            None => self.redirect_to(self.library_destination(cx), window, cx),
        }
    }

    /// Closing the window waits for pending writes of the Hero's launch
    /// options, then of its mounted profile editor; a failed or conflicting
    /// write keeps the window open on its chip. gpui keeps one close handler
    /// per window, so this one covers both.
    pub(super) fn install_close_guard(&self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        let handle = window.window_handle();
        window.on_window_should_close(cx, move |_, cx| {
            let Some(hero) = shell.upgrade().and_then(|s| s.read(cx).hero.clone()) else {
                return true;
            };
            if hero.read(cx).history_writing(cx) {
                return false;
            }
            let options = hero.read(cx).launch_options().cloned();
            let editor = hero
                .read(cx)
                .profile_workspace()
                .map(|workspace| workspace.read(cx).editor().clone());
            let editor_pending = editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).has_unsaved_changes());
            if options.is_none() && !editor_pending {
                return true;
            }
            tracing::info!("window close waits for pending launch option and profile edits");
            let close: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                handle
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            });
            let after_options = Rc::new(move |settled: bool, cx: &mut App| {
                if !settled {
                    return;
                }
                let (editor, close) = (editor.clone(), close.clone());
                // Deferred: the settle can answer at once, inside an update.
                cx.defer(move |cx| match editor {
                    Some(editor) if editor.read(cx).has_unsaved_changes() => {
                        editor.update(cx, |editor, cx| {
                            editor.settle_then(cx, move |_, saved, cx| {
                                if saved {
                                    cx.defer(move |cx| close(cx));
                                }
                            });
                        });
                    }
                    _ => close(cx),
                });
            });
            match options {
                Some(options) => {
                    options.update(cx, |options, cx| options.settle_then(after_options, cx));
                }
                None => after_options(true, cx),
            }
            false
        });
    }
}
