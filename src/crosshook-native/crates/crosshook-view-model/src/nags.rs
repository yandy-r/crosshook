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
use crate::settings::runtime_services::BackgroundProtection;
use crate::{ServiceError, ViewModel};

/// Where nags and banners are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Surface {
    /// The Library page.
    Library,
    /// The Host tools page (YAN-791).
    HostTools,
    /// The launch area: Hero Detail's Launch options tab and its panels.
    Launch,
    /// Settings shows no nag; its Reset dismissed tips action reads the
    /// registry.
    Settings,
}

/// The most characters of one guidance line a banner shows (a description,
/// an install command or a link). The bridge offers no install command longer
/// than this, so the Copy button never puts text on the clipboard that the
/// banner cut off.
pub const MAX_GUIDANCE_LINE: usize = 240;

/// Stable id of a dismissible nag and the key the service persists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NagId {
    /// Missing umu-run guidance (`umu_run`).
    UmuInstall,
    /// Steam Deck caveats (`steam_deck_caveats`).
    SteamDeckCaveats,
    /// A missing host tool, by catalog tool id.
    Tool(String),
    /// The nested-gamescope notice; never persisted.
    GamescopeSession,
}

impl NagId {
    /// The key the service writes: the SQLite `tool_id` (the umu and Steam
    /// Deck keys are also the settings timestamps).
    ///
    /// [`Self::GamescopeSession`] is never sent to the service and has no key.
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::UmuInstall => Some("umu_run"),
            Self::SteamDeckCaveats => Some("steam_deck_caveats"),
            Self::Tool(id) => Some(id),
            Self::GamescopeSession => None,
        }
    }

    /// Whether the service persists a dismissal of this nag. A nag that is
    /// not persisted is dismissed for this session only.
    #[must_use]
    pub fn persists(&self) -> bool {
        !matches!(self, Self::GamescopeSession)
    }
}

/// Actionable install guidance (the umu nag and tool nags). Untrusted text
/// from the catalog: the bridge keeps only single-line commands and
/// allow-listed links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallGuidance {
    /// Human-readable description of what to install.
    pub description: String,
    /// Host shell command to run, when the catalog has one.
    pub install_command: Option<String>,
    /// Documentation link, when it passed the bridge's allow-list.
    pub docs_url: Option<String>,
}

/// The known limitations on Steam Deck (SteamOS 3.7+ Game Mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckCaveats {
    /// Summary of the caveat context.
    pub description: String,
    /// Individual caveats.
    pub items: Vec<String>,
    /// Upstream issue tracker, when it passed the bridge's allow-list.
    pub docs_url: Option<String>,
}

/// A missing host tool the user can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolNag {
    /// Catalog tool id; the dismissal key.
    pub tool_id: String,
    /// Display name from the catalog.
    pub display_name: String,
    /// Whether the readiness catalog marks the tool required.
    pub is_required: bool,
    /// Install guidance, when one applies (Flatpak) and was not dismissed.
    pub guidance: Option<InstallGuidance>,
}

impl ToolNag {
    /// The nag's id.
    #[must_use]
    pub fn id(&self) -> NagId {
        NagId::Tool(self.tool_id.clone())
    }
}

/// Platform facts, runtime-only, read by the bridge off the UI thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatformFacts {
    /// Running inside the Flatpak sandbox.
    pub flatpak: bool,
    /// Steam Deck (SteamOS), Desktop or Game Mode.
    pub steam_deck: bool,
    /// Inside a gamescope session (`GAMESCOPE_WAYLAND_DISPLAY` is set).
    pub gamescope: bool,
    /// `unshare --net` works for this user (network isolation).
    pub unshare_net: bool,
    /// Flatpak background protection (the compact indicator).
    pub background: BackgroundProtection,
}

/// The facts re-read between probes: an environment read and the
/// background-portal holder, no host command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatformLive {
    /// Inside a gamescope session now.
    pub gamescope: bool,
    /// The background-protection state now.
    pub background: BackgroundProtection,
}

/// What the readiness probe reported. Persisted dismissals are already
/// applied by the service: guidance that was dismissed is absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readiness {
    /// When the probe ran, as a display label.
    pub checked_at: Option<String>,
    /// umu-run is missing and an install command applies (Flatpak).
    pub umu: Option<InstallGuidance>,
    /// The host is a Steam Deck and the caveats were not dismissed.
    pub deck_caveats: Option<DeckCaveats>,
    /// The missing tools, in catalog order.
    pub tools: Vec<ToolNag>,
    /// A Steam installation was found.
    pub steam_client: bool,
    /// umu-run resolves on the host.
    pub umu_available: bool,
}

/// What the platform status banner shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatformStatus {
    /// Running inside the Flatpak sandbox.
    pub flatpak: bool,
    /// Steam Deck (SteamOS).
    pub steam_deck: bool,
    /// Inside a gamescope session.
    pub gamescope: bool,
    /// `unshare --net` works for this user.
    pub unshare_net: bool,
    /// A Steam installation was found.
    pub steam_client: bool,
    /// umu-run resolves on the host.
    pub umu_available: bool,
    /// Flatpak background protection (the compact indicator).
    pub background: BackgroundProtection,
}

/// Everything the registry decides from, as the bridge loads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NagInputs {
    /// The readiness probe.
    pub readiness: Readiness,
    /// The platform facts.
    pub platform: PlatformFacts,
    /// Keys with a persisted dismissal: the settings timestamps and the
    /// active SQLite rows, as one set of `tool_id`s.
    pub persisted_dismissals: BTreeSet<String>,
}

impl NagInputs {
    /// The banner's view of the inputs.
    #[must_use]
    pub fn platform_status(&self) -> PlatformStatus {
        PlatformStatus {
            flatpak: self.platform.flatpak,
            steam_deck: self.platform.steam_deck,
            gamescope: self.platform.gamescope,
            unshare_net: self.platform.unshare_net,
            steam_client: self.readiness.steam_client,
            umu_available: self.readiness.umu_available,
            background: self.platform.background,
        }
    }
}

/// One active nag, with what its banner shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nag {
    /// Install umu-launcher on the host.
    UmuInstall(InstallGuidance),
    /// The Steam Deck caveats.
    SteamDeckCaveats(DeckCaveats),
    /// A missing host tool.
    Tool(ToolNag),
}

impl Nag {
    /// The nag's id.
    #[must_use]
    pub fn id(&self) -> NagId {
        match self {
            Self::UmuInstall(_) => NagId::UmuInstall,
            Self::SteamDeckCaveats(_) => NagId::SteamDeckCaveats,
            Self::Tool(tool) => tool.id(),
        }
    }

    /// The install guidance, for nags that have one.
    #[must_use]
    pub fn guidance(&self) -> Option<&InstallGuidance> {
        match self {
            Self::UmuInstall(guidance) => Some(guidance),
            Self::Tool(tool) => tool.guidance.as_ref(),
            Self::SteamDeckCaveats(_) => None,
        }
    }
}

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
mod reset_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_support;
