//! The ProtonDB actions that change the profile, run by [`LaunchSubTabs`]
//! because they span the card and the autosaved tabs.
//!
//! - **Apply Suggested Env Vars** (`useProtonDbApply`): the group is merged
//!   onto the Environment tab's record (conflicts first go through the
//!   overwrite confirmation). Raw variables land in the tab's draft and save
//!   through its autosave; variables that are an optimization catalog pair
//!   enable that optimization instead, through the service's checked accept,
//!   once the Environment write settled.
//! - **Smart suggestion accept** (`handleAcceptSuggestion`): the autosaved
//!   tabs settle first (Classic saves the draft before the accept rewrites
//!   the profile); then `ProfileWriter::accept_protondb_suggestion`
//!   re-validates and writes it. The Environment tab then refetches the file
//!   and the suggestions reload.

use std::rc::Rc;

use crosshook_view_model::launch::options::protondb::{
    apply_group, apply_status_message, Acceptance, OverwriteResolution, ProtonDbEffect,
    ProtonDbIntent, RecommendationGroup,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::ServiceError;
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::text::one_line;
use gpui::{App, Context};

use super::environment_tab::EnvironmentTab;
use super::protondb_card::ProtonDbCard;
use super::LaunchSubTabs;
use crate::bridge::{call, restore_missing_env};

/// Shown when the launch settings did not settle before an accept.
pub const STILL_SAVING: &str = "Launch settings are still saving. Try again in a moment.";
/// Shown when the Environment write failed before optimizations could be enabled.
pub const NOT_ENABLED: &str =
    "Launch settings could not be saved, so the suggested optimizations were not enabled.";
/// Shown when the environment variables are not loaded (or a switch waits).
pub const NOT_READY: &str = "Launch settings are not loaded yet. Try again in a moment.";
/// Shown while the optimization catalog loads.
pub const CATALOG_LOADING: &str = "Launch optimizations are still loading. Try again in a moment.";

impl LaunchSubTabs {
    /// Shows the card for a Proton method with a Steam App ID (Classic's
    /// `showProtonDbLookup && steamAppId`), else hides it.
    pub(super) fn sync_protondb(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let shown = self
            .profile
            .as_ref()
            .filter(|profile| {
                matches!(
                    profile.method,
                    LaunchMethod::SteamApplaunch | LaunchMethod::ProtonRun
                ) && !profile.steam_app_id.is_empty()
            })
            .map(|profile| {
                (
                    profile.name.clone(),
                    profile.steam_app_id.clone(),
                    profile.trainer_version.clone(),
                )
            });
        card.update(cx, |card, cx| card.sync(shown, cx));
    }

    /// Whether the card may change the profile: the Environment tab shows
    /// the card's profile and no switch waits for its writes.
    pub(crate) fn protondb_editable(&self, cx: &App) -> bool {
        let Some(card) = self.protondb.as_ref() else {
            return false;
        };
        let environment = self.environment.read(cx);
        environment.switching().is_none()
            && environment.profile().is_some()
            && environment.profile() == card.read(cx).profile()
    }

    /// Shows `message` as the card's status line for `session`.
    fn protondb_status(&self, session: u64, message: String, cx: &mut Context<Self>) {
        if let Some(card) = self.protondb.clone() {
            card.update(cx, |card, cx| {
                card.dispatch(ProtonDbIntent::Applied { session, message }, cx);
            });
        }
    }

    /// "Apply Suggested Env Vars" on `group` (card key `key`).
    pub fn protondb_apply(
        &mut self,
        group: RecommendationGroup,
        key: String,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let session = card.read(cx).state().session();
        let current = self.environment.read(cx).current_record();
        let (true, Some(current)) = (self.protondb_editable(cx), current) else {
            self.protondb_status(session, NOT_READY.to_owned(), cx);
            return;
        };
        if card.update(cx, ProtonDbCard::catalog).is_none() {
            self.protondb_status(session, CATALOG_LOADING.to_owned(), cx);
            return;
        }
        let effects = card.update(cx, |card, cx| {
            card.dispatch(
                ProtonDbIntent::RequestApply {
                    group,
                    group_key: key,
                    current,
                },
                cx,
            )
        });
        self.protondb_effects(effects, cx);
    }

    /// A conflict's choice in the overwrite confirmation.
    pub fn protondb_resolve(
        &mut self,
        key: &str,
        resolution: OverwriteResolution,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = self.protondb.clone() {
            card.update(cx, |card, cx| {
                card.dispatch(
                    ProtonDbIntent::SetResolution {
                        key: key.to_owned(),
                        resolution,
                    },
                    cx,
                );
            });
        }
    }

    /// "Apply selected changes".
    pub fn protondb_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let effects = card.update(cx, |card, cx| {
            card.dispatch(ProtonDbIntent::ConfirmOverwrite, cx)
        });
        self.protondb_effects(effects, cx);
    }

    /// "Cancel" on the confirmation.
    pub fn protondb_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.protondb.clone() {
            card.update(cx, |card, cx| {
                card.dispatch(ProtonDbIntent::CancelOverwrite, cx);
            });
        }
    }

    /// Runs the applies the card's view-model asked for.
    fn protondb_effects(&mut self, effects: Vec<ProtonDbEffect>, cx: &mut Context<Self>) {
        for effect in effects {
            if let ProtonDbEffect::Apply {
                group,
                overwrite,
                session,
            } = effect
            {
                self.protondb_run_apply(&group, &overwrite, session, cx);
            }
        }
    }

    fn protondb_run_apply(
        &mut self,
        group: &RecommendationGroup,
        overwrite: &[String],
        session: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let (current, enabled, profile) = {
            let environment = self.environment.read(cx);
            (
                environment.current_record(),
                environment.enabled_option_ids(),
                environment.profile().map(str::to_owned),
            )
        };
        let catalog = card.update(cx, ProtonDbCard::catalog);
        let (true, Some(current), Some(profile), Some(catalog)) =
            (self.protondb_editable(cx), current, profile, catalog)
        else {
            self.protondb_status(session, NOT_READY.to_owned(), cx);
            return;
        };
        let apply = apply_group(&current, &enabled, group, overwrite, &catalog);
        let message = apply_status_message(&apply);
        if apply.env_vars != current {
            let record = apply.env_vars.clone();
            if !self
                .environment
                .update(cx, |tab, cx| tab.replace_record(record, cx))
            {
                self.protondb_status(session, NOT_READY.to_owned(), cx);
                return;
            }
        }
        if apply.toggled_option_ids.is_empty() {
            self.protondb_status(session, message, cx);
            return;
        }
        // The variables a catalog pair replaced come back if their
        // optimization is not enabled.
        let removed: Vec<(String, String)> = current
            .iter()
            .filter(|(key, _)| !apply.env_vars.contains_key(*key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        // Optimizations are enabled once the Environment write is on disk,
        // so the service's write does not race it.
        let enable = Rc::new(PendingEnable {
            profile,
            session,
            ids: apply.toggled_option_ids,
            removed,
            message,
        });
        let weak = cx.entity().downgrade();
        self.environment.update(cx, |tab, cx| {
            tab.settle_then(
                // Runs after the current update: the settle can answer at once.
                Rc::new(move |ok, cx| {
                    let (enable, weak) = (enable.clone(), weak.clone());
                    cx.defer(move |cx| {
                        weak.update(cx, |this, cx| this.protondb_enable(&enable, ok, cx))
                            .ok();
                    });
                }),
                cx,
            );
        });
    }

    /// Enables the optimizations through the checked accept, one after the
    /// other, on the profile the apply was made on.
    fn protondb_enable(&mut self, enable: &PendingEnable, settled: bool, cx: &mut Context<Self>) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        if !settled {
            self.protondb_restore(enable, cx);
            self.protondb_status(enable.session, NOT_ENABLED.to_owned(), cx);
            return;
        }
        let port = card.read(cx).port();
        let (name, ids) = (enable.profile.clone(), enable.ids.clone());
        let work = async move {
            for entry_id in ids {
                port.accept(name.clone(), Acceptance::Catalog { entry_id })
                    .await?;
            }
            Ok::<(), ServiceError>(())
        };
        let enable = enable.clone();
        call(cx, work, move |this: &mut Self, result, cx| {
            let text = match result {
                Ok(()) => enable.message.clone(),
                Err(error) => {
                    this.protondb_restore(&enable, cx);
                    format!(
                        "Could not enable the suggested optimizations: {}",
                        error.message
                    )
                }
            };
            this.protondb_status(enable.session, text, cx);
            if this.shows(&enable.profile) {
                card.update(cx, ProtonDbCard::load_suggestions);
                this.environment
                    .update(cx, EnvironmentTab::refresh_if_clean);
            }
        })
        .detach();
    }

    /// Puts back the variables of a failed enable: through the Environment
    /// tab when it shows that profile, else written to that profile through
    /// the Environment save (revision-checked; a value saved since is kept),
    /// so a switch cannot lose them.
    fn protondb_restore(&mut self, enable: &PendingEnable, cx: &mut Context<Self>) {
        let (profile, removed) = (enable.profile.clone(), enable.removed.clone());
        if removed.is_empty()
            || self.environment.update(cx, |tab, cx| {
                tab.restore_missing(&profile, removed.clone(), cx)
            })
        {
            return;
        }
        let work = restore_missing_env(self.host.port.clone(), profile, removed);
        let name = enable.profile.clone();
        call(cx, work, move |this: &mut Self, result, cx| {
            let Err(error) = result else {
                return;
            };
            tracing::warn!(error = %error.message, "restoring ProtonDB-replaced variables failed");
            // The profile may not be shown any more: tell the user with a toast.
            if let Some(overlays) = this.host.overlays.as_ref() {
                overlays.toast(
                    ToastSpec::error(format!(
                        "Could not restore the environment variables of \"{}\": {}",
                        one_line(&name, 80),
                        one_line(&error.message, 160)
                    )),
                    cx,
                );
            }
        })
        .detach();
    }

    /// Whether profile `name` is the one shown.
    fn shows(&self, name: &str) -> bool {
        self.profile.as_ref().map(|profile| profile.name.as_str()) == Some(name)
    }

    /// "Enable", "Apply" or "Overwrite" on a smart suggestion.
    pub fn protondb_accept(&mut self, acceptance: Acceptance, cx: &mut Context<Self>) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let Some(name) = card.read(cx).profile().map(str::to_owned) else {
            return;
        };
        if !self.protondb_editable(cx) {
            let session = card.read(cx).state().session();
            card.update(cx, |card, cx| {
                card.dispatch(
                    ProtonDbIntent::AcceptFinished {
                        session,
                        result: Err(NOT_READY.to_owned()),
                    },
                    cx,
                );
            });
            return;
        }
        let effects = card.update(cx, |card, cx| {
            card.dispatch(ProtonDbIntent::BeginAccept, cx)
        });
        let Some(session) = effects.iter().find_map(|effect| match effect {
            ProtonDbEffect::Accept { session } => Some(*session),
            _ => None,
        }) else {
            return;
        };
        let weak = cx.entity().downgrade();
        self.settle_then(
            // Runs after the current update: the settle can answer at once.
            Rc::new(move |ok, cx| {
                let (acceptance, name, weak) = (acceptance.clone(), name.clone(), weak.clone());
                cx.defer(move |cx| {
                    weak.update(cx, |this, cx| {
                        this.protondb_accept_settled(name, session, acceptance, ok, cx);
                    })
                    .ok();
                });
            }),
            cx,
        );
    }

    /// Writes the accept on profile `name`, where the user clicked it.
    fn protondb_accept_settled(
        &mut self,
        name: String,
        session: u64,
        acceptance: Acceptance,
        settled: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        if !settled {
            card.update(cx, |card, cx| {
                card.dispatch(
                    ProtonDbIntent::AcceptFinished {
                        session,
                        result: Err(STILL_SAVING.to_owned()),
                    },
                    cx,
                );
            });
            return;
        }
        let accept = card.read(cx).port().accept(name.clone(), acceptance);
        call(cx, accept, move |this: &mut Self, result, cx| {
            // A profile the user left keeps the write; this view adopts
            // nothing (the card drops the other session's result). A failure
            // keeps the suggestions (and its error) shown.
            let adopt = result.is_ok() && this.shows(&name);
            card.update(cx, |card, cx| {
                card.dispatch(
                    ProtonDbIntent::AcceptFinished {
                        session,
                        result: result.map_err(|error| error.message),
                    },
                    cx,
                );
                if adopt {
                    card.load_suggestions(cx);
                }
            });
            if adopt {
                this.environment
                    .update(cx, EnvironmentTab::refresh_if_clean);
            }
        })
        .detach();
    }
}

/// An apply's optimizations waiting for the Environment write.
#[derive(Clone)]
struct PendingEnable {
    /// The profile the apply was made on.
    profile: String,
    /// The card session that started it.
    session: u64,
    /// The optimizations to enable.
    ids: Vec<String>,
    /// The variables the catalog pairs replaced.
    removed: Vec<(String, String)>,
    /// The status line on success.
    message: String,
}
