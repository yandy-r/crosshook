//! Hero Detail navigation, focus restoration and screen events.

use std::rc::Rc;

use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::library::{LibraryIntent, LoadState, ProfileCard};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::ToastSpec;
use gpui::{App, Context, Entity, WeakEntity, Window};

use super::Shell;
use crate::bridge::ClassicTarget;
use crate::screens::hero::{self, HeroContext, HeroEvent, HeroScreen};
use crate::screens::library::{DetailTab, OpenDetailFn};
use crate::shell::history::{HeroLocation, RouteState};
use crate::shell::Route;

/// Frames a pending focus request waits for its control to be drawn before it is dropped.
const FOCUS_ATTEMPTS: u8 = 3;

/// A focus request applied once its control has been drawn.
#[derive(Debug, Clone)]
pub(super) struct PendingFocus {
    id: FocusId,
    attempts: u8,
}

/// The Library's `open_detail` callback: opens Hero Detail in this shell.
pub(super) fn open_detail_fn(shell: WeakEntity<Shell>) -> OpenDetailFn {
    Rc::new(move |name, tab, window, cx| {
        let name = name.to_owned();
        shell
            .update(cx, |shell, cx| shell.open_hero(&name, tab, window, cx))
            .ok();
    })
}

impl Shell {
    /// The Hero Detail screen when it is shown: on the Library route with a game open.
    pub(crate) fn hero_page(&self, cx: &App) -> Option<&Entity<HeroScreen>> {
        self.library_page()?;
        self.hero
            .as_ref()
            .filter(|hero| hero.read(cx).view_model().is_open())
    }

    /// The Hero Detail screen (tests).
    pub fn hero(&self) -> Option<&Entity<HeroScreen>> {
        self.hero.as_ref()
    }

    /// Opens Hero Detail for library card `name`: the card becomes the Library's selection (so
    /// Back returns to it) and the shown tab gets focus once drawn.
    fn open_hero(
        &mut self,
        name: &str,
        tab: DetailTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(hero) = &self.hero else {
            return;
        };
        let Some(card) = self.hero_card(name, cx) else {
            tracing::warn!("hero detail requested for a profile not in the library");
            return;
        };
        let tab = match tab {
            DetailTab::Overview => hero
                .read(cx)
                .view_model()
                .remembered_tab(name)
                .unwrap_or_default(),
            DetailTab::Profiles => HeroTab::Profiles,
            DetailTab::LaunchOptions => HeroTab::LaunchOptions,
        };
        if let Some(library) = &self.library {
            library.update(cx, |screen, cx| {
                screen.send(LibraryIntent::Select(Some(card.name.clone())), cx);
            });
        }
        let mut destination = RouteState::page(Route::Library);
        destination.hero = Some(HeroLocation {
            profile: card.name,
            tab,
        });
        self.navigate_to(destination, window, cx);
    }

    pub(super) fn hero_card(&self, name: &str, cx: &App) -> Option<ProfileCard> {
        self.library
            .as_ref()?
            .read(cx)
            .view_model()
            .same_game_profiles(name)
            .into_iter()
            .find(|card| card.name == name)
            .cloned()
    }

    /// Closes Hero Detail when its game left the library (deleted or renamed) once the Library
    /// has loaded, with a toast. Runs from `render`, deferred out of the frame.
    pub(super) fn close_hero_if_gone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(hero), Some(library)) = (&self.hero, &self.library) else {
            return;
        };
        let Some(game) = hero.read(cx).view_model().game().map(str::to_owned) else {
            return;
        };
        let library = library.read(cx).view_model();
        let gone = library.load_state() == LoadState::Loaded
            && library.same_game_profiles(&game).is_empty();
        if !gone {
            return;
        }
        cx.defer_in(window, move |shell, window, cx| {
            let still_open = shell
                .hero
                .as_ref()
                .is_some_and(|h| h.read(cx).view_model().game() == Some(game.as_str()));
            if still_open && shell.hero_page(cx).is_some() {
                shell.redirect_to(shell.library_destination(cx), window, cx);
                let mut spec = ToastSpec::info("This game is no longer in the library");
                spec.body = Some(format!("{game} was renamed or deleted."));
                shell.overlays.toast(spec, cx);
            }
        });
    }

    /// The Hero Back button and Escape can still close the page if its Library entry has aged out.
    pub(super) fn exit_hero(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.hero_page(cx).is_none() {
            return false;
        }
        if self.history.can_go_back() {
            self.go_back(window, cx);
        } else {
            self.redirect_to(self.library_destination(cx), window, cx);
        }
        true
    }

    /// What the Library and the shell own, for drawing the hero.
    pub(crate) fn hero_context(&self, cx: &App) -> HeroContext {
        let mut ctx = HeroContext {
            launch: self.launch.clone(),
            handoff_pending: self.handoff_pending,
            handoff_error: self.handoff_error.clone(),
            ..HeroContext::default()
        };
        let (Some(hero), Some(library)) = (&self.hero, &self.library) else {
            return ctx;
        };
        let vm = hero.read(cx).view_model();
        let library = library.read(cx).view_model();
        if let Some(game) = vm.game() {
            ctx.profiles = library
                .same_game_profiles(game)
                .into_iter()
                .cloned()
                .collect();
            ctx.card = ctx.profiles.iter().find(|c| c.name == game).cloned();
        }
        ctx.running = vm.active_profile().is_some_and(|p| library.is_running(p));
        ctx.favorites_available = library.favorites_available();
        ctx
    }

    pub(super) fn on_hero_event(
        &mut self,
        _: &Entity<HeroScreen>,
        event: &HeroEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            HeroEvent::BackRequested => {
                self.exit_hero(window, cx);
            }
            HeroEvent::Launch { profile } => self.launch_from_hero(profile, cx),
            HeroEvent::OpenInClassic { tab, profile } => {
                let target = ClassicTarget {
                    profile: profile.clone(),
                    tab: *tab,
                };
                self.open_classic(Some(target), cx);
            }
            HeroEvent::TabCycled => {
                let on_strip = self
                    .focus
                    .zones()
                    .focused()
                    .and_then(|id| id.as_str().strip_prefix(hero::TABS_PREFIX))
                    .is_some_and(|rest| rest.starts_with('.'));
                if on_strip {
                    let id = self
                        .hero
                        .as_ref()
                        .and_then(|h| hero::selected_tab_focus_id(h.read(cx)));
                    self.request_focus(id);
                    cx.notify();
                }
            }
            HeroEvent::Notice(notice) => {
                let title = crosshook_widgets::text::one_line(&notice.title(), 120);
                let spec = if notice.is_error() {
                    ToastSpec::error(title)
                } else {
                    ToastSpec::success(title)
                };
                self.overlays.toast(spec, cx);
            }
            HeroEvent::ToggleFavorite(game) => {
                if let Some(library) = &self.library {
                    let game = game.clone();
                    library.update(cx, |screen, cx| {
                        screen.send(LibraryIntent::ToggleFavorite(game), cx);
                    });
                }
            }
        }
    }

    /// Focuses `id` once it is drawn (within [`FOCUS_ATTEMPTS`] frames).
    pub(super) fn request_focus(&mut self, id: Option<FocusId>) {
        self.pending_focus = id.map(|id| PendingFocus {
            id,
            attempts: FOCUS_ATTEMPTS,
        });
    }

    /// Applies the pending focus request against the last drawn frame. Call before
    /// `FocusLayer::begin_frame`, which clears the registry for the new frame.
    pub(super) fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut pending) = self.pending_focus.take() else {
            return;
        };
        // Reveals too: a reopened hero keeps its scroll offset, which may hide the tab strip.
        if self.focus.focus_and_reveal(&pending.id, window, cx) {
            return;
        }
        pending.attempts = pending.attempts.saturating_sub(1);
        if pending.attempts > 0 {
            self.pending_focus = Some(pending);
            window.refresh();
        }
    }
}
