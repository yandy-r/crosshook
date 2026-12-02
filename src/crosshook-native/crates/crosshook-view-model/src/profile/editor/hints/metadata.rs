//! Game metadata bar (`GameMetadataBar.tsx` with `useGameMetadata.ts`): the
//! Steam Store name and genres of the profile's app id, below the Game
//! section.
//!
//! - **App id** ([`RuntimeDraft::metadata_app_id`]) is Classic
//!   `resolveArtAppId`: the trimmed `steam.app_id`, else the trimmed
//!   `runtime.steam_app_id`, kept only when it is ASCII digits
//!   ([`normalize_app_id`]). Unlike the art app id it does not depend on the
//!   method.
//! - **No call per keystroke** (Classic debounces 400 ms): the lookup runs
//!   on load, when an app-id field loses focus, when the method changes and
//!   when auto-populate applies an app id. A settled answer is kept for its
//!   app id; asking again for the same app id keeps its details on screen
//!   ([`loading_lookup`]).
//! - **Stale answers** are dropped by `RequestId`. A failed lookup is
//!   `Unavailable`, which hides the bar, and is tried again on the next
//!   trigger.
//! - **The bar** ([`SteamMetadataLookupResult::bar`], shown for the draft's
//!   app id by [`ProfileEditor::game_metadata_bar`]) hides `Idle` and
//!   `Unavailable`, and any other state that has neither a name nor genres
//!   unless it is `Stale`; `Stale` always shows, with a `Cached` chip.
//!
//! [`RuntimeDraft::metadata_app_id`]: super::super::sections::RuntimeDraft::metadata_app_id

use std::fmt::Debug;

use super::super::intents::{EditorEffect, RequestId};
use super::super::reduce::ProfileEditor;
use crate::error::{ServiceError, ServiceErrorKind};

/// Chip of a stale lookup (GameMetadataBar `--stale`).
pub const METADATA_CACHED_LABEL: &str = "Cached";

/// State of a Steam metadata lookup: Classic's
/// `SteamMetadataLookupState` plus the editor's own `Loading`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SteamMetadataLookupState {
    /// No app id to look up.
    #[default]
    Idle,
    /// A lookup is in flight.
    Loading,
    /// Fresh details.
    Ready,
    /// Served from an expired cache (offline, or the store was unreachable).
    Stale,
    /// The lookup failed.
    Unavailable,
}

/// One Steam genre.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamGenre {
    /// Steam genre id.
    pub id: String,
    /// Genre name.
    pub description: String,
}

/// Steam Store details of one app.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamAppDetails {
    /// Store name.
    pub name: Option<String>,
    /// Short description.
    pub short_description: Option<String>,
    /// Header image URL.
    pub header_image: Option<String>,
    /// Genres in store order.
    pub genres: Vec<SteamGenre>,
}

/// One lookup's result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamMetadataLookupResult {
    /// The app id that was looked up.
    pub app_id: String,
    /// Lookup state.
    pub state: SteamMetadataLookupState,
    /// Details, when the lookup has them.
    pub app_details: Option<SteamAppDetails>,
    /// Served from the cache.
    pub from_cache: bool,
    /// The cache entry was expired.
    pub is_stale: bool,
}

impl SteamMetadataLookupResult {
    /// Classic `idleLookup`: nothing looked up.
    pub fn idle() -> Self {
        Self::default()
    }

    /// Classic `unavailableLookup` for `app_id`.
    pub fn unavailable(app_id: &str) -> Self {
        Self {
            app_id: app_id.to_owned(),
            state: SteamMetadataLookupState::Unavailable,
            ..Self::default()
        }
    }

    /// The bar this result renders (Classic `GameMetadataBar`): hidden for
    /// `Idle` and `Unavailable`, and for any other state that has neither a
    /// name nor genres unless it is `Stale`. So a loading lookup shows only
    /// retained same-id details and never an empty bar, while a stale one
    /// always shows, with the `Cached` chip.
    pub fn bar(&self) -> Option<GameMetadataBar<'_>> {
        if matches!(
            self.state,
            SteamMetadataLookupState::Idle | SteamMetadataLookupState::Unavailable
        ) {
            return None;
        }
        let details = self.app_details.as_ref();
        let name = details
            .and_then(|details| details.name.as_deref())
            .filter(|name| !name.is_empty());
        let genres = details.map_or(&[][..], |details| details.genres.as_slice());
        let cached = self.state == SteamMetadataLookupState::Stale;
        if name.is_none() && genres.is_empty() && !cached {
            return None;
        }
        let loading = self.state == SteamMetadataLookupState::Loading;
        Some(GameMetadataBar {
            app_id: &self.app_id,
            name,
            genres,
            cached,
            loading,
        })
    }
}

/// Classic `normalizeAppId`: the trimmed app id when it is one or more ASCII
/// digits, else empty.
pub fn normalize_app_id(raw: &str) -> &str {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        trimmed
    } else {
        ""
    }
}

/// Classic `loadingLookup`: the result while `app_id` is looked up. A
/// previous result for the same app id keeps its details and cache flags on
/// screen; one for another app id lends nothing.
pub fn loading_lookup(
    app_id: &str,
    previous: &SteamMetadataLookupResult,
) -> SteamMetadataLookupResult {
    let same_app = previous.app_id == app_id;
    SteamMetadataLookupResult {
        app_id: app_id.to_owned(),
        state: SteamMetadataLookupState::Loading,
        app_details: same_app.then(|| previous.app_details.clone()).flatten(),
        from_cache: same_app && previous.from_cache,
        is_stale: same_app && previous.is_stale,
    }
}

/// What the game metadata bar shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameMetadataBar<'a> {
    /// The app id that was looked up.
    pub app_id: &'a str,
    /// Store name, when known (never blank).
    pub name: Option<&'a str>,
    /// Genres in store order.
    pub genres: &'a [SteamGenre],
    /// The lookup is stale: the bar shows the `Cached` chip
    /// ([`METADATA_CACHED_LABEL`]), also when there are no details.
    pub cached: bool,
    /// A lookup is in flight; the details shown are the retained ones.
    pub loading: bool,
}

/// Runtime state of the game metadata lookup.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::profile::editor) struct GameMetadataState {
    /// The app id of the last lookup started or settled for.
    pub(super) key: Option<String>,
    /// The lookup in flight.
    pub(super) request: Option<RequestId>,
    /// The last result. It may belong to another app id than the draft's
    /// (after an edit, or kept across opens so the same id reloads without
    /// a blink); the selectors compare before showing it.
    pub(super) result: SteamMetadataLookupResult,
}

impl GameMetadataState {
    /// Forgets the lookup in flight and the memo, keeping the last result.
    pub(in crate::profile::editor) fn forget(&mut self) {
        self.key = None;
        self.request = None;
    }
}

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// The lookup for the draft's current app id, when it has one and it was
    /// looked up.
    pub fn game_metadata(&self) -> Option<&SteamMetadataLookupResult> {
        let app_id = self.metadata_app_id();
        (!app_id.is_empty() && self.metadata.result.app_id == app_id)
            .then_some(&self.metadata.result)
    }

    /// The bar for the draft's current app id ([`SteamMetadataLookupResult::bar`]
    /// of [`Self::game_metadata`]).
    pub fn game_metadata_bar(&self) -> Option<GameMetadataBar<'_>> {
        self.game_metadata()
            .and_then(SteamMetadataLookupResult::bar)
    }

    /// The draft's normalized metadata app id.
    fn metadata_app_id(&self) -> &str {
        normalize_app_id(self.draft().runtime.metadata_app_id())
    }

    /// Looks the draft's app id up unless it was already asked; with no
    /// (valid) app id the result is idle.
    pub(in crate::profile::editor) fn sync_game_metadata(&mut self) -> Vec<EditorEffect<B>> {
        let app_id = self.metadata_app_id().to_owned();
        if self.metadata.key.as_deref() == Some(app_id.as_str()) {
            return Vec::new();
        }
        self.metadata.key = Some(app_id.clone());
        self.metadata.request = None;
        if app_id.is_empty() {
            self.metadata.result = SteamMetadataLookupResult::idle();
            return Vec::new();
        }
        let request = self.request_id();
        self.metadata.request = Some(request);
        self.metadata.result = loading_lookup(&app_id, &self.metadata.result);
        vec![EditorEffect::FetchGameMetadata { request, app_id }]
    }

    /// Records the answer to [`EditorEffect::FetchGameMetadata`]; a stale one
    /// changes nothing. A failed lookup is unavailable (and tried again on
    /// the next trigger when it was cancelled).
    pub(in crate::profile::editor) fn game_metadata_loaded(
        &mut self,
        request: RequestId,
        result: Result<SteamMetadataLookupResult, ServiceError>,
    ) {
        if self.metadata.request != Some(request) {
            return;
        }
        self.metadata.request = None;
        let app_id = self.metadata.result.app_id.clone();
        match result {
            // The answer belongs to the app id that was asked for.
            Ok(mut result) => {
                result.app_id = app_id;
                self.metadata.result = result;
            }
            Err(error) => {
                self.metadata.result = SteamMetadataLookupResult::unavailable(&app_id);
                if error.kind == ServiceErrorKind::Cancelled {
                    self.metadata.key = None;
                }
            }
        }
    }
}
