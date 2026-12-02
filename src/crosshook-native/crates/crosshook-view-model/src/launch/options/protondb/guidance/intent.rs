//! What the ProtonDB card takes ([`ProtonDbIntent`]) and what it asks the
//! screen to run ([`ProtonDbEffect`]).

use super::super::super::EnvVarRecord;
use super::super::{LookupResult, RecommendationGroup, SuggestionSet};
use super::OverwriteResolution;
use crate::ServiceError;

/// A user action or call result the ProtonDB card takes.
#[derive(Debug, Clone, PartialEq)]
pub enum ProtonDbIntent {
    /// The shown profile and its Steam App ID (trimmed). Another id resets
    /// the card and looks it up; another profile (same id) drops its
    /// suggestions, confirmation, status and accept, and reloads them. Results
    /// and finished applies or accepts of what was shown before are dropped.
    Show {
        /// The profile (`None`: no suggestions).
        profile: Option<String>,
        /// The Steam App ID.
        app_id: String,
    },
    /// "Refresh": looks the app id up past the fresh cache.
    Refresh,
    /// The result of lookup `generation`; a failure reads "Unavailable".
    LookupFinished {
        /// The lookup's generation.
        generation: u64,
        /// Its result.
        result: Result<LookupResult, ServiceError>,
    },
    /// Fetches the smart suggestions again (another profile, an accept).
    ReloadSuggestions,
    /// The result of suggestions request `generation`; a failure shows none.
    SuggestionsFinished {
        /// The request's generation.
        generation: u64,
        /// Its result.
        result: Result<SuggestionSet, ServiceError>,
    },
    /// "Dismiss": the suggestion leaves the list at once.
    Dismiss {
        /// The entry id or env key.
        key: String,
    },
    /// "Enable" / "Apply" / "Overwrite" on a suggestion; ignored while one runs.
    BeginAccept,
    /// The accept of `session` finished (`Err` carries the message shown).
    AcceptFinished {
        /// The session of its [`ProtonDbEffect::Accept`].
        session: u64,
        /// Its result.
        result: Result<(), String>,
    },
    /// "Apply Suggested Env Vars" on `group` (key `group_key`) against the
    /// Environment tab's `current` record: applies at once without a
    /// conflict, else opens the confirmation (every key on "Keep current").
    RequestApply {
        /// The group.
        group: RecommendationGroup,
        /// Its card key.
        group_key: String,
        /// The Environment tab's record.
        current: EnvVarRecord,
    },
    /// A conflict's choice in the confirmation.
    SetResolution {
        /// The conflicting key.
        key: String,
        /// The choice.
        resolution: OverwriteResolution,
    },
    /// "Apply selected changes".
    ConfirmOverwrite,
    /// "Cancel" on the confirmation.
    CancelOverwrite,
    /// An apply of `session` finished with this status line.
    Applied {
        /// The session of its [`ProtonDbEffect::Apply`] (or [`super::ProtonDbGuidance::session`]).
        session: u64,
        /// The status line.
        message: String,
    },
    /// The hold of status line `token` ended; a newer line stays.
    ClearStatus {
        /// The line's token.
        token: u64,
    },
    /// A copy of item `key` finished.
    Copied {
        /// The item.
        key: String,
        /// Whether the clipboard took it.
        ok: bool,
    },
    /// The hold of copy `token` of item `key` ended.
    ResetCopyLabel {
        /// The item.
        key: String,
        /// The copy's token.
        token: u64,
    },
}

/// A call or timer the screen runs for the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtonDbEffect {
    /// Look `app_id` up (`force`: past the fresh cache); answer with
    /// [`ProtonDbIntent::LookupFinished`].
    Lookup {
        /// The request's generation.
        generation: u64,
        /// The Steam App ID.
        app_id: String,
        /// Past the fresh cache.
        force: bool,
    },
    /// Fetch the suggestions of `app_id` for `profile`; answer with
    /// [`ProtonDbIntent::SuggestionsFinished`].
    LoadSuggestions {
        /// The request's generation.
        generation: u64,
        /// The Steam App ID.
        app_id: String,
        /// The profile.
        profile: String,
    },
    /// The accept may run (settle, then write); answer with
    /// [`ProtonDbIntent::AcceptFinished`] carrying `session`.
    Accept {
        /// The shown profile's session.
        session: u64,
    },
    /// Apply `group` onto the Environment record, overwriting these keys;
    /// answer with [`ProtonDbIntent::Applied`] carrying `session`.
    Apply {
        /// The group.
        group: RecommendationGroup,
        /// Keys to overwrite.
        overwrite: Vec<String>,
        /// The shown profile's session.
        session: u64,
    },
    /// Clear status line `token` after [`super::STATUS_HOLD_MS`].
    HoldStatus {
        /// The line's token.
        token: u64,
    },
    /// Reset item `key`'s Copy label after the copy hold.
    HoldCopyLabel {
        /// The item.
        key: String,
        /// The copy's token.
        token: u64,
    },
}
