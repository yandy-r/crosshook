//! Advisory hints of the profile editor (YAN-2690): the umu coverage note
//! (`umu`), the game metadata bar (`metadata`) and the community runtime
//! suggestion (`suggestion`). Parity oracle: Classic `RuntimeSection.tsx`,
//! `GameMetadataBar.tsx`, `useGameMetadata.ts`, `useUmuCoverage.ts`,
//! `useProfilesPageProton.ts` and `HeroProfileEditorExtras.tsx`.
//!
//! Shared rules:
//!
//! - **Nothing per keystroke.** `SetText` never returns a hint effect. A
//!   hint asks its service when a profile loads, when the editor context
//!   loads (Steam root, umu default), on commit-style edits (the method, the
//!   runner, an auto-populate apply, a picked prefix) and when a field it
//!   reads loses focus.
//! - **Memoized.** A hint asks once per key (umu: the effective runner and
//!   app id; metadata: the app id; suggestion: the profile, game name and
//!   Steam root) until the key changes or another profile is opened; a
//!   cancelled answer is asked again on the next trigger.
//! - **Stale answers are dropped** by [`RequestId`](super::RequestId).
//! - **Errors hide.** A failed umu check is `Unknown` and a failed metadata
//!   lookup `Unavailable`; both hide their UI. A failed suggestion lookup
//!   shows nothing. An install error stays in the banner.
//! - **Settled or pending** is [`ProfileEditor::hints_in_flight`]: since an
//!   unknown coverage or an absent suggestion looks the same whether its
//!   request is still pending or already settled, hosts wait on this flag
//!   rather than inferring it.

pub mod metadata;
pub mod suggestion;
pub mod umu;

pub use metadata::{
    loading_lookup, normalize_app_id, GameMetadataBar, SteamAppDetails, SteamGenre,
    SteamMetadataLookupResult, SteamMetadataLookupState, METADATA_CACHED_LABEL,
};
pub use suggestion::{
    runtime_suggestion_body, ProtonMatchStatus, ProtonSuggestion, RuntimeSuggestionBanner,
    RUNTIME_SUGGESTION_DISMISS, RUNTIME_SUGGESTION_INSTALL, RUNTIME_SUGGESTION_INSTALLING,
    RUNTIME_SUGGESTION_TITLE,
};
pub use umu::{UmuCoverageNote, UMU_COVERAGE_HINT, UMU_COVERAGE_TOOLTIP};

use std::fmt::Debug;

use super::fields::ProfileField;
use super::intents::EditorEffect;
use super::reduce::ProfileEditor;

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// A profile loaded: every hint re-checks the draft it now shows.
    pub(super) fn hints_loaded(&mut self) -> Vec<EditorEffect<B>> {
        let mut effects = self.sync_umu_coverage();
        effects.extend(self.sync_game_metadata());
        effects.extend(self.sync_proton_suggestion());
        effects
    }

    /// Another profile is being opened: the hints forget what they knew
    /// about the current one. The metadata lookup keeps its last result, so
    /// loading the same app id again shows its details while it refreshes.
    pub(super) fn hints_opened(&mut self) {
        self.umu = Default::default();
        self.metadata.forget();
        self.suggestion.reset();
    }

    /// The editor context loaded (Steam root, umu default): the umu note
    /// and the suggestion may resolve differently now.
    pub(super) fn hints_context_loaded(&mut self) -> Vec<EditorEffect<B>> {
        let mut effects = self.sync_umu_coverage();
        effects.extend(self.sync_proton_suggestion());
        effects
    }

    /// Re-checks the umu note and the metadata: an app id was committed (a
    /// field lost focus or auto-populate applied one) or the method changed
    /// (memoized away for the metadata, whose app id is method-independent).
    pub(super) fn hints_sync_umu_and_metadata(&mut self) -> Vec<EditorEffect<B>> {
        let mut effects = self.sync_umu_coverage();
        effects.extend(self.sync_game_metadata());
        effects
    }

    /// Whether `field` is one of the app-id fields the hints read (the umu
    /// `GAMEID` override is loaded context, not a field).
    pub(in crate::profile::editor) fn is_app_id_field(field: ProfileField) -> bool {
        matches!(
            field,
            ProfileField::SteamAppId | ProfileField::RuntimeSteamAppId
        )
    }

    /// Whether any hint request is pending: a umu coverage check, a game
    /// metadata lookup, a runtime suggestion lookup or an install started
    /// from the suggestion banner. Read-only; the settled condition a host
    /// can wait on instead of inferring it from an unknown coverage or an
    /// absent suggestion, which look the same whether pending or settled.
    pub fn hints_in_flight(&self) -> bool {
        self.umu.request.is_some()
            || self.metadata.request.is_some()
            || self.suggestion.request.is_some()
            || self.suggestion.install.is_some()
    }
}
