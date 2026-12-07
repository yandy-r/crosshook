//! The onboarding wizard (YAN-870, M3-07): five guided stages that create a
//! first profile, with readiness checks on the review stage.
//!
//! Parity oracle: Classic `OnboardingWizard.tsx`, `useOnboarding.ts`,
//! `components/onboarding/*` and `components/wizard/*`
//! (`wizardSteps.ts`, `wizardValidation.ts`, `profileCreateSeed.ts`,
//! `checkBadges.ts`, `WizardReviewSummary.tsx`) and
//! `components/ReadinessChecklist.tsx`.
//!
//! The wizard owns only its own state: the stage, the readiness result and
//! the save flow. The draft being edited lives in the profile editor
//! (`crate::profile::editor`); the stage bodies reuse its sections
//! ([`OnboardingStage::editor_section`]), the review step reads
//! [`required_fields`] over it, and [`apply_seed`] fills it from the game the
//! wizard was opened from. Nothing is persisted until the user saves on the
//! review stage, as in Classic.
//!
//! # Flow
//!
//! - `Open` resets the wizard (unless a save or dismiss is in flight, when
//!   it is ignored) and emits [`OnboardingEffect::LoadCachedSnapshot`]
//!   then [`OnboardingEffect::CheckReadiness`]: the review shows the cached
//!   snapshot first while the probe runs in the background (Classic ran the
//!   probe only on Run Checks).
//! - A failed probe keeps the snapshot and adds [`STALE_NOTE`]; an answer to
//!   an older probe, or a cache read of an earlier opening, is dropped by
//!   [`RequestId`].
//! - `Save` does nothing unless every required field is satisfied (`ready`),
//!   guards a blank or duplicate name, then emits
//!   [`OnboardingEffect::SaveDraft`]; once saved, the wizard dismisses
//!   onboarding and closes with the new profile's name. There is no
//!   "completed" stage: the save closes the wizard.
//! - A save error stays until the draft changes (`DraftEdited`, sent by the
//!   host when the draft differs from the one that failed) or the next Save,
//!   whichever comes first; the duplicate-name banner is cleared by
//!   `NameEdited`. Classic cleared the profile error only on the next
//!   operation; the editor's own refusals (a field error on another stage)
//!   have no other way to leave the banner once the field is fixed.
//! - The Review stage edits a launch draft before the first save (Classic's
//!   create mode): the bundled preset picker and the custom environment
//!   variables ([`crate::profile::launch_draft`]). The host sends
//!   `Launch(Mount)` when it opens the wizard, which asks for the bundled
//!   catalog ([`OnboardingEffect::LoadBundledPresets`]); the picker is locked
//!   while a save or dismiss runs ([`OnboardingWizard::preset_locked`]). The
//!   save reads [`OnboardingWizard::launch`] and stamps it on the new
//!   profile; `Open` and `Abandon` reset it.
//! - `GoToStage` jumps to any stage the method has (a required-field row, or
//!   the editor asking to focus a field on another stage); `Abandon` resets
//!   to closed when the host's modal closed by another path, without
//!   dismissing onboarding.
//! - `Skip` dismisses onboarding and closes without a name. Classic left the
//!   wizard open without a message when `dismiss_onboarding` failed; the
//!   native wizard closes anyway, so a settings write failure never traps
//!   the user (the dismiss is retried at the next start because onboarding
//!   stays un-dismissed).
//!
//! # Not part of this wizard
//!
//! Nag dismissals (the umu install guidance, the Steam Deck caveats and the
//! per-tool readiness reminders) belong to M3-12 and are not handled here;
//! the onboarding service already filters out dismissed guidance before it
//! reaches [`ReadinessSnapshot`].
//!
//! Classic re-runs `batch_validate_profiles` and `check_version_status` after
//! the wizard is dismissed. The native app needs no such step from the
//! wizard: the profile writer invalidates the cached health snapshot on a
//! full save and publishes `profiles-changed`, which the native Hero and
//! Library views already handle (`bridge::hero_intents`,
//! `bridge::library_intents`; the Hero re-reads its profile's health), and no
//! native handler runs a batch re-validation or a version check on that
//! event.
//!
//! # Storage
//!
//! Everything here is runtime-only (stage, readiness result, banners, the
//! saving flag, the launch draft until it is saved with the profile). `dismiss_onboarding` writes `onboarding_completed` to
//! `settings.toml` and the profile goes through the profile writer; both are
//! effects the bridge runs.

#[cfg(feature = "app")]
pub(crate) mod app;
mod readiness;
mod seed;
mod steps;
mod types;
mod validation;

pub use readiness::{
    category_label, group_tools, has_install_help, last_checked_text, run_checks_label,
    severity_badge, summary_line, tool_badge, BadgeTone, CheckSeverity, DeckCaveats, HostToolRow,
    ReadinessCheck, ReadinessSnapshot, ToolBadge, ToolGroup, UmuGuidance, RUN_CHECKS_HINT,
};
pub use seed::{apply_seed, ProfileCreateSeed};
pub use steps::OnboardingStage;
pub use types::{OnboardingEffect, OnboardingIntent, ReadinessView, RequestId, SnapshotSource};
pub use validation::{all_satisfied, first_missing, required_fields, RequiredField};

use crate::launch::LaunchMethod;
use crate::profile::launch_draft::{
    LaunchDraft, LaunchDraftEffect, LaunchDraftIntent, LaunchDraftModel,
};
use crate::ViewModel;

/// The Save button label while nothing is in flight (also the review stage's
/// confirm label).
const SAVE_PROFILE_LABEL: &str = "Save Profile";

/// Shown next to a snapshot when the latest probe could not run.
pub const STALE_NOTE: &str = "Showing the last saved results. The check could not run.";
/// The probe error when the backend gave no message (Classic).
pub const CHECK_FAILED: &str = "Failed to run readiness checks.";
/// The save error when the profile writer gave no message.
pub const SAVE_FAILED: &str = "Failed to save the profile.";

/// The service's error message, or `fallback` when it is blank.
fn message_or(error: crate::ServiceError, fallback: &str) -> String {
    if error.message.trim().is_empty() {
        fallback.to_owned()
    } else {
        error.message
    }
}

/// The duplicate-name banner (Classic `handleComplete`).
pub fn duplicate_name_message(name: &str) -> String {
    format!("A profile named \"{name}\" already exists. Choose a different name.")
}

/// State of the onboarding wizard. See the module documentation.
///
/// Reuse one instance across openings: `Open` resets the wizard but keeps its
/// request counter, so a probe answer from an earlier opening can never match
/// a later one. A new instance would restart the ids at 1. A superseded probe
/// is not cancelled; its answer is dropped by [`RequestId`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OnboardingWizard {
    open: bool,
    stage: OnboardingStage,
    seed: Option<ProfileCreateSeed>,
    cached: Option<ReadinessSnapshot>,
    live: Option<ReadinessSnapshot>,
    running: Option<RequestId>,
    /// The id of this opening's cache read ([`OnboardingEffect::LoadCachedSnapshot`]); `0` (never
    /// issued) when closed.
    opening: u64,
    last_request: u64,
    check_error: Option<String>,
    collision: Option<String>,
    save_error: Option<String>,
    saving: bool,
    dismissing: bool,
    created: Option<String>,
    /// The Review stage's preset and custom environment variables.
    launch: LaunchDraftModel,
}

impl OnboardingWizard {
    /// Whether the wizard is showing.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The current stage.
    pub fn stage(&self) -> OnboardingStage {
        self.stage
    }

    /// The heading of the current stage.
    pub fn title(&self) -> &'static str {
        self.stage.title()
    }

    /// The eyebrow above the heading (`Step N of M`).
    pub fn eyebrow(&self, method: LaunchMethod) -> String {
        self.stage.eyebrow(method)
    }

    /// The seed the wizard was opened with, for the host to apply to the
    /// draft once ([`apply_seed`]).
    pub fn seed(&self) -> Option<&ProfileCreateSeed> {
        self.seed.as_ref()
    }

    /// The error banner: the duplicate-name message, else the save error
    /// (Classic `nameCollisionError ?? profileError`).
    pub fn banner(&self) -> Option<&str> {
        self.collision.as_deref().or(self.save_error.as_deref())
    }

    /// A profile save is in flight. It stays true through the dismiss that
    /// follows a successful save, but is false during a Skip's dismiss; read
    /// [`Self::is_busy`] for "a save or a dismiss is in flight".
    pub fn is_saving(&self) -> bool {
        self.saving
    }

    /// Whether the footer shows an enabled Back button.
    pub fn can_go_back(&self) -> bool {
        self.open && !self.is_busy() && self.stage.has_back()
    }

    /// Whether Save Profile is enabled, given whether every required field
    /// is satisfied ([`all_satisfied`]).
    pub fn save_enabled(&self, required_all_satisfied: bool) -> bool {
        self.open
            && self.stage == OnboardingStage::Review
            && !self.is_busy()
            && required_all_satisfied
    }

    /// The Save button label.
    pub fn save_label(&self) -> &'static str {
        if self.saving {
            "Saving..."
        } else {
            SAVE_PROFILE_LABEL
        }
    }

    /// What the readiness section renders: the live result if a probe has
    /// answered, else the cached snapshot.
    ///
    /// A snapshot is stale while the last probe failed and a snapshot (live
    /// or cached) is showing; starting a new probe clears the failure.
    pub fn readiness(&self) -> ReadinessView<'_> {
        let (snapshot, source) = match (&self.live, &self.cached) {
            (Some(live), _) => (Some(live), Some(SnapshotSource::Live)),
            (None, Some(cached)) => (Some(cached), Some(SnapshotSource::Cached)),
            (None, None) => (None, None),
        };
        let is_stale = self.check_error.is_some() && snapshot.is_some();
        ReadinessView {
            snapshot,
            source,
            is_running: self.running.is_some(),
            is_stale,
            stale_note: is_stale.then_some(STALE_NOTE),
            error: self.check_error.as_deref(),
            last_checked: snapshot.and_then(|snapshot| snapshot.checked_at.as_deref()),
        }
    }

    /// The Review stage's launch draft: the preset menu, the environment
    /// table and the launch fields the save stamps on the new profile.
    pub fn launch(&self) -> &LaunchDraftModel {
        &self.launch
    }

    /// Whether the preset picker is locked: no preset is listed, or a save
    /// or dismiss is in flight (Classic disables it while busy or empty).
    pub fn preset_locked(&self) -> bool {
        self.is_busy() || self.launch.preset_menu().is_empty()
    }

    /// Whether the launch draft holds anything the opening did not put
    /// there: a chosen preset or an environment row (blank or not). The host
    /// counts it as typed-in for Skip Setup's confirmation.
    pub fn has_launch_input(&self) -> bool {
        *self.launch.launch() != LaunchDraft::default() || !self.launch.env().rows.is_empty()
    }

    fn reduce_launch(&mut self, intent: LaunchDraftIntent) -> Vec<OnboardingEffect> {
        let before = self.launch.launch().clone();
        let effects = self.launch.reduce(intent);
        if *self.launch.launch() != before {
            self.save_error = None;
        }
        effects
            .into_iter()
            .map(|effect| match effect {
                LaunchDraftEffect::LoadBundledPresets => OnboardingEffect::LoadBundledPresets,
            })
            .collect()
    }

    /// A save or a dismiss (after a save, or from Skip) is in flight; the
    /// footer's Back, Next, Skip and Save are ignored meanwhile.
    pub fn is_busy(&self) -> bool {
        self.saving || self.dismissing
    }

    fn start_check(&mut self) -> OnboardingEffect {
        self.last_request += 1;
        let request = RequestId(self.last_request);
        self.running = Some(request);
        self.check_error = None;
        OnboardingEffect::CheckReadiness { request }
    }

    fn open_with(&mut self, seed: Option<ProfileCreateSeed>) -> Vec<OnboardingEffect> {
        // Request ids keep counting so a probe from the previous opening
        // can never match the new one.
        *self = Self {
            open: true,
            seed,
            last_request: self.last_request,
            ..Self::default()
        };
        let probe = self.start_check();
        // The cache read shares the opening's probe id: it only has to tell this opening from
        // another, while the probe's own id also ends with its answer.
        self.opening = self.last_request;
        vec![
            OnboardingEffect::LoadCachedSnapshot {
                request: RequestId(self.opening),
            },
            probe,
        ]
    }

    fn finish_check(&mut self, result: Result<ReadinessSnapshot, crate::ServiceError>) {
        self.running = None;
        match result {
            Ok(snapshot) => {
                self.live = Some(snapshot);
                self.check_error = None;
            }
            Err(error) => {
                self.check_error = Some(message_or(error, CHECK_FAILED));
            }
        }
    }

    fn save(
        &mut self,
        name: &str,
        existing_names: &[String],
        ready: bool,
    ) -> Vec<OnboardingEffect> {
        let name = name.trim();
        if !ready || name.is_empty() {
            return Vec::new();
        }
        self.collision = None;
        self.save_error = None;
        if existing_names.iter().any(|existing| existing == name) {
            self.collision = Some(duplicate_name_message(name));
            return Vec::new();
        }
        self.saving = true;
        vec![OnboardingEffect::SaveDraft {
            name: name.to_owned(),
        }]
    }
}

impl ViewModel for OnboardingWizard {
    type Intent = OnboardingIntent;
    type Effect = OnboardingEffect;

    fn reduce(&mut self, intent: OnboardingIntent) -> Vec<OnboardingEffect> {
        match intent {
            // A save or dismiss in flight keeps its state: resetting here
            // would drop its answer, so the saved profile would never
            // dismiss onboarding or close the wizard.
            OnboardingIntent::Open { .. } if self.open && self.is_busy() => Vec::new(),
            OnboardingIntent::Open { seed } => self.open_with(seed),
            OnboardingIntent::Abandon => {
                // Like `open_with`: keep the counter so a probe from this
                // opening can never match a later one.
                *self = Self {
                    last_request: self.last_request,
                    ..Self::default()
                };
                Vec::new()
            }
            _ if !self.open => Vec::new(),
            intent => self.reduce_open(intent),
        }
    }
}

impl OnboardingWizard {
    /// Every intent but `Open`, while the wizard is open.
    fn reduce_open(&mut self, intent: OnboardingIntent) -> Vec<OnboardingEffect> {
        use OnboardingIntent as I;
        match intent {
            I::Next { method } if !self.is_busy() && self.stage.has_next() => {
                self.stage = self.stage.next(method);
                Vec::new()
            }
            I::Back { method } if self.can_go_back() => {
                self.stage = self.stage.back(method);
                Vec::new()
            }
            I::GoToStage { stage, method } if !self.is_busy() && stage.available(method) => {
                self.stage = stage;
                Vec::new()
            }
            I::RunChecks if self.running.is_none() => vec![self.start_check()],
            I::CachedLoaded { request, result } if request == RequestId(self.opening) => {
                if let Ok(snapshot) = result {
                    self.cached = snapshot;
                }
                Vec::new()
            }
            I::ChecksFinished { request, result } if self.running == Some(request) => {
                self.finish_check(result);
                Vec::new()
            }
            I::Skip if !self.is_busy() => {
                self.dismissing = true;
                vec![OnboardingEffect::DismissOnboarding]
            }
            I::Save {
                name,
                existing_names,
                ready,
            } if !self.is_busy() && self.stage == OnboardingStage::Review => {
                self.save(&name, &existing_names, ready)
            }
            I::SaveFinished(result) if self.saving && !self.dismissing => match result {
                Ok(name) => {
                    self.created = Some(name);
                    self.dismissing = true;
                    vec![OnboardingEffect::DismissOnboarding]
                }
                Err(error) => {
                    self.saving = false;
                    self.save_error = Some(message_or(error, SAVE_FAILED));
                    Vec::new()
                }
            },
            I::Dismissed(_) if self.dismissing => {
                let created = self.created.take();
                self.open = false;
                self.saving = false;
                self.dismissing = false;
                vec![OnboardingEffect::Close { created }]
            }
            I::Launch(intent @ LaunchDraftIntent::BundledLoaded(_)) => self.reduce_launch(intent),
            I::Launch(intent) if !self.is_busy() => self.reduce_launch(intent),
            I::NameEdited => {
                self.collision = None;
                Vec::new()
            }
            I::DraftEdited => {
                self.save_error = None;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod answers_tests;
#[cfg(all(test, feature = "app"))]
mod app_tests;
#[cfg(test)]
mod launch_tests;
#[cfg(test)]
mod navigation_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod tests;
