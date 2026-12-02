//! The launch options sub-tabs (YAN-885): the strip of Classic's
//! `LaunchSubTabs.tsx` and the Offline ([`OfflineTab`]), Environment
//! ([`EnvironmentTab`], with the ProtonDB guidance card [`ProtonDbCard`]),
//! Command Arguments ([`CommandArgsTab`]) and Steam Options
//! ([`SteamOptionsTab`]) bodies. The Gamescope, MangoHud and Optimizations
//! bodies show a placeholder naming the issue that ports them
//! ([`body_owner`]).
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
//!    link opener, and optionally the window's polite `Announcer` and its
//!    `Overlays` handle (the Environment tab's conflict prompt opens in them;
//!    without overlays it draws the Trainer tab's inline choice).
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
//! Sub-tab switches push no navigation-history entry: the M2 model remembers
//! the Hero tab, as it does for Hero tabs. All state is runtime-only.

mod chip;
mod command_args_tab;
mod environment_tab;
mod events;
mod offline_tab;
mod placeholder;
mod protondb_card;
mod protondb_flow;
mod section;
mod steam_options_tab;

#[cfg(all(test, feature = "test-support"))]
mod tests;

use std::rc::Rc;

use crosshook_view_model::launch::options::{LaunchSubTab, LaunchSubTabIntent, LaunchSubTabState};
use crosshook_view_model::launch::warnings::LaunchWarning;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosaveTone, ExternalChange};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::overlay::{Announcer, Overlays, Politeness};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Subscription, Window,
};

use crate::bridge::{LaunchOptionsPort, ProtonDbPort, SteamPreviewRequest, UiEvent};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;
use crate::screens::autosave_chip::AutosaveChip;

pub use command_args_tab::CommandArgsTab;
pub use environment_tab::EnvironmentTab;
pub use offline_tab::OfflineTab;
pub use placeholder::body_owner;
pub use protondb_card::ProtonDbCard;
pub use steam_options_tab::SteamOptionsTab;

use chip::ChipOwner;
use command_args_tab::build as build_command_args;
use environment_tab::build as build_environment;
use offline_tab::build as build_offline;
use section::hidden_heading;
use steam_options_tab::build as build_steam_options;

/// Focus id prefix of the strip; tab `i` is `launch.tab.{i}`.
pub const TABS_PREFIX: &str = "launch.tab";
/// Focus id prefix of the chip (`launch.options.autosave`) and its action.
pub const CHIP_PREFIX: &str = "launch.options";
/// Accessible name of the strip (Classic `Tabs.List`).
pub const TABS_LABEL: &str = "Launch configuration sections";
/// The visually hidden heading above the strip.
pub const HEADING: &str = "Launch configuration";

/// What the launch options sub-tabs need from the host.
#[derive(Clone)]
pub struct LaunchOptionsHost {
    /// The service calls of the ported tabs.
    pub port: Rc<dyn LaunchOptionsPort>,
    /// Where Steam Options' Copy writes (the shell's `SystemClipboard`).
    pub clipboard: Rc<dyn Clipboard>,
    /// Speaks the chip's status (the window's `a11y::Announcer`); `None` is silent.
    pub announcer: Option<Rc<dyn Announcer>>,
    /// The window's overlays: the Environment tab's conflict prompt, the
    /// argument tooltips and the Copy toast.
    pub overlays: Option<Overlays>,
    /// The ProtonDB calls of the Environment tab's guidance card; `None`
    /// hides the card.
    pub protondb: Option<Rc<dyn ProtonDbPort>>,
    /// Opens "Open in ProtonDB" (the shell's portal links).
    pub links: Option<Rc<dyn ExternalLinks>>,
}

/// The shown profile as the host knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchProfile {
    /// Saved profile name.
    pub name: String,
    /// Its launch method, which decides the visible tabs.
    pub method: LaunchMethod,
    /// The trainer host path of its launch request; blank without a trainer.
    pub trainer_host_path: String,
    /// Its Steam App ID; blank without one (no ProtonDB guidance).
    pub steam_app_id: String,
    /// The trainer version the health metadata records, if any.
    pub trainer_version: Option<String>,
}

/// The launch options sub-tabs of Hero Detail's Launch options tab.
pub struct LaunchSubTabs {
    host: LaunchOptionsHost,
    /// `None` while no profile is shown.
    strip: Option<LaunchSubTabState>,
    profile: Option<LaunchProfile>,
    offline: Entity<OfflineTab>,
    environment: Entity<EnvironmentTab>,
    command_args: Entity<CommandArgsTab>,
    steam_options: Entity<SteamOptionsTab>,
    /// The Environment tab's ProtonDB card, when the host has the port.
    protondb: Option<Entity<ProtonDbCard>>,
    /// The Offline tab's concern as last told to the strip.
    offline_concern: bool,
    /// The chip label last spoken.
    announced: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl LaunchSubTabs {
    /// Builds the sub-tabs over `host`, idle until a profile is synced.
    pub fn new(host: LaunchOptionsHost, cx: &mut Context<Self>) -> Self {
        let environment =
            cx.new(|cx| EnvironmentTab::new(host.port.clone(), host.overlays.clone(), cx));
        let offline = cx.new(|_| OfflineTab::new(host.port.clone()));
        let command_args = cx.new(|cx| CommandArgsTab::new(host.port.clone(), cx));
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
        let subscriptions = vec![
            cx.observe(&environment, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&command_args, |this, _, cx| this.sections_changed(cx)),
            cx.observe(&offline, |this, _, cx| this.sync_offline_concern(cx)),
        ];
        Self {
            host,
            strip: None,
            profile: None,
            offline,
            environment,
            command_args,
            steam_options,
            protondb,
            offline_concern: false,
            announced: None,
            _subscriptions: subscriptions,
        }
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
            // Another profile: the first visible tab, with the guard reset.
            self.strip = Some(LaunchSubTabState::new(method));
            self.offline_concern = false;
        } else if let Some(strip) = self.strip.as_mut() {
            strip.reduce(LaunchSubTabIntent::MethodChanged(method));
        }
        self.environment.update(cx, |tab, cx| {
            tab.sync_profile(Some((name.clone(), method)), cx);
        });
        self.command_args.update(cx, |tab, cx| {
            tab.sync_profile(Some((name.clone(), method)), cx);
        });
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
        self.steam_options.update(cx, |tab, cx| tab.sync(None, cx));
        self.sync_protondb(cx);
        self.offline.update(cx, offline_tab::OfflineTab::unload);
        cx.notify();
    }

    /// The user selected `tab`.
    fn select(&mut self, tab: LaunchSubTab, cx: &mut Context<Self>) {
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

    /// A change of an autosaved tab: speak the merged chip's new status
    /// through the polite region, refresh the Steam preview's inputs and redraw.
    fn sections_changed(&mut self, cx: &mut Context<Self>) {
        let status = chip::read(&self.environment, &self.command_args, cx).status;
        if status.tone == AutosaveTone::Idle {
            self.announced = None;
        } else {
            let message = AutosaveChip::message(&status);
            if self.announced.as_deref() != Some(message.as_str()) {
                if let Some(announcer) = self.host.announcer.as_ref() {
                    announcer.announce(&message, Politeness::Polite, cx);
                }
                self.announced = Some(message);
            }
        }
        self.sync_steam_options(cx);
        cx.notify();
    }

    /// Hands the Steam Options tab the profile with the other tabs' current records.
    fn sync_steam_options(&mut self, cx: &mut Context<Self>) {
        // A tab still holding another profile (a deferred switch) lends no
        // record: the preview then uses the shown profile's saved one.
        let request = self.profile.as_ref().map(|profile| {
            let name = profile.name.as_str();
            let environment = self.environment.read(cx);
            let env_vars = (environment.profile() == Some(name)
                && environment.switching().is_none())
            .then(|| environment.current_record())
            .flatten();
            let args_tab = self.command_args.read(cx);
            let args = (args_tab.profile() == Some(name) && args_tab.switching().is_none())
                .then(|| args_tab.current())
                .flatten();
            SteamPreviewRequest {
                name: profile.name.clone(),
                env_vars,
                args,
            }
        });
        self.steam_options
            .update(cx, |tab, cx| tab.sync(request, cx));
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
        let (strip, offline, environment, command_args, steam_options, merged, overlays) = {
            let this = tabs.read(cx);
            let Some(strip) = &this.strip else {
                return div().into_any_element();
            };
            (
                *strip,
                this.offline.clone(),
                this.environment.clone(),
                this.command_args.clone(),
                this.steam_options.clone(),
                chip::read(&this.environment, &this.command_args, cx),
                this.host.overlays.clone(),
            )
        };
        let select = tabs.clone();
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
        .on_select(move |&tab, _, cx| select.update(cx, |this, cx| this.select(tab, cx)))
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
                let card = protondb_card::build(tabs, &theme, focus, window, cx);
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
            LaunchSubTab::SteamOptions => {
                build_steam_options(&steam_options, chip, &theme, focus, window, cx)
            }
            unported => placeholder::build(unported, chip, &theme),
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .debug_selector(|| "launch.options".into())
            .child(hidden_heading("launch.options.heading", HEADING))
            .child(div().debug_selector(|| "launch.tabs".into()).child(strip))
            .child(
                div()
                    .debug_selector(|| "launch.options.body".into())
                    .child(body),
            )
            .into_any_element()
    }
}
