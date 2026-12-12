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
//! - **Tabs.** Overview, Profiles, Launch options (M3-08) and Trainer (M2-10)
//!   and History (M4-13) are ported. Compatibility (M4-14) shows an "Open in
//!   Classic" placeholder naming the owning issue. Ctrl+PgUp/PgDn cycle the
//!   visible tabs ([`PrevHeroTab`] / [`NextHeroTab`]). With a tab router
//!   ([`HeroScreen::set_tab_router`]) every tab the user picks is a history
//!   location the shell pushes and restores (M3-08).
//! - **Scrolling.** The whole page (header, strip and panel) is one scroll container the
//!   shell registers with the focus layer, so a keyboard or gamepad move reveals the focused
//!   control, and a deck-height window keeps most of its height for the panel.
//! - **Untrusted text.** Store metadata, health messages and game names are flattened and
//!   bounded with [`crosshook_widgets::text::one_line`] before they are drawn.
//! - **Editor.** Profiles mounts the workspace for its active profile. The shell and Hero
//!   wait for its autosave before leaving the profile or handing off to Classic.
//! - **Launch.** The Launch button sends [`HeroEvent::Launch`], which the shell hands to the
//!   launch flow (M2-07), and shows the Launch options tab. That tab ([`launch_tab`]) draws
//!   the flow's launch section (buttons, warnings, the launch panel) above the launch
//!   options sub-tabs (M3-01, M3-02) bound to the active profile.

mod handoff;
mod header;
mod history_tab;
pub use history_tab::HistoryHost;
mod known_good;
pub mod launch_tab;
mod mods_panel;
mod overview;
mod placeholder;
mod profile_workspace;
mod profiles_tab;
mod tab_routing;
pub mod trainer_tab;
mod view;

pub use view::build;

use std::rc::Rc;

use crosshook_view_model::hero::{
    HeroDetailViewModel, HeroEffect, HeroIntent, HeroTab, TabRequest, TabStep,
};
use crosshook_view_model::library::ProfileCard;
use crosshook_view_model::profile::exchange::{ExchangeNotice, ProfileExchange};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{A11y, FocusId, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    actions, div, App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _,
    KeyBinding, ParentElement as _, ScrollHandle, SharedString, Styled as _, Subscription, Task,
    Window,
};

use crate::bridge::{call, stall, EffectRunner, ProfileExchangePort, UiEvent};
use crate::media::{CoverArt, CoverSource};
use crate::screens::launch::subtabs::{LaunchOptionsHost, LaunchSubTabs};
use crate::screens::profiles::workspace::ProfileWorkspaceView;

pub use tab_routing::TabRouter;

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
    /// The installed-mods registry and scan service.
    pub mods: Option<Rc<dyn crate::bridge::hero_mods::ModsPort>>,
    /// Version tracking for the Trainer tab's Version section; `None`
    /// hides the section.
    pub version: Option<Rc<dyn crate::bridge::VersionPort>>,
    /// Where the tail's copied rows go; `None` uses gpui's clipboard.
    pub trainer_clipboard: Option<Rc<dyn crate::platform::clipboard::Clipboard>>,
    /// The Trainer tab's chooser for a DLL hook's path; `None` hides its
    /// Browse button (the path is typed).
    pub dll_chooser: Option<Rc<dyn crate::bridge::FileChooser>>,
    /// Discover's link to the app for the Trainer tab's TrainerDiscovery
    /// modal; `None` hides the Find-a-trainer entry.
    pub discover: Option<crate::screens::discover::DiscoverHost>,
    /// The launch options sub-tabs of the Launch options tab (M3-08); the
    /// shell adds its overlays, announcer, nag board and history router.
    /// `None` draws the launch section only.
    pub launch_options: Option<LaunchOptionsHost>,
    /// Reads the active profile’s launch and configuration history.
    pub history: Option<HistoryHost>,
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
    /// The shown Launch options tab was activated again from the strip (Enter or A): focus
    /// moves into it, onto the launch options sub-tab strip.
    EnterLaunchOptions,
    /// Mark Known-Good finished: the shell shows `notice` as a toast.
    Notice(ExchangeNotice),
    /// The Version section stored a trainer version or acknowledged a change for this
    /// profile: screens that keep version status re-read it.
    VersionWritten(String),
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
    mods: Option<Entity<mods_panel::ModsPanel>>,
    launch_options: Option<Entity<LaunchSubTabs>>,
    tab_router: Option<TabRouter>,
    scroll: ScrollHandle,
    /// The tab strip's sideways scroll at a column narrower than its tabs (YAN-3230).
    tab_scroll: crosshook_widgets::form::TabScroll,
    workspace: Option<Entity<ProfileWorkspaceView>>,
    history_host: Option<HistoryHost>,
    history_overlays: Option<crosshook_widgets::overlay::Overlays>,
    history: Option<Entity<history_tab::HistoryTab>>,
    history_observer: Option<Subscription>,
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
                host.version.clone(),
                cx,
            )
        });
        // Version writes publish no app event: the shell refreshes screens that keep
        // version status (Health).
        let hero = cx.entity().downgrade();
        let on_written: Rc<dyn Fn(String, &mut gpui::App)> = Rc::new(move |profile, cx| {
            hero.update(cx, |_, cx| cx.emit(HeroEvent::VersionWritten(profile)))
                .ok();
        });
        trainer.update(cx, |tab, cx| {
            tab.version()
                .update(cx, |version, _| version.set_on_written(on_written));
            tab.set_dll_chooser(host.dll_chooser.clone());
        });
        let mods = host
            .mods
            .map(|port| cx.new(|_| mods_panel::ModsPanel::new(port)));
        let launch_options = host
            .launch_options
            .map(|options| cx.new(|cx| LaunchSubTabs::new(options, cx)));
        let mut subscriptions = vec![cx.observe(&covers, |_, _, cx| cx.notify())];
        subscriptions.push(cx.observe(&trainer, |_, _, cx| cx.notify()));
        if let Some(mods) = &mods {
            subscriptions.push(cx.observe(mods, |_, _, cx| cx.notify()));
        }
        if let Some(options) = &launch_options {
            subscriptions.push(cx.observe(options, |_, _, cx| cx.notify()));
        }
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
            mods,
            launch_options,
            tab_router: None,
            scroll: ScrollHandle::new(),
            tab_scroll: crosshook_widgets::form::TabScroll::default(),
            workspace: None,
            history_host: host.history,
            history_overlays: None,
            history: None,
            history_observer: None,
            editor_profile: None,
            _events: events,
            _subscriptions: subscriptions,
        }
    }

    /// The Trainer tab's state (the shell's launch sink, tests).
    pub fn trainer(&self) -> &Entity<trainer_tab::TrainerTab> {
        &self.trainer
    }

    /// Gives the Trainer and History tabs the window's overlays.
    pub fn set_overlays(
        &mut self,
        overlays: crosshook_widgets::overlay::Overlays,
        cx: &mut Context<Self>,
    ) {
        self.history_overlays = Some(overlays.clone());
        self.sync_history(cx);
        self.trainer
            .update(cx, |tab, cx| tab.set_overlays(overlays.clone(), cx));
        if let Some(mods) = &self.mods {
            mods.update(cx, |mods, _| mods.set_overlays(overlays));
        }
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
        // The Version section keeps its own profile while another game's hero shows, so
        // its refresh is keyed to that profile, not to the hero's active one.
        let shown = self
            .trainer
            .read(cx)
            .version()
            .read(cx)
            .panel()
            .profile()
            .map(str::to_owned);
        let concerns_shown = |name: &str| shown.as_deref() == Some(name);
        let refresh_version = match &event {
            UiEvent::Resync
            | UiEvent::StartupJobFinished(crate::bridge::StartupJob::VersionScan) => true,
            UiEvent::ProfilesChanged {
                names,
                favorite_only: false,
            } => names.is_empty() || names.iter().any(|n| concerns_shown(n)),
            // A launch records a new snapshot.
            UiEvent::GameExited { profile, .. } => concerns_shown(profile),
            // So does a trainer's exit; its event names no profile, so re-check.
            UiEvent::Session(crosshook_view_model::library::SessionEvent::Exited { .. }) => true,
            _ => false,
        };
        if refresh_version {
            self.trainer.update(cx, |tab, cx| tab.refresh_version(cx));
        }
        if refresh_trainer {
            if let Some(mods) = &self.mods {
                mods.update(cx, mods_panel::ModsPanel::reload);
            }
            let method = self
                .vm
                .profile()
                .and_then(|load| load.ready())
                .and_then(|profile| profile.method)
                .unwrap_or(crosshook_view_model::launch::LaunchMethod::ProtonRun);
            self.trainer
                .update(cx, |tab, cx| tab.refresh_if_clean(method, cx));
        }
        if let Some(options) = &self.launch_options {
            options.update(cx, |options, cx| options.on_ui_event(&event, cx));
        }
        self.update_history(&event, cx);
        for intent in crate::bridge::hero_intents(event) {
            self.send(intent, cx);
        }
    }

    /// Reduces `intent`: load effects run through the runner and feed their answer back;
    /// launch and the handoff go to the shell as events.
    pub fn send(&mut self, intent: HeroIntent, cx: &mut Context<Self>) {
        let departing = self.profile_intent_departs(&intent);
        if departing && self.history_writing(cx) {
            return;
        }
        if departing {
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
        if let HeroIntent::ProfileRenamed { from, to } = &intent {
            self.rename_launch_options(from, to, cx);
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
        self.sync_history(cx);
        if let Some(mods) = &self.mods {
            let active = self
                .vm
                .active_profile()
                .filter(|_| self.vm.tab() == Some(HeroTab::Trainer));
            mods.update(cx, |mods, cx| mods.select(active.map(str::to_owned), cx));
        }
        cx.notify();
        if cycling {
            cx.emit(HeroEvent::TabCycled);
        }
        for effect in effects {
            match effect {
                HeroEffect::Launch { profile } => cx.emit(HeroEvent::Launch { profile }),
                HeroEffect::OpenInClassic { tab, profile } => {
                    self.hand_off_when_settled(tab, profile, cx);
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
        .apply(div().id("button-face"), true)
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
