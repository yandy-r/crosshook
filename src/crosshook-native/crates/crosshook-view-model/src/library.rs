//! Library screen view-model: search, filter, sort, view mode, selection and
//! the Currently Playing count.
//!
//! Parity oracle: React `LibraryPage.tsx`, `useLibraryProfiles.ts` and
//! `runningSessionsStore.ts`.
//!
//! Storage boundary: the view mode is a TOML setting (`[ui]
//! library_view_mode`, read and written through [`LibraryEffect::LoadViewMode`]
//! and [`LibraryEffect::SaveViewMode`]); favorites are SQLite metadata owned
//! by the profile service. Search text, filter, sort, selection and the
//! running set are runtime-only, as in Classic.
//!
//! ```
//! use crosshook_view_model::library::{LibraryEffect, LibraryIntent, LibraryViewModel, ProfileCard};
//! use crosshook_view_model::ViewModel;
//!
//! let mut vm = LibraryViewModel::default();
//! assert_eq!(vm.reduce(LibraryIntent::Refresh), [LibraryEffect::LoadProfiles]);
//! let card = |name: &str| ProfileCard {
//!     name: name.into(),
//!     game_name: String::new(),
//!     steam_app_id: String::new(),
//!     custom_cover_art_path: None,
//!     custom_portrait_art_path: None,
//!     is_favorite: false,
//!     version: None,
//! };
//! vm.reduce(LibraryIntent::ProfilesLoaded(Ok(vec![card("alpha"), card("beta")])));
//! vm.reduce(LibraryIntent::SetQuery("  BE ".into()));
//! assert_eq!(vm.visible_names().collect::<Vec<_>>(), ["beta"]);
//! ```

use std::collections::{BTreeMap, VecDeque};

use crate::ServiceError;

pub mod activity;
#[cfg(feature = "app")]
mod app;
pub mod collection_defaults;
pub mod collection_import;
pub mod collection_view;
pub mod collections;
mod reduce;
pub mod select;
pub mod selection;
mod sessions;
pub mod steam_import;

#[cfg(feature = "app")]
pub use app::{running_snapshot, session_event};
pub use sessions::{RunningProfiles, RunningSession, SessionEvent, SessionId, SessionKind};

/// One library card, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileCard {
    /// Profile name (file stem); unique within the library.
    pub name: String,
    /// Effective game display name; may be empty.
    pub game_name: String,
    /// Trimmed Steam App ID used for art; may be empty.
    pub steam_app_id: String,
    /// Custom cover art path (the list row's landscape art); takes
    /// precedence over the app-id lookup.
    pub custom_cover_art_path: Option<String>,
    /// Custom portrait art path (the grid card's 2:3 art, Classic
    /// `LibraryCard`); takes precedence over the app-id lookup.
    pub custom_portrait_art_path: Option<String>,
    /// Whether the profile is a favorite.
    pub is_favorite: bool,
    /// The status stored with the profile's latest version snapshot; `None`
    /// without a snapshot or without the metadata store (no badge).
    pub version: Option<crate::version::VersionStatus>,
}

/// Which cards the list keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibraryFilter {
    /// Every card.
    #[default]
    All,
    /// Favorites only.
    Favorites,
    /// Cards with a Steam App ID that is non-empty and not `"0"`. This means
    /// "has a Steam/art app id", not "installed on disk" (React parity).
    Installed,
    /// Cards whose exact name has a live game session.
    CurrentlyRunning,
}

/// List order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibrarySort {
    /// Source order (the backend's profile-name byte order).
    #[default]
    Recent,
    /// By display name; see [`select::name_order`].
    Name,
}

/// How the library lays its cards out; persisted as `[ui] library_view_mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibraryViewMode {
    /// Cover-art cards in a grid.
    #[default]
    Grid,
    /// One row per profile.
    List,
}

/// Where the profile list stands, for the loading and empty states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadState {
    /// No load has answered yet: show placeholder tiles.
    Loading,
    /// The first load failed and nothing is shown: show the error with a retry.
    Failed,
    /// Profiles are loaded (possibly none).
    Loaded,
}

/// A non-blocking message for the user (a toast), with no state attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryNotice {
    /// A favorite change could not be saved; the card shows the stored value again.
    FavoriteNotSaved {
        /// Profile name.
        name: String,
        /// Why the save failed.
        error: ServiceError,
    },
    /// The view mode applies for this session but could not be saved.
    ViewModeNotSaved(ServiceError),
}

/// How many recent notices [`LibraryViewModel::notices_after`] keeps.
pub const NOTICE_HISTORY: usize = 8;

/// User actions and service results the library accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryIntent {
    /// Result of [`LibraryEffect::LoadProfiles`]. `Ok` replaces the list and
    /// clears [`LibraryViewModel::load_error`]; `Err` keeps the previous list
    /// and sets it.
    ProfilesLoaded(Result<Vec<ProfileCard>, ServiceError>),
    /// Reload the profiles.
    Refresh,
    /// Update a renamed card immediately while refreshing its persisted summary.
    ProfileRenamed {
        /// Previous name.
        from: String,
        /// Saved name.
        to: String,
    },
    /// New search text (trimmed and lowercased when matching).
    SetQuery(String),
    /// New filter.
    SetFilter(LibraryFilter),
    /// New sort.
    SetSort(LibrarySort),
    /// Flip the favorite flag of the named card (optimistic).
    ToggleFavorite(String),
    /// Result of the [`LibraryEffect::SetFavorite`] for `name` and
    /// `favorite`, echoed from the effect. Replies may arrive in any order.
    /// `Ok` confirms `favorite`; `Err` keeps the confirmed value and adds a
    /// [`LibraryNotice::FavoriteNotSaved`]. Once no save for the profile is
    /// in flight, its card shows the confirmed value.
    FavoriteSaved {
        /// Profile name from the effect.
        name: String,
        /// Requested flag from the effect.
        favorite: bool,
        /// Save outcome.
        result: Result<(), ServiceError>,
    },
    /// The bridge has subscribed to session events: requests the first
    /// running-sessions snapshot. The bridge never requests a snapshot on its
    /// own, so every reply carries a token the view-model issued.
    Start,
    /// Result of [`LibraryEffect::RequestRunningSessions`] with `token`.
    /// Only the reply to the latest request applies; others are ignored.
    RunningSnapshot {
        /// Token from the effect.
        token: u64,
        /// Live sessions.
        sessions: Vec<RunningSession>,
        /// Registry change sequence the sessions reflect.
        seq: u64,
    },
    /// A session event from the app event bus.
    Session(SessionEvent),
    /// Only favorite flags changed (`favorite_toggled`): re-read the
    /// favorites, not every profile.
    RefreshFavorites,
    /// Result of [`LibraryEffect::LoadFavorites`]: the favorite profile names.
    /// Cards with a save in flight keep showing their latest request (the
    /// value becomes their confirmed one); `Err` changes nothing.
    FavoritesLoaded(Result<Vec<String>, ServiceError>),
    /// Read the stored view mode.
    LoadViewMode,
    /// Result of [`LibraryEffect::LoadViewMode`]. Ignored once the user has
    /// picked a mode, and on error (the default stays).
    ViewModeLoaded(Result<LibraryViewMode, ServiceError>),
    /// The user picked a view mode: applies at once and is saved when it
    /// changed, or always while the stored mode is not read yet.
    SetViewMode(LibraryViewMode),
    /// Result of [`LibraryEffect::SaveViewMode`]. `Err` keeps the mode for the
    /// session and adds a [`LibraryNotice::ViewModeNotSaved`].
    ViewModeSaved {
        /// Mode from the effect.
        mode: LibraryViewMode,
        /// Save outcome.
        result: Result<(), ServiceError>,
    },
    /// Selects the named card for the inspector (`None` clears). Kept by name,
    /// so it survives search, filter and reload changes.
    Select(Option<String>),
    /// Whether favorites can be stored (the metadata store is available).
    /// While not, favorite toggles are ignored and the Favorites filter falls
    /// back to All.
    SetFavoritesAvailable(bool),
}

/// Service calls the library asks the bridge to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryEffect {
    /// Load profile summaries and favorites; answer with
    /// [`LibraryIntent::ProfilesLoaded`].
    LoadProfiles,
    /// Persist a favorite flag; answer with [`LibraryIntent::FavoriteSaved`].
    SetFavorite {
        /// Profile name.
        name: String,
        /// New favorite flag.
        favorite: bool,
    },
    /// Read a running-sessions snapshot; answer with
    /// [`LibraryIntent::RunningSnapshot`] carrying `token`.
    RequestRunningSessions {
        /// Request token to echo back.
        token: u64,
    },
    /// Read the favorite profile names; answer with
    /// [`LibraryIntent::FavoritesLoaded`].
    LoadFavorites,
    /// Read `[ui] library_view_mode`; answer with
    /// [`LibraryIntent::ViewModeLoaded`].
    LoadViewMode,
    /// Write `[ui] library_view_mode`; answer with
    /// [`LibraryIntent::ViewModeSaved`]. Saves must apply in the order they
    /// were requested, so the last pick wins.
    SaveViewMode(LibraryViewMode),
    /// Remember a named selection for startup.
    RecordLastUsedProfile(String),
}

/// Favorite saves in flight for one profile.
#[derive(Debug, Clone, Copy)]
struct PendingFavorite {
    /// Last value the backend confirmed (or loaded, before any save).
    confirmed: bool,
    /// Value of the latest request; shown while saves are in flight.
    latest: bool,
    /// Saves without a reply yet; at least 1 while the entry exists.
    in_flight: usize,
}

/// Library screen state.
///
/// The visible list is cached and recomputed inside
/// [`reduce`](crate::ViewModel::reduce) when it can change, so selectors are cheap
/// enough to call every frame.
#[derive(Debug, Clone)]
pub struct LibraryViewModel {
    cards: Vec<ProfileCard>,
    /// Lowercase search keys from [`select::search_keys`], built once per load.
    keys: Vec<String>,
    query: String,
    filter: LibraryFilter,
    sort: LibrarySort,
    load_error: Option<ServiceError>,
    running: RunningProfiles,
    /// Profiles with favorite saves in flight; removed when the last reply
    /// arrives.
    pending_favorites: BTreeMap<String, PendingFavorite>,
    visible: Vec<usize>,
    loaded: bool,
    view_mode: LibraryViewMode,
    /// The user picked a mode this session; a late stored value is ignored.
    view_mode_chosen: bool,
    /// The stored mode was read (or the read failed); until then the shown
    /// mode is provisional and any pick is saved.
    view_mode_loaded: bool,
    selected: Option<String>,
    favorites_available: bool,
    /// The last [`NOTICE_HISTORY`] notices with their sequence numbers.
    notices: VecDeque<(u64, LibraryNotice)>,
    notice_seq: u64,
}

impl Default for LibraryViewModel {
    fn default() -> Self {
        Self {
            cards: Vec::new(),
            keys: Vec::new(),
            query: String::new(),
            filter: LibraryFilter::default(),
            sort: LibrarySort::default(),
            load_error: None,
            running: RunningProfiles::default(),
            pending_favorites: BTreeMap::new(),
            visible: Vec::new(),
            loaded: false,
            view_mode: LibraryViewMode::default(),
            view_mode_chosen: false,
            view_mode_loaded: false,
            selected: None,
            favorites_available: true,
            notices: VecDeque::new(),
            notice_seq: 0,
        }
    }
}

impl LibraryViewModel {
    /// Visible cards, in display order.
    pub fn visible(&self) -> impl Iterator<Item = &ProfileCard> + '_ {
        self.visible.iter().map(|&index| &self.cards[index])
    }

    /// Names of the visible cards, in display order.
    pub fn visible_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.visible().map(|card| card.name.as_str())
    }

    /// Current search text, as typed.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Current filter.
    #[must_use]
    pub fn filter(&self) -> LibraryFilter {
        self.filter
    }

    /// Current sort.
    #[must_use]
    pub fn sort(&self) -> LibrarySort {
        self.sort
    }

    /// Last load error, shown as a banner.
    #[must_use]
    pub fn load_error(&self) -> Option<&ServiceError> {
        self.load_error.as_ref()
    }

    /// Currently Playing badge count; see
    /// [`RunningProfiles::currently_playing_count`]. The UI hides the badge at 0.
    #[must_use]
    pub fn currently_playing_count(&self) -> usize {
        self.running.currently_playing_count()
    }

    /// Whether `profile_name` has a live game session.
    #[must_use]
    pub fn is_running(&self, profile_name: &str) -> bool {
        self.running.contains(profile_name)
    }

    /// Number of visible cards.
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// The visible card at display position `index`.
    #[must_use]
    pub fn visible_at(&self, index: usize) -> Option<&ProfileCard> {
        self.visible.get(index).map(|&card| &self.cards[card])
    }

    /// Loading, failed or loaded; see [`LoadState`].
    #[must_use]
    pub fn load_state(&self) -> LoadState {
        match (self.loaded, &self.load_error) {
            (true, _) => LoadState::Loaded,
            (false, Some(_)) => LoadState::Failed,
            (false, None) => LoadState::Loading,
        }
    }

    /// Whether the library is loaded and holds no profiles at all (the
    /// "Add your first game" state, not "no matches").
    #[must_use]
    pub fn has_no_profiles(&self) -> bool {
        self.loaded && self.cards.is_empty()
    }

    /// Current view mode.
    #[must_use]
    pub fn view_mode(&self) -> LibraryViewMode {
        self.view_mode
    }

    /// Returns the card for a saved profile, including filtered-out cards.
    pub fn profile(&self, name: &str) -> Option<&ProfileCard> {
        self.cards.iter().find(|card| card.name == name)
    }

    /// Favorite cards in library order, including filtered-out cards.
    pub fn favorites(&self) -> impl Iterator<Item = &ProfileCard> {
        self.cards.iter().filter(|card| card.is_favorite)
    }

    /// Number of favorite cards, including filtered-out cards (the sidebar
    /// Favorites badge). Zero while no profiles are loaded.
    #[must_use]
    pub fn favorites_count(&self) -> usize {
        self.cards.iter().filter(|card| card.is_favorite).count()
    }

    /// Selection identity, even while the card list is reloading after a profile change.
    pub fn selected_name(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The selected card, if it is still in the library.
    #[must_use]
    pub fn selected(&self) -> Option<&ProfileCard> {
        let name = self.selected_name()?;
        self.profile(name)
    }

    /// Display position of the selected card among the visible ones.
    #[must_use]
    pub fn selected_index(&self) -> Option<usize> {
        let name = self.selected_name()?;
        self.visible().position(|card| card.name == name)
    }

    /// The profiles of the game `name` belongs to, in source order (Hero
    /// Detail's Profiles tab; Classic `GameDetail` groups by `gameName`). A
    /// profile without a game name is its own group, rather than Classic's
    /// grouping of every unnamed profile together. Empty when `name` is not
    /// in the library.
    #[must_use]
    pub fn same_game_profiles(&self, name: &str) -> Vec<&ProfileCard> {
        let Some(card) = self.cards.iter().find(|card| card.name == name) else {
            return Vec::new();
        };
        let game = card.game_name.trim();
        if game.is_empty() {
            return vec![card];
        }
        self.cards
            .iter()
            .filter(|other| other.game_name.trim() == game)
            .collect()
    }

    /// Whether favorites can be changed and filtered on.
    #[must_use]
    pub fn favorites_available(&self) -> bool {
        self.favorites_available
    }

    /// Notices newer than `seen` (a sequence number from an earlier call, 0 at
    /// first), oldest first. At most [`NOTICE_HISTORY`] are kept.
    pub fn notices_after(&self, seen: u64) -> impl Iterator<Item = (u64, &LibraryNotice)> + '_ {
        self.notices
            .iter()
            .filter(move |(seq, _)| *seq > seen)
            .map(|(seq, notice)| (*seq, notice))
    }
}

#[cfg(test)]
mod prefs_tests;
#[cfg(test)]
mod proptests;
#[cfg(test)]
mod tests;
