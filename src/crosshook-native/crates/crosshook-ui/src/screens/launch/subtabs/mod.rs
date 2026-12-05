//! The launch options sub-tabs (YAN-885): the strip of Classic's
//! `LaunchSubTabs.tsx` and the Offline ([`OfflineTab`]), Environment
//! ([`EnvironmentTab`], with the ProtonDB guidance card [`ProtonDbCard`]),
//! Command Arguments ([`CommandArgsTab`]), Steam Options
//! ([`SteamOptionsTab`]), Optimizations ([`OptimizationsTab`]), MangoHud
//! ([`MangoHudTab`]) and Gamescope ([`GamescopeTab`], over the shared
//! [`gamescope_form`]) bodies, the last three on [`record_tab::RecordTab`].
//!
//! Parity oracles: React `LaunchSubTabs.tsx` with `useTabVisibility.ts` and
//! `useAutoSaveChip.ts` (the strip and the chip), `OfflineTabContent.tsx`
//! and `EnvironmentTabContent.tsx` (the bodies). The strip state is the
//! view-model's [`LaunchSubTabState`]: the selected tab resets to the first
//! visible one on a profile change, and an offline concern switches to the
//! Offline tab once per concern (a manual change arms the guard).
//!
//! The chip is one instance (`AutosaveChip`, prefix `launch.options`) drawn in
//! the active tab's header actions slot, as Classic's
//! `AUTOSAVE_CHIP_MERGE_PATTERN` has it. It speaks through the host's polite
//! announcer when one is attached.
//!
//! # Mount contract (YAN-878, M3-08)
//!
//! Hero Detail's Launch options tab mounts one `Entity<LaunchSubTabs>` beside
//! the launch section, and nothing else reaches the bodies:
//!
//! 1. Build it once with [`LaunchSubTabs::new`] over a
//!    [`LaunchOptionsHost`]: the `Rc<dyn LaunchOptionsPort>` (the shell's
//!    `AppLaunchOptions::new(session)`), the clipboard, the ProtonDB port
//!    (`AppProtonDb::new(session)`; `None` hides the guidance card) and the
//!    link opener, and optionally the window's polite `Announcer`, its
//!    `Overlays` handle (the Environment tab's conflict prompt opens in them;
//!    without overlays it draws the Trainer tab's inline choice) and the
//!    shell's nag board (`LaunchFlow::nags`, the gamescope session flag).
//! 2. Every frame, call [`LaunchSubTabs::sync_profile`] with the shown
//!    profile's name, launch method, trainer host path (blank without a
//!    trainer), Steam App ID (Classic `resolveArtAppId`: `steam.app_id`, else
//!    `runtime.steam_app_id`) and trainer version (the health metadata's), or
//!    `None` when Hero Detail shows no game. Each tab reloads for
//!    a new profile; a profile switch lets nothing late land (the
//!    view-models' generations drop stale results, and the Environment tab
//!    waits for the outgoing profile's writes to settle).
//! 3. Feed the app events in with [`LaunchSubTabs::on_ui_event`]
//!    (`UiEvent::ProfilesChanged` for the shown profile and `UiEvent::Resync`
//!    refetch a clean Environment record and re-run the readiness check). A
//!    host with the revision-bearing bus (`bridge::ProfileChanges`) prefers
//!    [`LaunchSubTabs::on_external_change`], which lets the autosave tell its
//!    own echo from an outside change.
//! 4. Forward a started launch's advisories with
//!    [`LaunchSubTabs::on_launch_warnings`] and a sessions reset with
//!    [`LaunchSubTabs::on_sessions_reset`].
//! 5. Before leaving the profile, switching tabs or handing off to Classic,
//!    call [`LaunchSubTabs::flush`] or [`LaunchSubTabs::settle_then`], as the
//!    shell does for the Trainer tab.
//! 6. Draw it with [`LaunchSubTabs::build`] inside the Kit Root and the
//!    CrossHook keymaps (`testing::initialize` in tests): the strip's tabs
//!    are `launch.tab.{i}` in `Zone::Content`, so Left/Right/Home/End and the
//!    D-pad come from the `TabStrip`; LB/RB keep their app-wide zone meaning.
//!
//! 7. Give [`LaunchOptionsHost::on_select`] to record sub-tab switches in the
//!    navigation history (M3-08): a pick goes to the host, which pushes the
//!    location and shows it with [`LaunchSubTabs::restore_tab`] (which waits
//!    for its profile when that is not shown yet). Without it a pick selects
//!    in place. All state is runtime-only.

pub(crate) mod capability;
mod chip;
mod command_args_tab;
mod environment_tab;
mod events;
pub mod gamescope_form;
mod gamescope_tab;
mod history;
mod host;
mod mangohud_tab;
mod offline_tab;
mod optimizations_tab;
mod protondb_card;
mod protondb_flow;
mod record_tab;
mod section;
mod steam_options_tab;

#[cfg(all(test, feature = "test-support"))]
pub(crate) mod tests;

use std::rc::Rc;

use crosshook_view_model::launch::options::{LaunchSubTab, LaunchSubTabIntent, LaunchSubTabState};
use crosshook_view_model::launch::warnings::LaunchWarning;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosaveTone, ExternalChange};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{Tab, TabScroll, TabStrip};
use crosshook_widgets::overlay::Politeness;
use crosshook_widgets::theme::{styles::Tone, Theme};
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Subscription, Window,
};

use crate::bridge::{SteamPreviewRequest, UiEvent};
use crate::screens::autosave_chip::AutosaveChip;

pub use command_args_tab::CommandArgsTab;
pub use environment_tab::EnvironmentTab;
pub use gamescope_tab::{GamescopeSpec, GamescopeTab};
pub use host::{LaunchOptionsHost, LaunchProfile, SelectSubTabFn};
pub use mangohud_tab::{MangoHudSpec, MangoHudTab};
pub use offline_tab::OfflineTab;
pub use optimizations_tab::{OptimizationsSpec, OptimizationsTab};
pub use protondb_card::ProtonDbCard;
pub use record_tab::{RecordSpec, RecordTab};
pub use steam_options_tab::SteamOptionsTab;

use chip::ChipOwner;
use command_args_tab::build as build_command_args;
use environment_tab::build as build_environment;
use gamescope_tab::build as build_gamescope;
use mangohud_tab::build as build_mangohud;
use offline_tab::build as build_offline;
use optimizations_tab::build as build_optimizations;
use section::{banner, hidden_heading};
use steam_options_tab::build as build_steam_options;

/// Focus id prefix of the strip; tab `i` is `launch.tab.{i}`.
pub const TABS_PREFIX: &str = "launch.tab";
/// Focus id prefix of the chip (`launch.options.autosave`) and its action.
pub const CHIP_PREFIX: &str = "launch.options";
/// Accessible name of the strip (Classic `Tabs.List`).
pub const TABS_LABEL: &str = "Launch configuration sections";
/// The visually hidden heading above the strip.
pub const HEADING: &str = "Launch configuration";

/// The launch options sub-tabs of Hero Detail's Launch options tab.
pub struct LaunchSubTabs {
    host: LaunchOptionsHost,
    /// `None` while no profile is shown.
    strip: Option<LaunchSubTabState>,
    profile: Option<LaunchProfile>,
    offline: Entity<OfflineTab>,
    environment: Entity<EnvironmentTab>,
    command_args: Entity<CommandArgsTab>,
    optimizations: Entity<OptimizationsTab>,
    mangohud: Entity<MangoHudTab>,
    gamescope: Entity<GamescopeTab>,
    steam_options: Entity<SteamOptionsTab>,
    /// The Environment tab's ProtonDB card, when the host has the port.
    protondb: Option<Entity<ProtonDbCard>>,
    /// The Offline tab's concern as last told to the strip.
    offline_concern: bool,
    /// The chip label last spoken.
    announced: Option<String>,
    /// A history restore for a profile not shown yet: `(profile, tab)`.
    pending_restore: Option<(String, LaunchSubTab)>,
    /// The strip's sideways scroll at a column narrower than its tabs (YAN-3230).
    tab_scroll: TabScroll,
    _subscriptions: Vec<Subscription>,
}

impl LaunchSubTabs {
    /// Builds the sub-tabs over `host`, idle until a profile is synced.
    pub fn new(host: LaunchOptionsHost, cx: &mut Context<Self>) -> Self {
        let environment =
            cx.new(|cx| EnvironmentTab::new(host.port.clone(), host.overlays.clone(), cx));
        let offline = cx.new(|_| OfflineTab::new(host.port.clone()));
        let command_args = cx.new(|cx| CommandArgsTab::new(host.port.clone(), cx));
        let optimizations =
            cx.new(|cx| OptimizationsTab::new(host.port.clone(), host.overlays.clone(), cx));
        let mangohud = cx.new(|cx| {
            MangoHudTab::new(
                host.port.clone(),
                host.clipboard.clone(),
                host.links.clone(),
                host.overlays.clone(),
                cx,
            )
        });
        let gamescope = cx.new(|cx| {
            GamescopeTab::new(
                host.port.clone(),
                host.clipboard.clone(),
                host.links.clone(),
                host.overlays.clone(),
                cx,
            )
        });
        let steam_options = cx.new(|_| {
            SteamOptionsTab::new(
                host.port.clone(),
                host.clipboard.clone(),
                host.overlays.clone(),
            )
        });
        let protondb = host.protondb.clone().map(|port| {
            cx.new(|_| {
                ProtonDbCard::new(
                    port,
                    host.clipboard.clone(),
                    host.links.clone(),
                    host.overlays.clone(),
                )
            })
        });
        let mut subscriptions = vec![
            cx.observe(&environment, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&command_args, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&optimizations, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&mangohud, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&gamescope, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&offline, |this, _, cx| this.sync_offline_concern(cx)),
        ];
        if let Some(card) = &protondb {
            subscriptions.push(cx.observe(card, |this, _, cx| this.sync_protondb_modal(cx)));
            // The confirmation modal never outlives the sub-tabs.
            subscriptions.push(cx.on_release(LaunchSubTabs::close_overwrite_modal));
        }
        if let Some(board) = &host.nags {
            subscriptions.push(cx.observe(board, |this, _, cx| this.sync_gamescope_session(cx)));
        }
        let mut this = Self {
            host,
            strip: None,
            profile: None,
            offline,
            environment,
            command_args,
            optimizations,
            mangohud,
            gamescope,
            steam_options,
            protondb,
            offline_concern: false,
            announced: None,
            pending_restore: None,
            tab_scroll: TabScroll::default(),
            _subscriptions: subscriptions,
        };
        this.sync_gamescope_session(cx);
        this
    }

    /// The Offline tab's state (the host forwards launch warnings here).
    pub fn offline(&self) -> &Entity<OfflineTab> {
        &self.offline
    }

    /// The Environment tab's state (the shell waits for its writes).
    pub fn environment(&self) -> &Entity<EnvironmentTab> {
        &self.environment
    }

    /// The Command Arguments tab's state.
    pub fn command_args(&self) -> &Entity<CommandArgsTab> {
        &self.command_args
    }

    /// The Optimizations tab's state.
    pub fn optimizations(&self) -> &Entity<OptimizationsTab> {
        &self.optimizations
    }

    /// The MangoHud tab's state.
    pub fn mangohud(&self) -> &Entity<MangoHudTab> {
        &self.mangohud
    }

    /// The Gamescope tab's state.
    pub fn gamescope(&self) -> &Entity<GamescopeTab> {
        &self.gamescope
    }

    /// The ProtonDB card's state, when the host has the port.
    pub fn protondb(&self) -> Option<&Entity<ProtonDbCard>> {
        self.protondb.as_ref()
    }

    /// The Steam Options tab's state.
    pub fn steam_options(&self) -> &Entity<SteamOptionsTab> {
        &self.steam_options
    }

    /// The shown profile, if any.
    pub fn profile(&self) -> Option<&LaunchProfile> {
        self.profile.as_ref()
    }

    /// The selected sub-tab; `None` while no profile is shown.
    pub fn selected(&self) -> Option<LaunchSubTab> {
        self.strip.map(|strip| strip.selected())
    }

    /// The strip's tabs; empty while no profile is shown.
    pub fn tabs(&self) -> Vec<LaunchSubTab> {
        self.strip
            .as_ref()
            .map(LaunchSubTabState::tabs)
            .unwrap_or_default()
    }

    /// Shows `profile`: the strip resets to its first visible tab and each
    /// tab reloads. Call again whenever the method or the trainer host path
    /// changes. `None` (or a blank name) clears the sub-tabs; the host
    /// flushes before it leaves a profile.
    pub fn sync_profile(&mut self, profile: Option<LaunchProfile>, cx: &mut Context<Self>) {
        let Some(profile) = profile.filter(|profile| !profile.name.trim().is_empty()) else {
            self.clear(cx);
            return;
        };
        let next = LaunchProfile {
            name: profile.name.trim().to_owned(),
            method: profile.method,
            trainer_host_path: profile.trainer_host_path.trim().to_owned(),
            steam_app_id: profile.steam_app_id.trim().to_owned(),
            has_steam_app_id: profile.has_steam_app_id,
            trainer_version: profile
                .trainer_version
                .map(|version| version.trim().to_owned())
                .filter(|version| !version.is_empty()),
        };
        // Called every frame: nothing to do (and no redraw) while nothing changed.
        if self.profile.as_ref() == Some(&next) {
            return;
        }
        let same = self
            .profile
            .as_ref()
            .is_some_and(|shown| shown.name == next.name);
        let LaunchProfile {
            name,
            method,
            trainer_host_path: path,
            ..
        } = next.clone();
        self.profile = Some(next);
        if !same {
            // Another profile: the first visible tab, with the guard reset,
            // unless history restores one of its sub-tabs.
            self.strip = Some(LaunchSubTabState::new(method));
            self.offline_concern = false;
            self.apply_pending_restore(&name);
        } else if let Some(strip) = self.strip.as_mut() {
            strip.reduce(LaunchSubTabIntent::MethodChanged(method));
        }
        self.environment.update(cx, |tab, cx| {
            tab.sync_profile(Some((name.clone(), method)), cx);
        });
        self.command_args.update(cx, |tab, cx| {
            tab.sync_profile(Some((name.clone(), method)), cx);
        });
        self.optimizations.update(cx, |tab, cx| {
            tab.sync(Some((name.clone(), method)), cx);
        });
        self.mangohud.update(cx, |tab, cx| {
            tab.sync(Some((name.clone(), method)), cx);
        });
        self.gamescope.update(cx, |tab, cx| {
            tab.sync(Some((name.clone(), method)), cx);
        });
        self.sync_mangohud_overlay(cx);
        self.sync_steam_options(cx);
        self.sync_protondb(cx);
        self.offline
            .update(cx, |tab, cx| tab.sync_profile(&name, &path, method, cx));
        self.sync_offline_concern(cx);
        cx.notify();
    }

    /// Clears the sub-tabs: no strip, no bodies, nothing in flight lands.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.profile.is_none() && self.strip.is_none() {
            return;
        }
        self.profile = None;
        self.strip = None;
        self.offline_concern = false;
        self.environment
            .update(cx, |tab, cx| tab.sync_profile(None, cx));
        self.command_args
            .update(cx, |tab, cx| tab.sync_profile(None, cx));
        self.optimizations.update(cx, |tab, cx| tab.sync(None, cx));
        self.mangohud.update(cx, |tab, cx| tab.sync(None, cx));
        self.gamescope.update(cx, |tab, cx| tab.sync(None, cx));
        self.steam_options.update(cx, |tab, cx| tab.sync(None, cx));
        self.sync_protondb(cx);
        self.offline.update(cx, offline_tab::OfflineTab::unload);
        cx.notify();
    }

    /// The user selected `tab`.
    fn select(&mut self, tab: LaunchSubTab, cx: &mut Context<Self>) {
        self.pending_restore = None;
        if let Some(strip) = self.strip.as_mut() {
            strip.reduce(LaunchSubTabIntent::Select(tab));
        }
        cx.notify();
    }

    /// Tells the strip whether the Offline tab has a concern, whenever that
    /// changes (Classic's `OFFLINE_AUTO_SWITCH_PATTERN`).
    fn sync_offline_concern(&mut self, cx: &mut Context<Self>) {
        let concern = self.offline.read(cx).state().concern();
        if concern == self.offline_concern {
            return;
        }
        self.offline_concern = concern;
        if let Some(strip) = self.strip.as_mut() {
            strip.reduce(LaunchSubTabIntent::OfflineConcern(concern));
        }
        cx.notify();
    }

    /// Builds the sub-tabs and registers their controls with `focus`: the
    /// hidden heading, the strip and the selected tab's body with the chip in
    /// its header. Empty while no profile is shown.
    pub fn build(
        tabs: &Entity<Self>,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = Theme::global(cx).clone();
        let (
            strip,
            offline,
            environment,
            command_args,
            optimizations,
            mangohud,
            gamescope,
            steam_options,
            merged,
            overlays,
            tab_scroll,
        ) = {
            let this = tabs.read(cx);
            let Some(strip) = &this.strip else {
                return div().into_any_element();
            };
            (
                *strip,
                this.offline.clone(),
                this.environment.clone(),
                this.command_args.clone(),
                this.optimizations.clone(),
                this.mangohud.clone(),
                this.gamescope.clone(),
                this.steam_options.clone(),
                chip::read(this, cx),
                this.host.overlays.clone(),
                this.tab_scroll.clone(),
            )
        };
        let select = tabs.clone();
        let route = tabs.read(cx).host.on_select.clone();
        let strip = TabStrip::new(
            TABS_PREFIX,
            strip
                .tabs()
                .into_iter()
                .map(|tab| Tab::new(tab, tab.label()))
                .collect(),
            strip.selected(),
        )
        .label(TABS_LABEL)
        .zone(Zone::Content)
        .scroll(&tab_scroll)
        .on_select(move |&tab, window, cx| match &route {
            Some(route) if select.read(cx).selected() != Some(tab) => route(tab, window, cx),
            _ => select.update(cx, |this, cx| this.select(tab, cx)),
        })
        .build(focus, window, cx);
        let (retry, resolve) = (tabs.clone(), tabs.clone());
        let chip = AutosaveChip::new(CHIP_PREFIX, merged.status)
            .conflict(merged.conflict)
            .on_retry(move |_, cx| retry.update(cx, LaunchSubTabs::retry))
            .on_resolve(move |_, cx| resolve.update(cx, LaunchSubTabs::show_conflict))
            .build(&theme, focus, window, cx);
        let selected = tabs
            .read(cx)
            .strip
            .map(|strip| strip.selected())
            .unwrap_or(LaunchSubTab::Offline);
        let body = match selected {
            LaunchSubTab::Offline => build_offline(&offline, chip, &theme, focus, window, cx),
            LaunchSubTab::Environment => {
                let card = protondb_card::build(tabs, focus, window, cx);
                build_environment(&environment, chip, card, &theme, focus, window, cx)
            }
            LaunchSubTab::CommandArguments => build_command_args(
                &command_args,
                chip,
                overlays.as_ref(),
                &theme,
                focus,
                window,
                cx,
            ),
            LaunchSubTab::Optimizations => build_optimizations(
                &optimizations,
                chip,
                overlays.as_ref(),
                &theme,
                focus,
                window,
                cx,
            ),
            LaunchSubTab::MangoHud => build_mangohud(&mangohud, chip, &theme, focus, window, cx),
            LaunchSubTab::Gamescope => build_gamescope(&gamescope, chip, &theme, focus, window, cx),
            LaunchSubTab::SteamOptions => {
                build_steam_options(&steam_options, chip, &theme, focus, window, cx)
            }
        };
        let steam_warning = tabs
            .read(cx)
            .profile()
            .filter(|profile| profile.method == LaunchMethod::ProtonRun && profile.has_steam_app_id)
            .map(|_| {
                banner(
                    &theme,
                    "launch.options.steam.proton-run-warning",
                    "This profile has a Steam App ID. Use Steam App Launch (steam_applaunch) so Steam starts the game.",
                    Tone::Warning,
                )
            });
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .debug_selector(|| "launch.options".into())
            .child(hidden_heading("launch.options.heading", HEADING))
            .children(steam_warning)
            // A column narrower than the strip (the deck bucket at a raised UI
            // scale) scrolls the strip sideways (`TabScroll`, YAN-3230).
            .child(
                div()
                    .debug_selector(|| "launch.tabs".into())
                    .w_full()
                    .child(strip),
            )
            .child(
                div()
                    .debug_selector(|| "launch.options.body".into())
                    .child(body),
            )
            .into_any_element()
    }
}
