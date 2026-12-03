//! The nag registry (YAN-904, M3-12): one pure place that decides which
//! readiness nags and platform banners are active on each surface.
//!
//! Parity oracle: Classic `hooks/useOnboarding.ts` and
//! `components/wizard/WizardReviewSummary.tsx` (umu install guidance and
//! Steam Deck caveats), `components/pages/HostToolsPage.tsx` (per-tool
//! reminders) and `hooks/useLaunchPrefixDependencyGate.ts` (the gamescope
//! session check).
//!
//! The service removes guidance dismissed in settings or SQLite before the
//! snapshot reaches the registry, as it does for Classic. The registry
//! layers the session-only dismissals on top (runtime-only), decides what
//! each [`Surface`] shows, and runs dismissals optimistically: a nag hides
//! in the reduce that asks for the dismissal and comes back, with the
//! error, when the write fails.

use std::collections::BTreeSet;

use crate::launch::LaunchMethod;
use crate::{ServiceError, ViewModel};

mod snapshot;
mod types;
pub use snapshot::{AsGiven, GuidanceText};
pub use types::{
    DeckCaveats, InstallGuidance, Nag, NagId, NagInputs, PlatformFacts, PlatformLive,
    PlatformStatus, Readiness, Surface, ToolNag, MAX_GUIDANCE_LINE,
};

/// Service calls the bridge executes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Probe readiness (the `host-readiness` job) and read the platform
    /// facts and the persisted dismissals. Older answers are ignored.
    Load(u64),
    /// Re-read the gamescope session flag and the background-protection
    /// state without probing.
    RefreshPlatform(u64),
    /// Persist a dismissal (settings and metadata).
    Dismiss(NagId),
    /// Clear every persisted dismissal (settings and metadata).
    ResetDismissals,
}

/// User actions and service results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Mount, a bus resync, or after a reset: probe.
    Reload,
    /// Before a launch, when the launch panels open, and when the
    /// background protection changes.
    RefreshPlatform,
    /// The probe answered.
    Loaded(u64, Result<NagInputs, ServiceError>),
    /// The live platform facts answered.
    PlatformLoaded(u64, PlatformLive),
    /// Dismiss a nag. It hides at once; the service writes in the
    /// background.
    Dismiss(NagId),
    /// The dismissal write answered.
    Dismissed(NagId, Result<(), ServiceError>),
    /// Restore every dismissed tip.
    ResetDismissals,
    /// The reset answered.
    DismissalsReset(Result<(), ServiceError>),
    /// Drop the reported write errors (the view showed them). A probe
    /// failure is kept until the next probe succeeds.
    ClearErrors,
}

/// The nag registry: what is active where, and the in-flight dismissals.
#[derive(Debug, Default)]
pub struct NagRegistry {
    inputs: Option<NagInputs>,
    load_error: Option<ServiceError>,
    request: u64,
    platform_request: u64,
    /// The live-refresh counter when the current probe was requested: a live
    /// answer with a higher id was requested after the probe, so it wins over
    /// the probe's snapshot of the same facts (ordered by request, not by when
    /// each read ran; the next refresh corrects any overlap).
    probe_marker: u64,
    /// The marker of the probe whose answer is shown: a live answer requested
    /// at or before it is ordered before those facts and is dropped, whenever
    /// it arrives.
    loaded_marker: u64,
    /// The newest live observation (its request id), kept even before the
    /// first probe answers so a refresh that lands meanwhile is not lost.
    live: Option<(u64, PlatformLive)>,
    /// Nags hidden now: session-only, in flight, or dismissed this session.
    hidden: BTreeSet<NagId>,
    /// Dismissals whose write has not answered.
    pending: BTreeSet<NagId>,
    /// Persisted dismissals asked for while a reset runs: hidden at once,
    /// written once the reset answers, so the reset cannot clear them.
    queued: BTreeSet<NagId>,
    dismiss_error: Option<(NagId, ServiceError)>,
    resetting: bool,
    reset_error: Option<ServiceError>,
    /// A reset succeeded and no probe has succeeded since: the shown inputs
    /// still lack the guidance the service removed for the old dismissals.
    reload_needed: bool,
    /// A probe was requested and its answer has not arrived.
    probing: bool,
    /// How many probes answered (success or failure), so a page that shares
    /// this probe can tell a new answer from one it already saw.
    answered: u64,
}

impl NagRegistry {
    /// The active nags of `surface`, in show order: umu, Steam Deck, tools.
    ///
    /// The Library shows the umu and Steam Deck nags. Host tools shows every
    /// nag. The launch area shows the umu nag only when the resolved
    /// `method` runs through umu (`proton_run`), the Steam Deck nag, and the
    /// missing tools that are required or come with install guidance.
    /// Settings shows none.
    ///
    /// A nag whose key has an active persisted dismissal (a settings
    /// timestamp or a SQLite row) shows on no surface, like one dismissed
    /// this session. The service already removes the umu and Steam Deck
    /// guidance; for tools it removes only the guidance and keeps the row,
    /// so a required tool (shown without guidance) would otherwise come back
    /// after a restart despite its 90-day dismissal.
    #[must_use]
    pub fn nags_for(&self, surface: Surface, method: Option<LaunchMethod>) -> Vec<Nag> {
        let Some(inputs) = &self.inputs else {
            return Vec::new();
        };
        let mut nags = Vec::new();
        let umu_applies = match surface {
            Surface::Launch => method == Some(LaunchMethod::ProtonRun),
            Surface::Library | Surface::HostTools => true,
            Surface::Settings => false,
        };
        if umu_applies
            && !self.hidden.contains(&NagId::UmuInstall)
            && !inputs.persisted_dismissals.contains("umu_run")
        {
            if let Some(guidance) = &inputs.readiness.umu {
                nags.push(Nag::UmuInstall(guidance.clone()));
            }
        }
        if surface != Surface::Settings
            && !self.hidden.contains(&NagId::SteamDeckCaveats)
            && !inputs.persisted_dismissals.contains("steam_deck_caveats")
        {
            if let Some(caveats) = &inputs.readiness.deck_caveats {
                nags.push(Nag::SteamDeckCaveats(caveats.clone()));
            }
        }
        if matches!(surface, Surface::HostTools | Surface::Launch) {
            nags.extend(
                inputs
                    .readiness
                    .tools
                    .iter()
                    .filter(|tool| {
                        surface == Surface::HostTools || tool.is_required || tool.guidance.is_some()
                    })
                    // Dismissed this session, or persisted (settings or SQLite).
                    .filter(|tool| {
                        !self.hidden.contains(&tool.id())
                            && !inputs.persisted_dismissals.contains(&tool.tool_id)
                    })
                    .cloned()
                    .map(Nag::Tool),
            );
        }
        nags
    }

    /// Whether `id` is dismissed: hidden this session (including a write still
    /// in flight or queued behind a reset) or persisted in settings or SQLite.
    /// A surface that draws its own guidance (the wizard's Review stage) hides
    /// it with this, so every surface follows the same dismissals.
    #[must_use]
    pub fn is_dismissed(&self, id: &NagId) -> bool {
        self.hidden.contains(id)
            || id.key().is_some_and(|key| {
                self.inputs
                    .as_ref()
                    .is_some_and(|inputs| inputs.persisted_dismissals.contains(key))
            })
    }

    /// Whether the nested-gamescope banner shows: the session runs inside
    /// gamescope and the banner was not dismissed this session.
    #[must_use]
    pub fn gamescope_banner(&self) -> bool {
        self.inputs
            .as_ref()
            .is_some_and(|inputs| inputs.platform.gamescope)
            && !self.hidden.contains(&NagId::GamescopeSession)
    }

    /// The platform status, once the first probe answered.
    #[must_use]
    pub fn platform_status(&self) -> Option<PlatformStatus> {
        self.inputs.as_ref().map(NagInputs::platform_status)
    }

    /// When the readiness probe ran.
    #[must_use]
    pub fn checked_at(&self) -> Option<&str> {
        self.inputs.as_ref()?.readiness.checked_at.as_deref()
    }

    /// Whether the first probe answered.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.inputs.is_some()
    }

    /// Whether Reset dismissed tips would change anything: a persisted
    /// dismissal exists, or a nag was dismissed this session; no reset is
    /// running and no dismissal write is in flight (a reset that ran between
    /// a dismissal and its write would be undone by that write).
    #[must_use]
    pub fn can_reset(&self) -> bool {
        if self.resetting || !self.pending.is_empty() {
            return false;
        }
        self.inputs
            .as_ref()
            .is_some_and(|inputs| !inputs.persisted_dismissals.is_empty())
            || self.hidden.iter().any(NagId::persists)
    }

    /// Why the last probe failed; the previous inputs stay shown. Clears
    /// when the next probe succeeds.
    #[must_use]
    pub fn load_error(&self) -> Option<&ServiceError> {
        self.load_error.as_ref()
    }

    /// The dismissal whose write failed; its nag is shown again.
    #[must_use]
    pub fn dismiss_error(&self) -> Option<(NagId, &ServiceError)> {
        self.dismiss_error
            .as_ref()
            .map(|(id, error)| (id.clone(), error))
    }

    /// Why the last reset failed.
    #[must_use]
    pub fn reset_error(&self) -> Option<&ServiceError> {
        self.reset_error.as_ref()
    }

    /// Whether to offer a retry of the readiness probe: a reset succeeded,
    /// every probe since failed, and none is running. Until a probe
    /// succeeds, the restored umu and Steam Deck tips are missing from the
    /// shown inputs (the service had removed them).
    #[must_use]
    pub fn needs_retry(&self) -> bool {
        self.reload_needed && !self.probing && self.load_error.is_some()
    }

    /// Whether a reset is running.
    #[must_use]
    pub fn is_resetting(&self) -> bool {
        self.resetting
    }

    /// Whether a readiness probe is running.
    #[must_use]
    pub fn is_probing(&self) -> bool {
        self.probing
    }

    /// How many readiness probes answered so far (success or failure). The
    /// Host Tools page re-reads the persisted snapshot after each new one,
    /// and shows [`Self::load_error`] when it failed.
    #[must_use]
    pub fn probe_answers(&self) -> u64 {
        self.answered
    }

    fn reload(&mut self) -> Vec<Effect> {
        self.request += 1;
        self.probing = true;
        self.probe_marker = self.platform_request;
        vec![Effect::Load(self.request)]
    }

    /// Starts the writes queued while a reset ran.
    fn flush_queued(&mut self) -> Vec<Effect> {
        let queued = std::mem::take(&mut self.queued);
        self.pending.extend(queued.iter().cloned());
        queued.into_iter().map(Effect::Dismiss).collect()
    }

    /// Applies `live` to the loaded facts.
    fn apply_live(inputs: &mut NagInputs, live: PlatformLive) {
        inputs.platform.gamescope = live.gamescope;
        inputs.platform.background = live.background;
    }
}

impl ViewModel for NagRegistry {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Reload => return self.reload(),
            Intent::RefreshPlatform => {
                self.platform_request += 1;
                return vec![Effect::RefreshPlatform(self.platform_request)];
            }
            Intent::Loaded(id, result) if id == self.request => match result {
                Ok(mut inputs) => {
                    self.answered += 1;
                    self.probing = false;
                    self.reload_needed = false;
                    // Ordered by request: a refresh requested after this probe
                    // (a higher id than the marker) wins over its snapshot.
                    if let Some((live_id, live)) = self.live {
                        if live_id > self.probe_marker {
                            Self::apply_live(&mut inputs, live);
                        }
                    }
                    self.inputs = Some(inputs);
                    self.loaded_marker = self.probe_marker;
                    self.load_error = None;
                }
                Err(error) => {
                    self.answered += 1;
                    self.probing = false;
                    self.load_error = Some(error);
                }
            },
            // Facts are ordered by request: the newest refresh wins, and one
            // requested before the shown probe started never overwrites it.
            Intent::PlatformLoaded(id, live)
                if id == self.platform_request && id > self.loaded_marker =>
            {
                self.live = Some((id, live));
                if let Some(inputs) = self.inputs.as_mut() {
                    Self::apply_live(inputs, live);
                }
            }
            Intent::Dismiss(id) if !self.hidden.contains(&id) => {
                self.hidden.insert(id.clone());
                if id.persists() && self.resetting {
                    // A write now could land before the reset and be cleared
                    // by it: queue it until the reset answers.
                    self.queued.insert(id);
                    self.dismiss_error = None;
                } else if id.persists() {
                    self.pending.insert(id.clone());
                    self.dismiss_error = None;
                    return vec![Effect::Dismiss(id)];
                }
            }
            // Only a write still in flight is answered: a late answer to a
            // dismissal a reset already cleared is nothing to show or undo.
            Intent::Dismissed(id, Ok(())) if self.pending.contains(&id) => {
                self.pending.remove(&id);
            }
            Intent::Dismissed(id, Err(error)) if self.pending.contains(&id) => {
                self.pending.remove(&id);
                self.hidden.remove(&id);
                self.dismiss_error = Some((id, error));
            }
            Intent::ResetDismissals if self.can_reset() => {
                self.resetting = true;
                self.reset_error = None;
                return vec![Effect::ResetDismissals];
            }
            // Only the reset this registry started is answered.
            Intent::DismissalsReset(Ok(())) if self.resetting => {
                self.resetting = false;
                // The persisted tips come back; a session-only dismissal (the
                // gamescope notice) is not a tip and stays hidden, and one
                // asked for during the reset stays hidden until its write
                // answers.
                let queued = &self.queued;
                self.hidden
                    .retain(|id| !id.persists() || queued.contains(id));
                self.pending.clear();
                self.dismiss_error = None;
                if let Some(inputs) = self.inputs.as_mut() {
                    inputs.persisted_dismissals.clear();
                }
                self.reload_needed = true;
                let mut effects = self.reload();
                effects.extend(self.flush_queued());
                return effects;
            }
            Intent::DismissalsReset(Err(error)) if self.resetting => {
                self.resetting = false;
                self.reset_error = Some(error);
                return self.flush_queued();
            }
            Intent::ClearErrors => {
                // A failed probe is state, not a notice: it clears when the
                // next probe succeeds, never with a toast for something else.
                self.dismiss_error = None;
                self.reset_error = None;
            }
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod probe_tests;
#[cfg(test)]
mod reset_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_support;
