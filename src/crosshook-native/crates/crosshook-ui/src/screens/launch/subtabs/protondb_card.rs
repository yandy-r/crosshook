//! The ProtonDB guidance card of the Environment sub-tab: the lookup and the
//! smart suggestions of the shown profile's Steam App ID, Copy, Refresh,
//! Open in ProtonDB, Dismiss, and the status line of "Apply Suggested Env
//! Vars".
//!
//! Parity oracle: React `ProtonDbLookupCard.tsx` with `useProtonDbLookup`,
//! `useProtonDbSuggestions` and `useProtonDbApply`. The drawing is the shared
//! `crosshook_widgets::protondb::ProtonDbCard` ([`view`] is the adapter that
//! feeds it this card's state and wires its callbacks). Applying a group and
//! accepting a suggestion touch the Environment tab and the profile, so
//! [`super::LaunchSubTabs`] runs them (`protondb_flow.rs`); the card holds the
//! state and runs the calls that only read or dismiss. Conflicting variables
//! are confirmed in a modal ([`overwrite`]). Shown only for
//! `steam_applaunch` and `proton_run` with a Steam App ID, as in Classic.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::launch::options::protondb::{
    CatalogEnvIndex, ProtonDbEffect, ProtonDbGuidance, ProtonDbIntent, STATUS_HOLD_MS,
};
use crosshook_view_model::launch::options::steam_options::COPY_LABEL_HOLD_MS;
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::{OverlayId, Overlays};
use gpui::{Context, ScrollHandle, Task};

use crate::bridge::{call, ProtonDbPort};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::{open_link, ExternalLinks};

pub(super) mod overwrite;
mod view;

pub(super) use view::build;

/// Focus id prefix of the card's controls.
pub const PREFIX: &str = "launch.options.protondb";

/// The ProtonDB card of the shown profile.
pub struct ProtonDbCard {
    port: Rc<dyn ProtonDbPort>,
    clipboard: Rc<dyn Clipboard>,
    links: Option<Rc<dyn ExternalLinks>>,
    overlays: Option<Overlays>,
    state: ProtonDbGuidance,
    trainer_version: Option<String>,
    /// The optimization catalog's env pairs, once loaded.
    catalog: Option<Rc<CatalogEnvIndex>>,
    catalog_loading: bool,
    /// One pending label reset per copied item.
    copy_resets: BTreeMap<String, Task<()>>,
    status_clear: Option<Task<()>>,
    /// The open overwrite confirmation modal (see [`overwrite`]).
    overwrite_modal: Option<OverlayId>,
    /// The confirmation's conflict list scroll position, kept across frames.
    overwrite_scroll: ScrollHandle,
}

impl ProtonDbCard {
    /// An idle card over `port`.
    pub fn new(
        port: Rc<dyn ProtonDbPort>,
        clipboard: Rc<dyn Clipboard>,
        links: Option<Rc<dyn ExternalLinks>>,
        overlays: Option<Overlays>,
    ) -> Self {
        Self {
            port,
            clipboard,
            links,
            overlays,
            state: ProtonDbGuidance::default(),
            trainer_version: None,
            catalog: None,
            catalog_loading: false,
            copy_resets: BTreeMap::new(),
            status_clear: None,
            overwrite_modal: None,
            overwrite_scroll: ScrollHandle::new(),
        }
    }

    /// The view-model.
    pub fn state(&self) -> &ProtonDbGuidance {
        &self.state
    }

    /// The open overwrite confirmation modal, while a confirmation is pending
    /// and the host's overlays could show it.
    pub fn overwrite_modal(&self) -> Option<OverlayId> {
        self.overwrite_modal
    }

    /// The profile the card shows.
    pub fn profile(&self) -> Option<&str> {
        self.state.profile()
    }

    /// The trainer version the summary lists.
    pub fn trainer_version(&self) -> Option<&str> {
        self.trainer_version.as_deref()
    }

    /// The optimization catalog's env pairs, once loaded (a load starts
    /// otherwise).
    pub(super) fn catalog(&mut self, cx: &mut Context<Self>) -> Option<Rc<CatalogEnvIndex>> {
        self.ensure_catalog(cx);
        self.catalog.clone()
    }

    /// The port, for the apply and accept flow.
    pub(super) fn port(&self) -> Rc<dyn ProtonDbPort> {
        self.port.clone()
    }

    /// Shows profile `name` with Steam App ID `app_id` (`None`: hidden).
    /// Another app id or profile looks it up again.
    pub fn sync(
        &mut self,
        shown: Option<(String, String, Option<String>)>,
        cx: &mut Context<Self>,
    ) {
        let (name, app_id, trainer_version) =
            shown.unwrap_or_else(|| (String::new(), String::new(), None));
        self.trainer_version = trainer_version;
        let profile = (!name.is_empty()).then_some(name);
        let session = self.state.session();
        self.dispatch(ProtonDbIntent::Show { profile, app_id }, cx);
        if self.state.session() != session {
            // The old label and status holds are moot.
            self.copy_resets.clear();
            self.status_clear = None;
        }
        self.ensure_catalog(cx);
        cx.notify();
    }

    /// Reduces `intent` and runs the calls and timers it returns; returns
    /// the effects the apply and accept flow runs (`Accept`, `Apply`).
    pub(super) fn dispatch(
        &mut self,
        intent: ProtonDbIntent,
        cx: &mut Context<Self>,
    ) -> Vec<ProtonDbEffect> {
        let effects = self.state.reduce(intent);
        cx.notify();
        effects
            .into_iter()
            .filter_map(|effect| self.run(effect, cx))
            .collect()
    }

    /// Runs `effect` when it is the card's own; else hands it back.
    fn run(&mut self, effect: ProtonDbEffect, cx: &mut Context<Self>) -> Option<ProtonDbEffect> {
        match effect {
            ProtonDbEffect::Lookup {
                generation,
                app_id,
                force,
            } => {
                call(
                    cx,
                    self.port.lookup(app_id, force),
                    move |card: &mut Self, result, cx| {
                        card.dispatch(ProtonDbIntent::LookupFinished { generation, result }, cx);
                    },
                )
                .detach();
            }
            ProtonDbEffect::LoadSuggestions {
                generation,
                app_id,
                profile,
            } => {
                call(
                    cx,
                    self.port.suggestions(app_id, profile),
                    move |card: &mut Self, result, cx| {
                        card.dispatch(
                            ProtonDbIntent::SuggestionsFinished { generation, result },
                            cx,
                        );
                    },
                )
                .detach();
            }
            ProtonDbEffect::HoldStatus { token } => {
                self.status_clear = Some(cx.spawn(async move |card, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(STATUS_HOLD_MS))
                        .await;
                    card.update(cx, |card, cx| {
                        card.status_clear = None;
                        card.dispatch(ProtonDbIntent::ClearStatus { token }, cx);
                    })
                    .ok();
                }));
            }
            ProtonDbEffect::HoldCopyLabel { key, token } => {
                let task = {
                    let key = key.clone();
                    cx.spawn(async move |card, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(COPY_LABEL_HOLD_MS))
                            .await;
                        card.update(cx, |card, cx| {
                            card.copy_resets.remove(&key);
                            card.dispatch(ProtonDbIntent::ResetCopyLabel { key, token }, cx);
                        })
                        .ok();
                    })
                };
                self.copy_resets.insert(key, task);
            }
            effect @ (ProtonDbEffect::Accept { .. } | ProtonDbEffect::Apply { .. }) => {
                return Some(effect)
            }
        }
        None
    }

    /// "Refresh": looks the app id up past the fresh cache.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.dispatch(ProtonDbIntent::Refresh, cx);
    }

    /// Fetches the smart suggestions again (another profile, an accept).
    pub fn load_suggestions(&mut self, cx: &mut Context<Self>) {
        self.dispatch(ProtonDbIntent::ReloadSuggestions, cx);
    }

    fn ensure_catalog(&mut self, cx: &mut Context<Self>) {
        if self.catalog.is_some() || self.catalog_loading {
            return;
        }
        self.catalog_loading = true;
        call(
            cx,
            self.port.catalog_env_index(),
            |card: &mut Self, index, _| {
                card.catalog_loading = false;
                // A failed load is tried again on the next use.
                card.catalog = index.map(Rc::new);
            },
        )
        .detach();
    }

    /// "Dismiss": the suggestion leaves the list now; the dismissal is kept
    /// for thirty days (a failure is only logged, as in Classic).
    pub fn dismiss(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(profile) = self.state.profile().map(str::to_owned) else {
            return;
        };
        self.dispatch(ProtonDbIntent::Dismiss { key: key.clone() }, cx);
        let app_id = self.state.app_id().to_owned();
        call(
            cx,
            self.port.dismiss(profile, app_id, key),
            |_: &mut Self, result, _| {
                if let Err(error) = result {
                    tracing::warn!(error = %error.message, "ProtonDB dismiss failed");
                }
            },
        )
        .detach();
        cx.notify();
    }

    /// Copies `text` for item `key`; its label reads "Copied" for 2 s.
    pub fn copy(&mut self, key: String, text: String, cx: &mut Context<Self>) {
        self.clipboard.write_text(&text, cx);
        self.dispatch(ProtonDbIntent::Copied { key, ok: true }, cx);
    }

    /// "Open in ProtonDB".
    pub fn open_source(&mut self, cx: &mut Context<Self>) {
        let url = self
            .state
            .lookup()
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.source_url.trim().to_owned())
            .filter(|url| !url.is_empty());
        if let (Some(url), Some(links), Some(overlays)) =
            (url, self.links.clone(), self.overlays.as_ref())
        {
            open_link(links, overlays, url, cx).detach();
        }
    }

    /// Whether "Open in ProtonDB" can open anything.
    pub fn can_open_source(&self) -> bool {
        self.links.is_some()
            && self.overlays.is_some()
            && self
                .state
                .lookup()
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.source_url.trim().is_empty())
    }
}
