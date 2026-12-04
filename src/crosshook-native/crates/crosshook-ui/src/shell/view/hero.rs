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
use crate::screens::library::{CrudFactory, DetailTab, OpenDetailFn};
use crate::screens::profiles::workspace::{FavoriteState, ProfileWorkspaceView};
use crate::shell::history::{HeroLocation, Navigation, RouteState};
use crate::shell::Route;
use crosshook_view_model::ViewModel as _;

/// Frames a pending focus request waits for its control to be drawn before it is dropped.
const FOCUS_ATTEMPTS: u8 = 3;

/// What a pending focus request lands on.
#[derive(Debug, Clone)]
enum FocusTarget {
    /// A known control.
    Id(FocusId),
    /// The selected tab of the launch options sub-tab strip, resolved when
    /// drawn (a restored sub-tab is applied once its profile syncs).
    LaunchOptions,
}

/// A focus request applied once its control has been drawn.
#[derive(Debug, Clone)]
pub(super) struct PendingFocus {
    target: FocusTarget,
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

    pub(super) fn active_profile_workspace(
        &self,
        cx: &App,
    ) -> Option<Entity<ProfileWorkspaceView>> {
        self.hero_page(cx)?.read(cx).profile_workspace().cloned()
    }

    pub(super) fn sync_hero_editor(
        &mut self,
        hero: &Entity<HeroScreen>,
        factory: Option<&CrudFactory>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hero_page(cx).is_none()
            || hero.read(cx).view_model().tab() != Some(HeroTab::Profiles)
        {
            return;
        }
        if hero.read(cx).profile_workspace().is_some() {
            hero.update(cx, HeroScreen::sync_editor);
        } else if let Some(factory) = factory {
            let workspace = factory(self.overlays.clone(), window, cx);
            // The shell's close guard (`install_close_guard`) covers this editor.
            cx.observe(&workspace, |shell, _, cx| {
                shell.sync_hero_favorite(cx);
                cx.notify();
            })
            .detach();
            hero.update(cx, |hero, cx| hero.install_profile_workspace(workspace, cx));
        }
        self.sync_hero_favorite(cx);
    }

    /// Pushes the Library's favorite flag for the profile open in the Hero editor to its
    /// actions bar. Runs when the Library, the Hero or the workspace changes; a no-op when
    /// the shown state is already current.
    pub(super) fn sync_hero_favorite(&self, cx: &mut App) {
        let Some(workspace) = self.active_profile_workspace(cx) else {
            return;
        };
        let Some(library) = &self.library else {
            return;
        };
        let open = workspace
            .read(cx)
            .editor()
            .read(cx)
            .editor()
            .saved_name()
            .map(str::to_owned);
        let available = library.read(cx).view_model().favorites_available();
        let state = open
            .and_then(|name| self.hero_card(&name, cx))
            .map(|card| FavoriteState {
                is_favorite: card.is_favorite,
                available,
            });
        if workspace.read(cx).favorite() != state {
            workspace.update(cx, |view, cx| view.set_favorite(state, cx));
        }
    }

    /// Records an install review's saved destination and checks the current
    /// Library immediately. If its profile-change refresh already finished,
    /// this opens Hero now; otherwise the Library observer handles the later
    /// refresh through the same pending-open method.
    pub(super) fn record_saved_profile(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_open = Some(name);
        self.open_pending_profile(window, cx);
    }

    /// Opens the page of a profile the install review saved, once the Library
    /// lists it; until then the request waits (runtime-only) for the
    /// Library's next change. Runs from the Library's observer.
    pub(super) fn open_pending_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.pending_open.clone() else {
            return;
        };
        if self.hero_card(&name, cx).is_some() {
            self.pending_open = None;
            self.open_hero(&name, DetailTab::Profiles, window, cx);
        }
    }

    /// The profile whose page opens once the Library lists it (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn pending_open(&self) -> Option<&str> {
        self.pending_open.as_deref()
    }

    /// Records a saved install destination after the Library has loaded (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_saved_profile_for_test(
        &mut self,
        name: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.record_saved_profile(name.into(), window, cx);
    }

    /// Seeds a pending installed-profile destination (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_pending_open_for_test(&mut self, name: impl Into<String>) {
        self.pending_open = Some(name.into());
    }

    /// Opens Hero Detail for library card `name`: the card becomes the Library's selection (so
    /// Back returns to it) and the shown tab gets focus once drawn.
    pub(super) fn open_hero(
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
        destination.hero = Some(HeroLocation::new(card.name, tab));
        // Hero keeps the filter of the list it was opened from, so Back
        // from Hero restores that filter (YAN-2790).
        if let Some(library) = &self.library {
            destination.library_filter = library.read(cx).view_model().filter();
        }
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
        // An external delete or rename can itself cause an autosave conflict.
        let editing = self.active_profile_workspace(cx).is_some_and(|workspace| {
            let workspace = workspace.read(cx);
            workspace.busy().is_some() || workspace.editor().read(cx).has_unsaved_changes()
        });
        if editing {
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

    /// The Hero Back button and Escape leave the page in one step, past its tab entries (and
    /// still close it when its Library entry has aged out). Escape inside the Launch options
    /// tab first returns to the tab strip.
    pub(super) fn exit_hero(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.hero_page(cx).is_none() {
            return false;
        }
        self.leave_hero(window, cx);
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
            HeroEvent::GameDeleted => {
                if self.hero_page(cx).is_some() {
                    self.redirect_to(self.library_destination(cx), window, cx);
                }
            }
            HeroEvent::ProfileRenamed { from, to } => {
                self.history.reduce(Navigation::ProfileRenamed {
                    from: from.clone(),
                    to: to.clone(),
                });
                if let Some(library) = &self.library {
                    library.update(cx, |screen, cx| {
                        screen.send(
                            LibraryIntent::ProfileRenamed {
                                from: from.clone(),
                                to: to.clone(),
                            },
                            cx,
                        );
                    });
                }
                cx.notify();
            }
            HeroEvent::Launch { profile } => self.launch_from_hero(profile, cx),
            HeroEvent::OpenInClassic { tab, profile } => {
                let target = ClassicTarget {
                    profile: profile.clone(),
                    tab: *tab,
                };
                let target_after_save = target.clone();
                let weak = cx.weak_entity();
                if !self.defer_profile_departure(cx, move |cx| {
                    weak.update(cx, |shell, cx| {
                        shell.open_classic(Some(target_after_save), cx);
                    })
                    .ok();
                }) {
                    self.open_classic(Some(target), cx);
                }
            }
            HeroEvent::EnterLaunchOptions => {
                self.request_launch_options_focus();
                cx.notify();
            }
            HeroEvent::TabCycled => {
                if self.focus_on_hero_strip() {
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
            HeroEvent::VersionWritten(_) => {
                // The Library's cards carry the stored status as their badge.
                if let Some(library) = &self.library {
                    library.update(cx, |screen, cx| screen.send(LibraryIntent::Refresh, cx));
                }
                // The retained Health dashboard re-validates (and drops Check All
                // Versions results that predate the write).
                if let Some(health) = &self.health {
                    health.update(cx, |screen, cx| {
                        screen.send(
                            crosshook_view_model::health::HealthIntent::ProfilesChanged,
                            cx,
                        );
                    });
                }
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
            target: FocusTarget::Id(id),
            attempts: FOCUS_ATTEMPTS,
        });
    }

    /// Focuses the launch options sub-tab strip's selected tab once it is drawn.
    pub(super) fn request_launch_options_focus(&mut self) {
        self.pending_focus = Some(PendingFocus {
            target: FocusTarget::LaunchOptions,
            attempts: FOCUS_ATTEMPTS,
        });
    }

    /// Applies the pending focus request against the last drawn frame. Call before
    /// `FocusLayer::begin_frame`, which clears the registry for the new frame.
    pub(super) fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut pending) = self.pending_focus.take() else {
            return;
        };
        let id = match &pending.target {
            FocusTarget::Id(id) => Some(id.clone()),
            FocusTarget::LaunchOptions => self
                .hero_page(cx)
                .and_then(|hero| hero.read(cx).launch_options_focus_id(cx)),
        };
        // Reveals too: a reopened hero keeps its scroll offset, which may hide the tab strip.
        if id.is_some_and(|id| self.focus.focus_and_reveal(&id, window, cx)) {
            return;
        }
        pending.attempts = pending.attempts.saturating_sub(1);
        if pending.attempts > 0 {
            self.pending_focus = Some(pending);
            window.refresh();
        }
    }
}
