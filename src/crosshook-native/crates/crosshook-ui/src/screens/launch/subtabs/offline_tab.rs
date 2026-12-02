//! The Offline sub-tab's state and service calls: the readiness check, the
//! stored trainer-hash update and the launch-path warnings, over the
//! view-model's [`OfflineTabState`] and the [`LaunchOptionsPort`].
//!
//! Parity oracle: React `OfflineTabContent.tsx` with `useLaunchState.ts` (the
//! readiness effect, `updateStoredTrainerHash`,
//! `dismissTrainerHashCommunityWarning` and `reset`). The drawing is in
//! [`view`].
//!
//! - **Readiness.** A check runs when the shown profile has a trainer host
//!   path and launches through Proton or Steam (the view-model gates it);
//!   [`OfflineTab::sync_profile`] is called again whenever any of the three
//!   changes, and [`OfflineTab::recheck`] on a resync.
//! - **Stale results.** The view-model's generation drops every result of a
//!   profile the user left, so a profile switch lets nothing late land.
//! - **Launch path.** The host forwards a started launch's advisories with
//!   [`OfflineTab::set_launch_warnings`] and a sessions reset with
//!   [`OfflineTab::clear`].
//!
//! Runtime-only: nothing persists.

mod view;

pub(super) use view::build;

use std::rc::Rc;

use crosshook_view_model::launch::options::{OfflineEffect, OfflineIntent, OfflineTabState};
use crosshook_view_model::launch::warnings::LaunchWarning;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::ViewModel as _;
use gpui::Context;

use crate::bridge::{call, LaunchOptionsPort};

/// The Offline sub-tab of one profile.
pub struct OfflineTab {
    port: Rc<dyn LaunchOptionsPort>,
    state: OfflineTabState,
    /// The profile shown, with its trainer host path and method, as last synced.
    synced: (String, String, LaunchMethod),
}

impl OfflineTab {
    /// An idle tab over `port`: nothing loaded, nothing running.
    pub fn new(port: Rc<dyn LaunchOptionsPort>) -> Self {
        Self {
            port,
            state: OfflineTabState::new(),
            synced: (String::new(), String::new(), LaunchMethod::Native),
        }
    }

    /// The view-model (the view reads it; tests too).
    pub fn state(&self) -> &OfflineTabState {
        &self.state
    }

    /// Applies `intent` and runs the effects it asks for.
    pub fn apply(&mut self, intent: OfflineIntent, cx: &mut Context<Self>) {
        let effects = self.state.reduce(intent);
        self.run(effects, cx);
        cx.notify();
    }

    fn run(&mut self, effects: Vec<OfflineEffect>, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                OfflineEffect::CheckReadiness {
                    generation,
                    profile_name,
                } => {
                    let work = self.port.offline_readiness(profile_name);
                    call(cx, work, move |tab: &mut Self, result, cx| {
                        tab.apply(
                            match result {
                                Ok(report) => OfflineIntent::Loaded { generation, report },
                                Err(error) => OfflineIntent::Failed { generation, error },
                            },
                            cx,
                        );
                    })
                    .detach();
                }
                OfflineEffect::VerifyTrainerHash {
                    generation,
                    profile_name,
                } => {
                    let work = self.port.verify_trainer_hash(profile_name);
                    call(cx, work, move |tab: &mut Self, result, cx| {
                        tab.apply(
                            match result {
                                Ok(hash) => OfflineIntent::HashVerified { generation, hash },
                                Err(error) => OfflineIntent::HashUpdateFailed {
                                    generation,
                                    message: error.message,
                                },
                            },
                            cx,
                        );
                    })
                    .detach();
                }
            }
        }
    }

    /// Shows `profile_name` with its trainer host path (`trainer_host_path`,
    /// blank when it has none) launching with `method`. The first call, and
    /// every call whose three values changed, runs Classic's profile effect:
    /// a readiness check when the profile qualifies.
    pub fn sync_profile(
        &mut self,
        profile_name: &str,
        trainer_host_path: &str,
        method: LaunchMethod,
        cx: &mut Context<Self>,
    ) {
        let next = (
            profile_name.trim().to_owned(),
            trainer_host_path.trim().to_owned(),
            method,
        );
        if next == self.synced {
            return;
        }
        self.synced = next.clone();
        self.apply(
            OfflineIntent::ProfileChanged {
                profile_name: next.0,
                trainer_host_path: next.1,
                method: next.2,
            },
            cx,
        );
    }

    /// Re-runs the profile effect for the shown profile (a resync): the report
    /// on screen stays while the new check runs.
    pub fn recheck(&mut self, cx: &mut Context<Self>) {
        let (name, path, method) = self.synced.clone();
        self.apply(
            OfflineIntent::ProfileChanged {
                profile_name: name,
                trainer_host_path: path,
                method,
            },
            cx,
        );
    }

    /// The user chose **Update stored hash**.
    pub fn update_stored_hash(&mut self, cx: &mut Context<Self>) {
        self.apply(OfflineIntent::UpdateStoredHash, cx);
    }

    /// The user chose **Dismiss** on the community trainer-hash warning.
    pub fn dismiss_community_warning(&mut self, cx: &mut Context<Self>) {
        self.apply(OfflineIntent::DismissCommunityWarning, cx);
    }

    /// A launch of the shown profile started with `warnings`: they replace
    /// the launch-path warnings list.
    pub fn set_launch_warnings(&mut self, warnings: Vec<LaunchWarning>, cx: &mut Context<Self>) {
        self.apply(OfflineIntent::PathWarnings(warnings), cx);
    }

    /// The sessions were reset: everything but the profile clears.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.apply(OfflineIntent::Clear, cx);
    }

    /// No profile is shown: everything clears and the profile is forgotten,
    /// so showing the same profile again re-runs its readiness check.
    pub fn unload(&mut self, cx: &mut Context<Self>) {
        self.synced = (String::new(), String::new(), LaunchMethod::Native);
        self.apply(OfflineIntent::Clear, cx);
    }
}
