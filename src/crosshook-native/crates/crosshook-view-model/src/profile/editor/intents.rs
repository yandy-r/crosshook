//! What the editor accepts ([`EditorIntent`]) and the service calls it asks
//! the bridge to run ([`EditorEffect`]), plus the one-shot UI signals
//! ([`EditorSignal`]) the view drains after each update.
//!
//! `B` is the loaded profile as the backend holds it (`GameProfile` in the
//! UI). The editor never looks inside it: it carries it from the load to the
//! save so every value the editor does not show (launch optimizations,
//! hooks, injection) is written back unchanged. Unknown TOML keys never
//! cross into the editor (the load clears them, as Classic's `profile_load`
//! does); `ProfileWriter::save` restores them from the file on disk.
//!
//! The advisory hints (`super::hints`) add four effects and their answers:
//! the umu coverage check, the game metadata lookup, the community runtime
//! suggestion and its install. Like the other helpers they never run per
//! keystroke: they are requested on load, on blur and on commit-style edits,
//! and a late answer to an older request is dropped.

use super::autopopulate::{AutoPopulateResult, AutoPopulateTarget};
use super::fields::{EditorSection, PickerSpec, ProfileField};
use super::hints::{ProtonSuggestion, SteamMetadataLookupResult};
use super::sections::{TrainerLoadingMode, UmuPreference};
use super::state::{EditorContext, ProfileDraft, ProtonInstallOption, SteamClientPathInput};
use crate::error::ServiceError;
use crate::form::SubmitId;
use crate::launch::options::GamescopeRecord;
use crate::launch::preview::CsvCoverage;
use crate::launch::LaunchMethod;
use crate::profile::launch_draft::LaunchDraft;

/// Identifies one request so a late answer to an older one is ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub(super) u64);

/// Which profile to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    /// A saved profile by name.
    Existing(String),
    /// A new, unsaved profile (Classic `createEmptyProfile`).
    New,
}

/// A profile as loaded for editing.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProfile<B> {
    /// Saved name; `None` for a new profile.
    pub name: Option<String>,
    /// The backend profile the draft was read from.
    pub base: B,
    /// The editable values.
    pub draft: ProfileDraft,
}

/// User actions and service results.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorIntent<B> {
    /// The editor was mounted: load the catalogs and defaults once.
    Mount,
    /// Read the editor context again: a host that keeps one editor across
    /// many openings asks on each, since the profile names in it go stale as
    /// profiles are written elsewhere. Asks nothing while the first load is
    /// still in flight (it reads the current state anyway), and a failed
    /// refresh keeps the context already held.
    RefreshContext,
    /// Open a profile (replaces the current one, edits included).
    Open(OpenTarget),
    /// Answer to [`EditorEffect::LoadProfile`] / [`EditorEffect::CreateProfile`].
    Loaded {
        /// Request id from the effect.
        request: RequestId,
        /// The profile, or why it could not be read.
        result: Result<Box<LoadedProfile<B>>, ServiceError>,
    },
    /// Answer to [`EditorEffect::LoadContext`].
    ContextLoaded(Result<EditorContext, ServiceError>),
    /// Answer to [`EditorEffect::ListProtonInstalls`].
    ProtonInstallsLoaded {
        /// Request id from the effect.
        request: RequestId,
        /// Detected installs, unsorted.
        result: Result<Vec<ProtonInstallOption>, ServiceError>,
    },
    /// Detect Proton installs again.
    ReloadProtonInstalls,
    /// A text field changed.
    SetText {
        /// A field with [`ProfileField::is_text`].
        field: ProfileField,
        /// New text.
        value: String,
    },
    /// Runner Method changed.
    SetLaunchMethod(LaunchMethod),
    /// Runner (umu) override changed; `None` inherits the global default.
    SetUmuPreference(Option<UmuPreference>),
    /// Trainer type changed (catalog id).
    SetTrainerType(String),
    /// Trainer loading mode changed.
    SetLoadingMode(TrainerLoadingMode),
    /// Network isolation checkbox changed.
    SetNetworkIsolation(bool),
    /// The trainer gamescope panel wrote `launch.trainer_gamescope`: the
    /// shown config with one edit applied (Classic's `onChange`), which
    /// replaces the trainer's own config.
    SetTrainerGamescope(GamescopeRecord),
    /// A detected Proton install was chosen for the active method's Proton
    /// path (blank paths are ignored, like Classic).
    ChooseProtonInstall(String),
    /// The prefix dependency input changed.
    DependencyInput(String),
    /// Add the typed prefix dependency.
    AddDependency,
    /// Remove a declared prefix dependency.
    RemoveDependency(String),
    /// A field lost focus.
    Blur(ProfileField),
    /// A section tab was chosen.
    SelectSection(EditorSection),
    /// Browse was pressed on a path field.
    Browse(ProfileField),
    /// Answer to [`EditorEffect::PickPath`]: the chosen path (host-normalized
    /// by the bridge), `None` when the chooser was dismissed.
    PathPicked {
        /// Request id from the effect.
        request: RequestId,
        /// Field the path is for.
        field: ProfileField,
        /// Chosen path, or why the chooser could not open.
        result: Result<Option<String>, ServiceError>,
    },
    /// Import was pressed on an art slot (`field.art_kind()` is `Some`).
    ImportArt(ProfileField),
    /// Fetch was pressed on an art slot.
    FetchArt(ProfileField),
    /// Answer to [`EditorEffect::ImportArt`]: the managed-media path of the
    /// imported image, `None` when the chooser was dismissed.
    ArtImported {
        /// Request id from the effect.
        request: RequestId,
        /// Art slot field.
        field: ProfileField,
        /// Imported path, `None` when dismissed, or why it failed.
        result: Result<Option<String>, ServiceError>,
    },
    /// Answer to [`EditorEffect::FetchArt`]: the cached or downloaded art
    /// path, `None` when there is none (no art, or nothing cached offline
    /// or without an API key).
    ArtFetched {
        /// Request id from the effect.
        request: RequestId,
        /// Art slot field.
        field: ProfileField,
        /// Art path, or why the lookup failed.
        result: Result<Option<String>, ServiceError>,
    },
    /// Run Steam auto-populate.
    RunAutoPopulate,
    /// Answer to [`EditorEffect::AutoPopulate`].
    AutoPopulated {
        /// Request id from the effect.
        request: RequestId,
        /// Scan result.
        result: Result<AutoPopulateResult, ServiceError>,
    },
    /// Apply one auto-populate proposal.
    ApplyAutoPopulate(AutoPopulateTarget),
    /// Answer to [`EditorEffect::CheckUmuCoverage`].
    UmuCoverageLoaded {
        /// Request id from the effect.
        request: RequestId,
        /// Coverage of the app id, or why the check failed (shown as
        /// unknown).
        result: Result<CsvCoverage, ServiceError>,
    },
    /// Answer to [`EditorEffect::FetchGameMetadata`].
    GameMetadataLoaded {
        /// Request id from the effect.
        request: RequestId,
        /// The lookup, or why it failed (shown as unavailable).
        result: Result<SteamMetadataLookupResult, ServiceError>,
    },
    /// Answer to [`EditorEffect::LoadProtonSuggestion`].
    ProtonSuggestionLoaded {
        /// Request id from the effect.
        request: RequestId,
        /// The suggestion, or why the lookup failed (no suggestion then).
        result: Result<ProtonSuggestion, ServiceError>,
    },
    /// Dismiss was pressed on the runtime suggestion banner.
    DismissSuggestion,
    /// Install recommended was pressed on the runtime suggestion banner.
    InstallSuggestedProton,
    /// Answer to [`EditorEffect::InstallProtonVersion`]: `Ok` once the
    /// runtime is installed; an error's message is shown in the banner.
    ProtonVersionInstalled {
        /// Request id from the effect.
        request: RequestId,
        /// Install outcome.
        result: Result<(), ServiceError>,
    },
    /// Open Settings from a media helper (no service call).
    OpenSettings,
    /// Save was pressed.
    Save,
    /// Save a new profile with a launch draft edited before its first save
    /// (the onboarding wizard's preset and custom environment variables):
    /// the bridge stamps `launch` onto the profile's launch section before
    /// the write. A profile that was saved before saves as [`Self::Save`]
    /// does, `launch` ignored: its launch section has its own section saves.
    SaveWithLaunch(Box<LaunchDraft>),
    /// An autosave wrote `saved` (a snapshot of the draft) as `name` and
    /// re-read the profile as `loaded`. The editor adopts `loaded` as its
    /// base; it replaces the draft only when no edit happened since
    /// `saved` was taken, otherwise later edits stay dirty against it.
    Persisted {
        /// Saved profile name.
        name: String,
        /// The editor's name when the write started, when the write went to
        /// a profile renamed elsewhere meanwhile ("Keep my changes" follows
        /// the rename); the editor then takes `name`.
        renamed_from: Option<String>,
        /// The draft snapshot the autosave wrote.
        saved: Box<ProfileDraft>,
        /// The profile as re-read after the write.
        loaded: Box<LoadedProfile<B>>,
    },
    /// Answer to [`EditorEffect::Save`].
    SaveFinished {
        /// Submit id from the effect.
        id: SubmitId,
        /// Service result.
        result: Result<(), ServiceError>,
    },
}

/// A full save of the editor's profile.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveProfileRequest<B> {
    /// Trimmed profile name.
    pub name: String,
    /// The loaded backend profile the draft applies to.
    pub base: B,
    /// The values to write onto `base`.
    pub draft: ProfileDraft,
    /// Whether the profile has never been saved.
    pub is_new: bool,
    /// Launch fields to stamp onto a new profile before the write
    /// ([`EditorIntent::SaveWithLaunch`]); `None` for every other save.
    pub launch: Option<LaunchDraft>,
}

/// Service calls the editor requests, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorEffect<B> {
    /// Load the editor context; answer with [`EditorIntent::ContextLoaded`].
    LoadContext,
    /// Load `name` for editing; answer with [`EditorIntent::Loaded`].
    LoadProfile {
        /// Echo in the answer.
        request: RequestId,
        /// Profile name.
        name: String,
    },
    /// Build an empty profile; answer with [`EditorIntent::Loaded`].
    CreateProfile {
        /// Echo in the answer.
        request: RequestId,
    },
    /// Detect Proton installs; answer with [`EditorIntent::ProtonInstallsLoaded`].
    ListProtonInstalls {
        /// Echo in the answer.
        request: RequestId,
        /// Raw path inputs resolved by the backend.
        steam_client_path: SteamClientPathInput,
    },
    /// Open the file chooser; answer with [`EditorIntent::PathPicked`].
    PickPath {
        /// Echo in the answer.
        request: RequestId,
        /// Field the path is for.
        field: ProfileField,
        /// Chooser title and target.
        spec: PickerSpec,
    },
    /// Scan for Steam values; answer with [`EditorIntent::AutoPopulated`].
    AutoPopulate {
        /// Echo in the answer.
        request: RequestId,
        /// Game executable path.
        game_path: String,
        /// Raw path inputs resolved by the backend.
        steam_client_path: SteamClientPathInput,
    },
    /// Open the art chooser for `field`'s slot and import the pick into the
    /// managed media directory; answer with [`EditorIntent::ArtImported`].
    ImportArt {
        /// Echo in the answer.
        request: RequestId,
        /// Art slot field.
        field: ProfileField,
        /// Chooser title and image filter ([`super::sections::ArtKind::picker`]).
        spec: PickerSpec,
    },
    /// Look up the art of `app_id` for `field`'s slot, cache first (allowed
    /// offline and without an API key); answer with
    /// [`EditorIntent::ArtFetched`].
    FetchArt {
        /// Echo in the answer.
        request: RequestId,
        /// Art slot field.
        field: ProfileField,
        /// Trimmed, valid, nonzero art app id.
        app_id: String,
    },
    /// Check whether the umu database has a row for `app_id`; answer with
    /// [`EditorIntent::UmuCoverageLoaded`].
    CheckUmuCoverage {
        /// Echo in the answer.
        request: RequestId,
        /// Trimmed umu app id (`RuntimeDraft::umu_app_id`), nonempty.
        app_id: String,
    },
    /// Look up the Steam details of `app_id` (cache first, as the service
    /// decides); answer with [`EditorIntent::GameMetadataLoaded`].
    FetchGameMetadata {
        /// Echo in the answer.
        request: RequestId,
        /// Trimmed ASCII-digits app id, nonempty.
        app_id: String,
    },
    /// Find the community Proton suggestion for `game_name`, reading the
    /// installed runtimes under the resolved Steam client path; answer with
    /// [`EditorIntent::ProtonSuggestionLoaded`]. Matching the game name to a
    /// community profile and comparing its Proton version with the installed
    /// runtimes is the bridge's work.
    LoadProtonSuggestion {
        /// Echo in the answer.
        request: RequestId,
        /// Trimmed game name, nonempty.
        game_name: String,
        /// Raw path inputs resolved by the backend.
        steam_client_path: SteamClientPathInput,
    },
    /// Install Proton `version` (the banner's recommended version) into the
    /// backend's default trusted install root; answer with
    /// [`EditorIntent::ProtonVersionInstalled`]. Resolving the provider and
    /// running the install job is the bridge's work.
    InstallProtonVersion {
        /// Echo in the answer.
        request: RequestId,
        /// Recommended version, nonblank.
        version: String,
    },
    /// Save the profile through `ProfileWriter`; answer with
    /// [`EditorIntent::SaveFinished`].
    Save {
        /// Echo in the answer.
        id: SubmitId,
        /// What to save.
        request: Box<SaveProfileRequest<B>>,
    },
}

/// One-shot UI work the view performs after an update: drained with
/// `ProfileEditor::take_signals`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorSignal {
    /// Move keyboard focus to this field (its section is already selected).
    Focus(ProfileField),
    /// Speak `message` through the live region.
    Announce {
        /// Text to speak.
        message: String,
        /// Assertive (errors) or polite (confirmations).
        assertive: bool,
    },
    /// Art was imported into the draft or fetched for the open profile:
    /// every art cache showing this profile is stale and must reload.
    ArtChanged,
    /// Open Settings through the hosting shell.
    OpenSettings,
}
