//! Profile editor view-model (`ProfileEditor`): the form state, validation
//! and async helpers behind the native profile editor.
//!
//! Parity oracle: the Classic React editor (`ProfileFormSections.tsx`,
//! `profile-sections/`, `profile-form/`, `HeroProfileEditorSections.tsx`,
//! `profileValidation.ts`, `createEmptyProfile.ts`, `AutoPopulate.tsx`).
//! The field inventory and every gap are listed in
//! `docs/internal/native-parity/profile-editor.md`.
//!
//! - **State stays local.** Every keystroke reduces one intent on this
//!   view-model; no edit emits an effect, so typing never calls a service
//!   (Classic's `ProfileContext` re-rendered 24 consumers per keystroke).
//! - **Form state.** [`ProfileDraft`] is a [`crate::Form`] value: dirty is
//!   derived per field, touched and errors are stored, Save runs the
//!   [`crate::form`] submit state machine. Backend
//!   `Validation { field }` errors map onto fields by [`ProfileField::id`].
//! - **Saving.** [`EditorEffect::Save`] carries the loaded backend profile
//!   (`B`, a `GameProfile` in the UI) and the draft; the bridge applies the
//!   changed fields with `apply_draft` (`app` feature) and calls
//!   `ProfileWriter::save`, then the editor reloads the normalized profile
//!   (skipped when edits happened meanwhile, as in Classic).
//! - **Async helpers** (Proton discovery, Steam auto-populate, the file
//!   chooser, the editor context) are effects answered by intents; stale
//!   answers are dropped by [`RequestId`].
//! - **Media** (`media`): art import and fetch run at most one operation per
//!   slot ([`ArtKind`]); import writes the managed-media path through the
//!   normal edit path, fetch never edits the draft, and both report through
//!   fixed [`ArtNotice`]s and [`EditorSignal::ArtChanged`]. `EditorContext`
//!   carries offline mode and whether a SteamGridDB API key exists, never
//!   the key.
//! - **Hints** (`hints`, YAN-2690): the umu coverage note, the game
//!   metadata bar and the community runtime suggestion are advisory lookups
//!   with the same discipline as the async helpers: never per keystroke,
//!   memoized by what they read, stale answers dropped. They are requested
//!   when a profile or the context loads, on commit-style edits and when the
//!   field they read loses focus. The same text-suggestion widget serves the
//!   Profile Name (`profile_name_suggestions`) and the prefix dependency
//!   input (`prefix_dependency_suggestions`).
//! - **Focus and announcements** after a save are [`EditorSignal`]s the view
//!   drains with [`ProfileEditor::take_signals`].
//!
//! All state is runtime-only; nothing here persists.

#[cfg(feature = "app")]
mod app;
pub mod autopopulate;
pub mod fields;
mod helpers;
pub mod hints;
pub mod intents;
mod load;
mod media;
mod persisted;
mod reduce;
pub mod sections;
mod select;
pub mod state;
mod submit;
pub mod validation;

#[cfg(test)]
mod tests;

#[cfg(feature = "app")]
pub use app::{apply_draft, apply_draft_onto, empty_profile, trainer_gamescope_display};
pub use autopopulate::{
    AutoPopulateCard, AutoPopulateResult, AutoPopulateState, AutoPopulateTarget, CardState,
    Discovery, DiscoveryState,
};
pub use fields::{
    launch_method_id, runtime_title, EditorSection, FieldKind, FileFilter, PickerSpec,
    PickerTarget, ProfileField, ALL_FIELDS, LAUNCH_METHOD_OPTIONS,
};
pub use hints::{
    loading_lookup, normalize_app_id, runtime_suggestion_body, GameMetadataBar, ProtonMatchStatus,
    ProtonSuggestion, RuntimeSuggestionBanner, SteamAppDetails, SteamGenre,
    SteamMetadataLookupResult, SteamMetadataLookupState, UmuCoverageNote, METADATA_CACHED_LABEL,
    RUNTIME_SUGGESTION_DISMISS, RUNTIME_SUGGESTION_INSTALL, RUNTIME_SUGGESTION_INSTALLING,
    RUNTIME_SUGGESTION_TITLE, UMU_COVERAGE_HINT, UMU_COVERAGE_TOOLTIP,
};
pub use intents::{
    EditorEffect, EditorIntent, EditorSignal, LoadedProfile, OpenTarget, RequestId,
    SaveProfileRequest,
};
pub use media::{ArtAction, ArtNotice, ART_API_KEY_HINT, ART_NEEDS_APP_ID};
pub use reduce::{LoadState, ProfileEditor, ProtonInstalls, PICKER_FALLBACK, SAVED_MESSAGE};
pub use sections::{
    ArtKind, ArtSource, TrainerGamescopeDisplay, TrainerLoadingMode, UmuPreference,
};
pub use select::{
    NetworkIsolationView, NETWORK_ISOLATION_HELP, TRAINER_GAMESCOPE_DERIVED,
    TRAINER_GAMESCOPE_ENABLE_HINT,
};
pub use state::{
    proton_install_labels, sort_proton_installs, EditorContext, ProfileDraft, ProtonInstallOption,
    SteamClientPathInput, TrainerTypeOption,
};
