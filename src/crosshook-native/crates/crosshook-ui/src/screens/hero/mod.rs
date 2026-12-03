//! Hero Detail (M2-03): the per-game mode of the Library. A header (portrait cover, title,
//! status chips, quick actions), the tab strip, and the shown tab's panel.
//!
//! Parity oracle: Classic `GameDetail.tsx`, `HeroDetailHeader.tsx`, `HeroDetailTabs.tsx`,
//! `HeroDetailPanels.tsx`, `HeroDetailProfilesTab.tsx` and `HeroProfileCardList.tsx`.
//!
//! State lives in [`HeroDetailViewModel`] (open game, active profile, per-game tab, loads);
//! this module draws it and turns input into intents. Load effects run through the
//! [`HeroHost`]'s runner (the bridge's `HeroEffects`); launching, the Classic handoff, the
//! favorite toggle and closing go to the shell as [`HeroEvent`]s. What the Library owns (the
//! card, the game's other profiles, favorites, Currently Playing) comes in each frame as a
//! [`HeroContext`], so nothing is copied out of the Library's view-model.
//!
//! - **Tabs.** Overview, Profiles and Trainer (M2-10) are ported. Launch options
//!   (M3-08), History (M4-13) and Compatibility (M4-14) show an "Open in Classic"
//!   placeholder naming the owning issue. Ctrl+PgUp/PgDn cycle the visible tabs
//!   ([`PrevHeroTab`] / [`NextHeroTab`]; the gamepad layer (YAN-839) is to map
//!   LB/RB to the same actions).
//! - **Scrolling.** The whole page (header, strip and panel) is one scroll container the
//!   shell registers with the focus layer, so a keyboard or gamepad move reveals the focused
//!   control, and a deck-height window keeps most of its height for the panel.
//! - **Untrusted text.** Store metadata, health messages and game names are flattened and
//!   bounded with [`crosshook_widgets::text::one_line`] before they are drawn.
//! - **Editor.** Profiles mounts the workspace for its active profile. The shell and Hero
//!   wait for its autosave before leaving the profile or handing off to Classic.
//! - **Launch.** The Launch button sends [`HeroEvent::Launch`], which the shell hands to the
//!   launch flow (M2-07), and shows the Launch options tab. That tab draws the flow's launch
//!   section (buttons, warnings, the launch panel) above the Classic card for the options
//!   M3-08 ports.

mod header;
mod known_good;
mod overview;
mod placeholder;
mod profile_workspace;
mod profiles_tab;
pub mod trainer_tab;

use std::rc::Rc;

use crosshook_view_model::hero::{
    HeroDetailViewModel, HeroEffect, HeroIntent, HeroTab, TabRequest, TabStep,
};
use crosshook_view_model::library::ProfileCard;
use crosshook_view_model::profile::exchange::{ExchangeNotice, ProfileExchange};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    actions, div, AnyElement, App, AppContext as _, Context, Entity, EventEmitter,
    InteractiveElement as _, IntoElement as _, KeyBinding, ParentElement as _, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
};

use crate::bridge::{call, stall, EffectRunner, ProfileExchangePort, UiEvent};
use crate::media::{CoverArt, CoverSource};
use crate::screens::profiles::workspace::ProfileWorkspaceView;

actions!(
    crosshook_hero,
    [
        /// The previous visible Hero Detail tab (Ctrl+PgUp, gamepad LB).
        PrevHeroTab,
        /// The next visible Hero Detail tab (Ctrl+PgDn, gamepad RB).
        NextHeroTab,
    ]
);

/// Key context of the Hero Detail page.
pub const HERO_CONTEXT: &str = "CrosshookHero";
/// Focus id prefix of the tab strip; tab `i` is `hero.tab.{i}`.
pub const TABS_PREFIX: &str = "hero.tab";
/// The tab list's accessible name (M2-14, YAN-2807).
pub const TABS_LABEL: &str = "Game sections";

/// Binds the Hero Detail keys.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-pageup", PrevHeroTab, Some(HERO_CONTEXT)),
        KeyBinding::new("ctrl-pagedown", NextHeroTab, Some(HERO_CONTEXT)),
    ]);
}

/// Subscribes the screen to app events (the bridge maps them to hero intents). The task is
/// kept for the screen's lifetime.
pub type EventsFn = Rc<dyn Fn(&mut Context<HeroScreen>) -> Task<()>>;

/// What Hero Detail needs from outside the view.
#[derive(Clone)]
pub struct HeroHost {
    /// Runs the load effects (profile summary, health, store metadata).
    pub runner: Rc<dyn EffectRunner<HeroDetailViewModel>>,
    /// Starts the app-event subscription.
    pub events: EventsFn,
    /// Loads the portrait cover.
    pub covers: Rc<dyn CoverSource>,
    /// Mark Known-Good; `None` hides the action.
    pub known_good: Option<Rc<dyn ProfileExchangePort>>,
    /// Trainer draft load/save and the type catalog; `None` renders the
    /// Trainer tab read-only.
    pub trainer: Option<Rc<dyn crate::bridge::TrainerPort>>,
    /// Where the tail's copied rows go; `None` uses gpui's clipboard.
    pub trainer_clipboard: Option<Rc<dyn crate::platform::clipboard::Clipboard>>,
    /// Discover's link to the app for the Trainer tab's TrainerDiscovery
    /// modal; `None` hides the Find-a-trainer entry.
    pub discover: Option<crate::screens::discover::DiscoverHost>,
}

/// What the screen asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroEvent {
    /// The user requested a history back step.
    BackRequested,
    /// The profile identifying this Hero was deleted by the workspace.
    GameDeleted,
    /// A saved profile has a new name in the Library and navigation history.
    ProfileRenamed {
        /// Previous name.
        from: String,
        /// Saved name.
        to: String,
    },
    /// Launch `profile` (the shell's launch flow).
    Launch {
        /// Active profile.
        profile: String,
    },
    /// Hand the instance to Classic (flushing pending autosave first, M2-05).
    OpenInClassic {
        /// Tab shown.
        tab: HeroTab,
        /// Game shown.
        profile: String,
    },
    /// Flip the favorite flag of the library card `game`.
    ToggleFavorite(String),
    /// Ctrl+PgUp/PgDn (or LB/RB) changed the tab: focus on the strip follows the selection.
    TabCycled,
    /// Mark Known-Good finished: the shell shows `notice` as a toast.
    Notice(ExchangeNotice),
}

/// What the Library and the shell own, read each frame.
#[derive(Debug, Clone, Default)]
pub struct HeroContext {
    /// The library card of the open game (`None` once it left the library).
    pub card: Option<ProfileCard>,
    /// The game's profiles, in library order.
    pub profiles: Vec<ProfileCard>,
    /// Whether the active profile has a live game session.
    pub running: bool,
    /// Whether favorites can be stored.
    pub favorites_available: bool,
    /// A Classic handoff is in progress.
    pub handoff_pending: bool,
    /// Why the last handoff failed.
    pub handoff_error: Option<SharedString>,
    /// The launch flows the Launch options tab draws (`None` without a launch host).
    pub launch: Option<Entity<crate::screens::launch::flow::LaunchFlow>>,
}

/// Hero Detail's state: the view-model and the cover cache.
pub struct HeroScreen {
    vm: HeroDetailViewModel,
    runner: Rc<dyn EffectRunner<HeroDetailViewModel>>,
    covers: Entity<CoverArt>,
    known_good: Option<Rc<dyn ProfileExchangePort>>,
    exchange: ProfileExchange,
    trainer: Entity<trainer_tab::TrainerTab>,
    scroll: ScrollHandle,
    workspace: Option<Entity<ProfileWorkspaceView>>,
    editor_profile: Option<String>,
    _events: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<HeroEvent> for HeroScreen {}

impl HeroScreen {
    /// Builds the screen (closed) and subscribes it to app events.
    pub fn new(host: HeroHost, cx: &mut Context<Self>) -> Self {
        let covers = cx.new(|cx| CoverArt::new(host.covers.clone(), cx));
        let trainer = cx.new(|cx| {
            trainer_tab::TrainerTab::new(
                host.trainer.clone(),
                host.trainer_clipboard.clone(),
                host.discover.clone(),
                cx,
            )
        });
        let mut subscriptions = vec![cx.observe(&covers, |_, _, cx| cx.notify())];
        subscriptions.push(cx.observe(&trainer, |_, _, cx| cx.notify()));
        let events = (host.events)(cx);
        let exchange = ProfileExchange::new(
            host.known_good
                .as_ref()
                .is_some_and(|port| port.metadata_available()),
        );
        Self {
            vm: HeroDetailViewModel::default(),
            runner: host.runner,
            covers,
            known_good: host.known_good,
            exchange,
            trainer,
            scroll: ScrollHandle::new(),
            workspace: None,
            editor_profile: None,
            _events: events,
            _subscriptions: subscriptions,
        }
    }

    /// The Trainer tab's state (the shell's launch sink, tests).
    pub fn trainer(&self) -> &Entity<trainer_tab::TrainerTab> {
        &self.trainer
    }

    /// Gives the Trainer tab the window's overlays (its discovery modal).
    pub fn set_trainer_overlays(
        &mut self,
        overlays: crosshook_widgets::overlay::Overlays,
        cx: &mut Context<Self>,
    ) {
        self.trainer.update(cx, |tab, _| tab.set_overlays(overlays));
    }

    /// The view-model (tests, the shell).
    pub fn view_model(&self) -> &HeroDetailViewModel {
        &self.vm
    }

    /// The page's scroll container, which the shell registers with the focus layer.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Opens the game of library card `card` on `tab`.
    pub fn open(&mut self, card: &ProfileCard, tab: TabRequest, cx: &mut Context<Self>) {
        // Another game starts at the top of the page.
        if self.vm.game() != Some(card.name.as_str()) {
            self.scroll.set_offset(gpui::Point::default());
        }
        self.send(
            HeroIntent::Open {
                profile: card.name.clone(),
                app_id: card.steam_app_id.clone(),
                tab,
            },
            cx,
        );
    }

    /// Routes the Hero header's Back button through the shell.
    pub(super) fn request_back(&mut self, cx: &mut Context<Self>) {
        cx.emit(HeroEvent::BackRequested);
    }

    /// Cycles the visible tabs and tells the shell, which moves focus along the strip.
    pub fn cycle(&mut self, step: TabStep, cx: &mut Context<Self>) {
        self.send(HeroIntent::CycleTab(step), cx);
    }

    /// Applies one app event: art changes and a lagged bus invalidate decoded
    /// textures before the normal event-driven view-model update.
    pub(crate) fn on_app_event(&mut self, event: UiEvent, cx: &mut Context<Self>) {
        if matches!(event, UiEvent::Resync | UiEvent::GameArtChanged) {
            self.covers.update(cx, CoverArt::invalidate_all);
        }
        // The Trainer tab loads independently of the hero summary: a
        // profile change or a resync refetches it while it is clean, so
        // Profiles-editor edits show there without a stale conflict.
        let refresh_trainer = match &event {
            UiEvent::Resync => true,
            UiEvent::ProfilesChanged {
                names,
                favorite_only: false,
            } => self
                .vm
                .active_profile()
                .is_some_and(|active| names.is_empty() || names.iter().any(|n| n == active)),
            _ => false,
        };
        if refresh_trainer {
            let method = self
                .vm
                .profile()
                .and_then(|load| load.ready())
                .and_then(|profile| profile.method)
                .unwrap_or(crosshook_view_model::launch::LaunchMethod::ProtonRun);
            self.trainer
                .update(cx, |tab, cx| tab.refresh_if_clean(method, cx));
        }
        for intent in crate::bridge::hero_intents(event.clone()) {
            self.send(intent, cx);
        }
    }

    /// Reduces `intent`: load effects run through the runner and feed their answer back;
    /// launch and the handoff go to the shell as events.
    pub fn send(&mut self, intent: HeroIntent, cx: &mut Context<Self>) {
        if self.profile_intent_departs(&intent) {
            if let Some(workspace) = self.profile_workspace().cloned() {
                let weak = cx.weak_entity();
                let after_save = intent.clone();
                if workspace.update(cx, |workspace, cx| {
                    workspace.defer_departure(cx, move |cx| {
                        weak.update(cx, |hero, cx| hero.send(after_save, cx)).ok();
                    })
                }) {
                    return;
                }
            }
        }
        self.retry_profile_load(&intent, cx);
        let cycling = matches!(intent, HeroIntent::CycleTab(_));
        // A reload (resync) also asks again for art that was missing, e.g. offline before.
        if intent == HeroIntent::Refresh {
            self.covers.update(cx, |covers, _| covers.retry_missing());
        }
        let effects = stall::time_update(std::any::type_name::<HeroDetailViewModel>(), || {
            self.vm.reduce(intent)
        });
        cx.notify();
        if cycling {
            cx.emit(HeroEvent::TabCycled);
        }
        for effect in effects {
            match effect {
                HeroEffect::Launch { profile } => cx.emit(HeroEvent::Launch { profile }),
                HeroEffect::OpenInClassic { tab, profile } => {
                    // Hand off only once pending trainer writes commit, so
                    // quitting the native UI cannot cancel a save in flight
                    // or destroy a retained draft. A failed or conflicting
                    // write cancels the handoff: the native UI stays open
                    // on the Trainer tab, where Retry and the conflict
                    // controls are. With nothing pending the event goes
                    // out directly.
                    if !self.trainer.read(cx).has_unsaved() {
                        cx.emit(HeroEvent::OpenInClassic { tab, profile });
                        continue;
                    }
                    let weak = cx.weak_entity();
                    self.trainer.update(cx, |trainer, cx| {
                        trainer.settle_then(
                            std::rc::Rc::new(move |settled, cx| {
                                if settled {
                                    let profile = profile.clone();
                                    weak.update(cx, move |_screen, cx| {
                                        cx.emit(HeroEvent::OpenInClassic { tab, profile });
                                    })
                                    .ok();
                                } else {
                                    weak.update(cx, |screen, cx| {
                                        screen.send(HeroIntent::SelectTab(HeroTab::Trainer), cx);
                                    })
                                    .ok();
                                }
                            }),
                            cx,
                        );
                    });
                }
                load => {
                    call(cx, self.runner.run(load), |screen, answer, cx| {
                        if let Some(intent) = answer {
                            screen.send(intent, cx);
                        }
                    })
                    .detach();
                }
            }
        }
    }
}

/// Focus id of tab `index` in the strip.
pub fn tab_focus_id(index: usize) -> FocusId {
    FocusId::from(format!("{TABS_PREFIX}.{index}"))
}

/// Focus id of the shown tab, for focusing the page on entry.
pub fn selected_tab_focus_id(screen: &HeroScreen) -> Option<FocusId> {
    let tab = screen.vm.tab()?;
    let index = screen.vm.visible_tabs().iter().position(|&t| t == tab)?;
    Some(tab_focus_id(index))
}

/// Builds the page (header, tab strip, panel) and registers its controls with `focus`, in Tab
/// order. Empty when no game is open.
pub fn build(
    screen: &Entity<HeroScreen>,
    ctx: &HeroContext,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (tab, tabs, scroll) = {
        let s = screen.read(cx);
        match s.vm.tab() {
            Some(tab) => (tab, s.vm.visible_tabs(), s.scroll.clone()),
            None => return div().into_any_element(),
        }
    };
    let header = header::build(screen, ctx, &theme, focus, window, cx);
    let select = screen.clone();
    let strip = TabStrip::new(
        TABS_PREFIX,
        tabs.iter().map(|&t| Tab::new(t, t.label())).collect(),
        tab,
    )
    .label(TABS_LABEL)
    .zone(Zone::Content)
    .on_select(move |&t, _, cx| {
        select.update(cx, |s, cx| s.send(HeroIntent::SelectTab(t), cx));
    })
    .build(focus, window, cx);
    let panel = match tab {
        HeroTab::Overview => overview::build(screen, ctx, &theme, focus, window, cx),
        HeroTab::Profiles => profiles_tab::build(screen, ctx, &theme, focus, window, cx),
        HeroTab::LaunchOptions => match ctx.launch.clone() {
            Some(flow) => div()
                .flex()
                .flex_col()
                .gap(theme.spacing(16.0))
                .child(crate::screens::launch::actions::build(
                    &flow, &theme, focus, window, cx,
                ))
                .child(placeholder::build(
                    screen,
                    HeroTab::LaunchOptions,
                    ctx,
                    &theme,
                    focus,
                    window,
                    cx,
                ))
                .into_any_element(),
            None => placeholder::build(screen, tab, ctx, &theme, focus, window, cx),
        },
        HeroTab::Trainer => {
            let trainer = screen.read(cx).trainer.clone();
            trainer_tab::build(&trainer, screen, ctx, &theme, focus, window, cx)
        }
        other => placeholder::build(screen, other, ctx, &theme, focus, window, cx),
    };
    let (prev, next) = (screen.clone(), screen.clone());
    div()
        .id("hero.page")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .key_context(HERO_CONTEXT)
        .on_action(move |_: &PrevHeroTab, _, cx| {
            prev.update(cx, |s, cx| s.cycle(TabStep::Prev, cx));
        })
        .on_action(move |_: &NextHeroTab, _, cx| {
            next.update(cx, |s, cx| s.cycle(TabStep::Next, cx));
        })
        .child(header)
        .child(
            div()
                .id("hero.tabs")
                .debug_selector(|| "hero.tabs".into())
                .flex_none()
                .child(strip),
        )
        .child(
            div()
                .debug_selector(|| "hero.panel".into())
                .flex_none()
                .child(panel),
        )
        .into_any_element()
}

/// A titled card section (`.crosshook-hero-detail__section--card`).
fn section(theme: &Theme, title: &'static str) -> gpui::Div {
    styles::surface(theme, styles::SurfaceKind::Inset)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .min_w(theme.scaled(280.0))
        .flex_1()
        .debug_selector(move || format!("hero.section:{title}"))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
}

/// One key/value line (`.crosshook-hero-detail__kv-item`).
fn kv(theme: &Theme, key: &'static str, value: impl Into<SharedString>, mono: bool) -> gpui::Div {
    let value_role = if mono { TextRole::Mono } else { TextRole::Body };
    div()
        .flex()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .min_w(theme.scaled(110.0))
                .child(key),
        )
        .child(
            styles::text(theme, value_role)
                .apply(div())
                .flex_1()
                .min_w_0()
                .child(value.into()),
        )
}

/// A button registered with the focus layer: `label` with an optional leading icon.
fn button(
    theme: &Theme,
    id: impl Into<FocusId>,
    label: impl Into<SharedString>,
    icon: Option<Icon>,
    variant: ButtonVariant,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
) -> Focusable {
    let label = label.into();
    let element = styles::button(theme, variant, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .gap(theme.spacing(6.0))
        .children(icon.map(|icon| styles::icon(theme, icon, IconSize::Sm, ColorToken::Text)))
        .child(label.clone());
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label.to_string()),
        element,
    )
    .on_activate(on_activate)
}

/// Untrusted text (network, health checks, imported names) on one bounded line.
fn safe(raw: &str, max: usize) -> String {
    crosshook_widgets::text::one_line(raw, max)
}

/// A muted status line.
fn muted(theme: &Theme, text: impl Into<SharedString>) -> gpui::Div {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .child(text.into())
}

#[cfg(test)]
mod tests;
