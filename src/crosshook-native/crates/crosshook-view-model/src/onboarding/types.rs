//! Intents, effects and the readiness view of the onboarding wizard.

use super::readiness::ReadinessSnapshot;
use super::seed::ProfileCreateSeed;
use crate::launch::LaunchMethod;
use crate::profile::launch_draft::LaunchDraftIntent;
use crate::ServiceError;

/// Identifies one readiness probe, or the cache read of one opening, so a
/// late answer to an older one is ignored. Only the wizard issues ids; the
/// bridge echoes them back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub(super) u64);

/// What the user did or what a service answered.
#[derive(Debug, Clone, PartialEq)]
pub enum OnboardingIntent {
    /// Open the wizard on a blank draft. The optional seed is read once;
    /// the host applies it to the draft (`apply_seed`) and reads it back
    /// with [`super::OnboardingWizard::seed`].
    Open {
        /// The game the user came from, if any.
        seed: Option<ProfileCreateSeed>,
    },
    /// Next was pressed on an editing stage.
    Next {
        /// The draft's current runner method (native skips the trainer).
        method: LaunchMethod,
    },
    /// Back was pressed.
    Back {
        /// The draft's current runner method.
        method: LaunchMethod,
    },
    /// Jump to `stage` (a required-field row, or the editor asking to focus
    /// a field on another stage). Ignored while a save or dismiss is in
    /// flight and for a stage `method` does not have (the trainer stage of a
    /// native launch).
    GoToStage {
        /// The stage to show.
        stage: super::OnboardingStage,
        /// The draft's current runner method.
        method: LaunchMethod,
    },
    /// The host's modal closed by a path other than Skip or Save (the
    /// overlay stack was closed under the wizard): reset to closed without
    /// dismissing onboarding, keeping the request counter. Answers that
    /// arrive afterwards are ignored.
    Abandon,
    /// Run Checks was pressed; ignored while a probe runs.
    RunChecks,
    /// Answer to [`OnboardingEffect::LoadCachedSnapshot`]; a failure is
    /// ignored (the live probe still runs), and so is an answer of an
    /// earlier opening.
    CachedLoaded {
        /// Request id from the effect.
        request: RequestId,
        /// The persisted snapshot, if any, or why it could not be read.
        result: Result<Option<ReadinessSnapshot>, ServiceError>,
    },
    /// Answer to [`OnboardingEffect::CheckReadiness`]. The snapshot carries
    /// its own `checked_at` display label, which the host stamped when the
    /// probe finished; the wizard keeps it as it is.
    ChecksFinished {
        /// Request id from the effect.
        request: RequestId,
        /// The probe result, or why it could not run.
        result: Result<ReadinessSnapshot, ServiceError>,
    },
    /// Skip Setup or Escape was pressed.
    Skip,
    /// Save Profile was pressed on the review stage. Ignored unless `ready`.
    Save {
        /// The profile name as typed (trimmed here).
        name: String,
        /// Names of the existing profiles, for the duplicate guard.
        existing_names: Vec<String>,
        /// Every required field is satisfied ([`super::all_satisfied`]).
        ready: bool,
    },
    /// Answer to [`OnboardingEffect::SaveDraft`]: the saved profile's name.
    SaveFinished(Result<String, ServiceError>),
    /// Answer to [`OnboardingEffect::DismissOnboarding`]. Either way the
    /// wizard closes: the dismiss is best-effort (see
    /// [`super::OnboardingWizard`]).
    Dismissed(Result<(), ServiceError>),
    /// The profile name changed; clears the duplicate-name banner.
    NameEdited,
    /// An edit of the Review stage's launch draft (the preset picker and the
    /// custom environment variables, Classic's create-mode draft edits), or
    /// the bundled catalog's answer to [`OnboardingEffect::LoadBundledPresets`].
    /// Edits are ignored while a save or a dismiss is in flight; a change
    /// clears the save-error banner, which was about the draft as it was.
    Launch(LaunchDraftIntent),
    /// The draft changed after a failed save: clears the save-error banner,
    /// which was about the draft as it was (the host sends it; the
    /// duplicate-name banner has its own [`Self::NameEdited`]).
    DraftEdited,
}

/// Work the bridge runs on the wizard's behalf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnboardingEffect {
    /// Read the last persisted host snapshot without probing; answered by
    /// [`OnboardingIntent::CachedLoaded`] with the same request id.
    LoadCachedSnapshot {
        /// Request id to echo back.
        request: RequestId,
    },
    /// Probe the host (`check_generalized_readiness`); answered by
    /// [`OnboardingIntent::ChecksFinished`] with the same request id.
    CheckReadiness {
        /// Request id to echo back.
        request: RequestId,
    },
    /// Save the editor's draft as `name` through the profile writer;
    /// answered by [`OnboardingIntent::SaveFinished`].
    SaveDraft {
        /// The trimmed profile name.
        name: String,
    },
    /// List the bundled optimization presets for the Review stage's picker;
    /// answered by [`OnboardingIntent::Launch`] with
    /// [`LaunchDraftIntent::BundledLoaded`].
    LoadBundledPresets,
    /// Mark onboarding done (`dismiss_onboarding`); answered by
    /// [`OnboardingIntent::Dismissed`].
    DismissOnboarding,
    /// Close the wizard and tell the opener what happened.
    Close {
        /// The saved profile's name, or `None` when the user skipped.
        created: Option<String>,
    },
}

/// Which snapshot the review step shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotSource {
    /// A probe ran in this session.
    Live,
    /// The last persisted snapshot, shown until a probe answers.
    Cached,
}

/// What the readiness section of the review step renders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadinessView<'a> {
    /// The snapshot to show: the live result, else the cached one.
    pub snapshot: Option<&'a ReadinessSnapshot>,
    /// Where `snapshot` came from.
    pub source: Option<SnapshotSource>,
    /// A probe is running.
    pub is_running: bool,
    /// The last probe failed, so `snapshot` may be out of date.
    pub is_stale: bool,
    /// The note to show next to a stale snapshot.
    pub stale_note: Option<&'static str>,
    /// Why the last probe failed (Classic's `checkError`).
    pub error: Option<&'a str>,
    /// When `snapshot` was taken, as a display label.
    pub last_checked: Option<&'a str>,
}
