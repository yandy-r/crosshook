//! Hero Detail screen state: which game is open, its active profile, the tab
//! (remembered per game), and the profile, health and store-metadata loads.
//!
//! Parity oracle: Classic `GameDetail.tsx`, `HeroDetailHeader.tsx`,
//! `HeroDetailPanels.tsx` and `HeroDetailProfilesTab.tsx`.
//!
//! Hero state, including each game's remembered tab, lives for the session.
//! The bridge reads profile TOML and SQLite metadata, and records the selected
//! profile in the existing `last_used_profile` TOML setting.
//!
//! - **Per-game tab.** Every tab change is remembered under the game (the
//!   library card the hero was opened from). [`TabRequest::Remembered`] (Enter,
//!   click, the details button) reopens that tab; an explicit
//!   [`TabRequest::Tab`] (the card's Launch and Edit buttons) wins.
//! - **Stale replies.** Every load carries the generation it was issued under;
//!   opening another game, switching the active profile, reloading or closing
//!   starts a new generation, so an older reply is ignored. Store metadata
//!   belongs to the game (the card's Steam App ID, looked up at open in
//!   parallel with the profile, as Classic does), so it has its own generation
//!   and a profile switch keeps it.
//! - **Reloads keep what is shown.** A reload of the same profile (an app
//!   event, a save from the Profiles tab, a resync) keeps the loaded values on
//!   screen until the new ones arrive; only another profile shows loading
//!   states. Favorite-only changes never reach the hero (the bridge filters
//!   them; the header reads favorites from the Library).
//! - **Read-only summary.** A reload replaces only this read-only summary. The
//!   profile editor mounted in the Profiles tab (M2-05) owns its own draft, and
//!   nothing here ever writes into it (see Classic bug YAN-1987, where a reload
//!   overwrote unsaved edits).
//! - **Effects as data.** Launch ([`HeroEffect::Launch`], consumed by the
//!   M2-07 launch flow) and the Classic handoff ([`HeroEffect::OpenInClassic`])
//!   are effects the host runs; the host flushes pending autosave before the
//!   handoff (M2-05 owns autosave).
//!
//! ```
//! use crosshook_view_model::hero::{HeroDetailViewModel, HeroEffect, HeroIntent, HeroTab, TabRequest};
//! use crosshook_view_model::ViewModel;
//!
//! let mut vm = HeroDetailViewModel::default();
//! let open = || HeroIntent::Open {
//!     profile: "elden".into(),
//!     app_id: "1245620".into(),
//!     tab: TabRequest::Remembered,
//! };
//! let effects = vm.reduce(open());
//! assert_eq!(effects.len(), 4); // profile, health, last-used setting and store metadata
//! assert!(effects.contains(&HeroEffect::RecordLastUsedProfile("elden".into())));
//! vm.reduce(HeroIntent::SelectTab(HeroTab::History));
//! vm.reduce(HeroIntent::Close);
//! vm.reduce(open());
//! assert_eq!(vm.tab(), Some(HeroTab::History));
//! ```

use std::collections::BTreeMap;

use super::model::{visible_tabs, HeroTab};
use super::trainer::InjectionConfig;
use crate::launch::LaunchMethod;
use crate::profile::editor::TrainerLoadingMode;
use crate::ServiceError;

mod reduce;

/// Which tab an open request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabRequest {
    /// The game's remembered tab, or Overview the first time.
    Remembered,
    /// This tab.
    Tab(HeroTab),
}

/// Direction of a tab cycle (Ctrl+PgUp/PgDn, gamepad LB/RB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabStep {
    /// The previous visible tab, wrapping.
    Prev,
    /// The next visible tab, wrapping.
    Next,
}

/// The profile fields the hero shows (read-only).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeroProfile {
    /// Game display name; may be empty.
    pub game_name: String,
    /// Steam App ID for art and store metadata (trimmed); may be empty.
    pub art_app_id: String,
    /// Whether either profile section identifies a Steam game.
    pub has_steam_app_id: bool,
    /// Custom portrait art path; takes precedence over automatic art.
    pub custom_portrait_art_path: String,
    /// Launch method after inference.
    pub method: Option<LaunchMethod>,
    /// Game executable; may be empty.
    pub game_path: String,
    /// Trainer executable; may be empty.
    pub trainer_path: String,
    /// Wine prefix (the Steam compatdata path for Steam profiles); may be empty.
    pub prefix_path: String,
    /// Proton (the Steam Proton path for Steam profiles); may be empty.
    pub proton_path: String,
    /// Pre-launch hooks configured.
    pub pre_launch_hooks: usize,
    /// Post-exit hooks configured.
    pub post_exit_hooks: usize,
    /// `launch.optimizations.enabled_option_ids`, in saved order (the
    /// Overview's launch summary, M3-08).
    pub launch_optimizations: Vec<String>,
    /// Network isolation enabled.
    pub network_isolation: bool,
    /// Trainer type catalog id (`"unknown"` when unset).
    pub trainer_type: String,
    /// Trainer loading mode.
    pub trainer_loading_mode: TrainerLoadingMode,
    /// Whether trainer gamescope is on, as shown.
    pub trainer_gamescope_enabled: bool,
    /// Whether the shown trainer gamescope config is generated from the
    /// game config.
    pub trainer_gamescope_from_game: bool,
    /// Stored injection configuration and declared DLL hooks.
    pub injection: InjectionConfig,
}

impl HeroProfile {
    /// Whether a trainer is configured (drives the visible tabs).
    #[must_use]
    pub fn has_trainer(&self) -> bool {
        !self.trainer_path.trim().is_empty()
    }

    /// The Trainer tab's editable draft of this summary.
    #[must_use]
    pub fn trainer_draft(&self) -> super::trainer::TrainerDraft {
        super::trainer::TrainerDraft {
            trainer_path: self.trainer_path.clone(),
            trainer_type: if self.trainer_type.trim().is_empty() {
                crate::profile::editor::sections::trainer::UNKNOWN_TRAINER_TYPE.to_owned()
            } else {
                self.trainer_type.clone()
            },
            loading_mode: self.trainer_loading_mode,
            gamescope_enabled: self.trainer_gamescope_enabled,
            gamescope_from_game: self.trainer_gamescope_from_game,
            injection: self.injection.clone(),
        }
    }
}

/// Overall profile health.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthLevel {
    /// Every path checks out.
    Healthy,
    /// Something changed since the last good launch.
    Stale,
    /// A required path is missing or wrong.
    Broken,
}

impl HealthLevel {
    /// Label, as Classic shows the status.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Stale => "stale",
            Self::Broken => "broken",
        }
    }
}

/// One health issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthIssueLine {
    /// `error`, `warning` or `info`.
    pub severity: String,
    /// User-facing message.
    pub message: String,
}

/// Offline readiness of the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineReadiness {
    /// Readiness score, 0 to 100.
    pub score: u8,
    /// Readiness state id (`ready`, `needs_network`, ...).
    pub state: String,
    /// When it was computed.
    pub checked_at: String,
    /// Why it is not ready.
    pub blocking_reasons: Vec<String>,
}

impl OfflineReadiness {
    /// `needs network (40%)`, as Classic's `readinessLabel`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{} ({}%)", self.state.replace('_', " "), self.score)
    }
}

/// Health summary of the active profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroHealth {
    /// Overall level.
    pub level: HealthLevel,
    /// Launch method the check used.
    pub launch_method: String,
    /// When it was checked.
    pub checked_at: String,
    /// At most [`HEALTH_ISSUES_SHOWN`] issues, in report order.
    pub issues: Vec<HealthIssueLine>,
    /// Offline readiness, when computed.
    pub offline: Option<OfflineReadiness>,
}

/// Most health issues the Overview lists (Classic `issues.slice(0, 5)`).
pub const HEALTH_ISSUES_SHOWN: usize = 5;

/// Steam store metadata for the game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreMetadata {
    /// Whether details are available (fresh or cached).
    pub available: bool,
    /// Served from a stale cache.
    pub stale: bool,
    /// Steam title.
    pub name: Option<String>,
    /// Short description.
    pub description: Option<String>,
    /// Genre names.
    pub genres: Vec<String>,
}

/// One load's state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Load<T> {
    /// Not requested (e.g. no Steam App ID for metadata).
    #[default]
    Idle,
    /// In flight.
    Loading,
    /// Loaded.
    Ready(T),
    /// Failed.
    Failed(ServiceError),
}

impl<T> Load<T> {
    /// The loaded value, if any.
    #[must_use]
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    /// Whether the load is in flight.
    #[must_use]
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }
}

/// User actions and service results the hero accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroIntent {
    /// Opens the game of library card `profile` (its active profile is
    /// `profile`; trimmed, blank is ignored). Reopening the open game only
    /// applies `tab`.
    Open {
        /// Library card (profile) name.
        profile: String,
        /// The card's Steam App ID; store metadata is looked up when numeric.
        app_id: String,
        /// Tab to show.
        tab: TabRequest,
    },
    /// Back to the Library. The remembered tabs stay.
    Close,
    /// The user picked a tab (ignored when not visible).
    SelectTab(HeroTab),
    /// Ctrl+PgUp/PgDn or gamepad LB/RB.
    CycleTab(TabStep),
    /// The user picked another profile card of this game as the active one.
    SelectProfile(String),
    /// A rename committed or was undone.
    ProfileRenamed {
        /// Previous name.
        from: String,
        /// Saved name.
        to: String,
    },
    /// Reload everything shown.
    Refresh,
    /// Profiles changed on disk (`names` empty means any): reloads when the
    /// active profile may be among them.
    ProfilesChanged(Vec<String>),
    /// Result of [`HeroEffect::LoadProfile`].
    ProfileLoaded {
        /// Generation from the effect.
        generation: u64,
        /// Load outcome.
        result: Result<HeroProfile, ServiceError>,
    },
    /// Result of [`HeroEffect::LoadHealth`].
    HealthLoaded {
        /// Generation from the effect.
        generation: u64,
        /// Load outcome.
        result: Result<HeroHealth, ServiceError>,
    },
    /// Result of [`HeroEffect::LoadMetadata`].
    MetadataLoaded {
        /// Generation from the effect.
        generation: u64,
        /// Load outcome.
        result: Result<StoreMetadata, ServiceError>,
    },
    /// The primary Launch call to action (header or Overview).
    Launch,
    /// "Switch to Classic at this tab" on a placeholder tab.
    OpenInClassic,
}

/// Service calls and handoffs the hero asks the host for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroEffect {
    /// Remember the profile chosen in Hero Detail for startup.
    RecordLastUsedProfile(String),
    /// Load profile `name`; answer with [`HeroIntent::ProfileLoaded`].
    LoadProfile {
        /// Generation to echo back.
        generation: u64,
        /// Profile name.
        name: String,
    },
    /// Load the health of profile `name`; answer with [`HeroIntent::HealthLoaded`].
    LoadHealth {
        /// Generation to echo back.
        generation: u64,
        /// Profile name.
        name: String,
    },
    /// Look up Steam store metadata; answer with [`HeroIntent::MetadataLoaded`].
    LoadMetadata {
        /// Metadata generation to echo back (separate from the profile one).
        generation: u64,
        /// Numeric Steam App ID.
        app_id: String,
    },
    /// Launch `profile` (the M2-07 launch flow consumes this; until then the
    /// host shows the Launch options tab).
    Launch {
        /// Active profile name.
        profile: String,
    },
    /// Hand the instance to Classic at `tab`: flush pending autosave, exit the
    /// native UI and start Classic. Never a second concurrent UI.
    OpenInClassic {
        /// Tab to open Classic at.
        tab: HeroTab,
        /// Game (library card) shown.
        profile: String,
    },
}

/// The open game.
#[derive(Debug, Clone)]
struct OpenHero {
    /// Library card the hero was opened from: the game's identity.
    game: String,
    /// The card's trimmed Steam App ID (store metadata).
    app_id: String,
    /// Active profile (a card of this game).
    active: String,
    tab: HeroTab,
    profile: Load<HeroProfile>,
    health: Load<HeroHealth>,
    metadata: Load<StoreMetadata>,
}

/// Hero Detail state; see the module docs.
#[derive(Debug, Clone, Default)]
pub struct HeroDetailViewModel {
    open: Option<OpenHero>,
    /// Last tab of each game, by library card name.
    remembered: BTreeMap<String, HeroTab>,
    /// Generation of the profile and health loads.
    generation: u64,
    /// Generation of the store-metadata load.
    metadata_generation: u64,
}

impl HeroDetailViewModel {
    /// Whether a game is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The library card the open game came from.
    #[must_use]
    pub fn game(&self) -> Option<&str> {
        self.open.as_ref().map(|open| open.game.as_str())
    }

    /// The active profile of the open game.
    #[must_use]
    pub fn active_profile(&self) -> Option<&str> {
        self.open.as_ref().map(|open| open.active.as_str())
    }

    /// The shown tab.
    #[must_use]
    pub fn tab(&self) -> Option<HeroTab> {
        self.open.as_ref().map(|open| open.tab)
    }

    /// The tab [`HeroIntent::CycleTab`] with `step` would show: the next or
    /// previous visible tab, wrapping at both ends, or the first visible tab
    /// when the shown one is hidden. `None` while no game is open.
    #[must_use]
    pub fn cycle_target(&self, step: TabStep) -> Option<HeroTab> {
        let current = self.tab()?;
        let tabs = self.visible_tabs();
        let Some(index) = tabs.iter().position(|&tab| tab == current) else {
            return Some(tabs.first().copied().unwrap_or_default());
        };
        let next = match step {
            TabStep::Next => (index + 1) % tabs.len(),
            TabStep::Prev => (index + tabs.len() - 1) % tabs.len(),
        };
        Some(tabs[next])
    }

    /// The remembered tab of `game`, if it was ever opened this session.
    #[must_use]
    pub fn remembered_tab(&self, game: &str) -> Option<HeroTab> {
        self.remembered.get(game).copied()
    }

    /// Tabs to draw, in order, for the loaded profile (all six until it loads).
    #[must_use]
    pub fn visible_tabs(&self) -> &'static [HeroTab] {
        let profile = self.open.as_ref().and_then(|open| open.profile.ready());
        visible_tabs(
            profile
                .and_then(|p| p.method)
                .unwrap_or(LaunchMethod::Native),
            profile.is_some_and(HeroProfile::has_trainer),
        )
    }

    /// The active profile's summary load.
    #[must_use]
    pub fn profile(&self) -> Option<&Load<HeroProfile>> {
        self.open.as_ref().map(|open| &open.profile)
    }

    /// The active profile's health load.
    #[must_use]
    pub fn health(&self) -> Option<&Load<HeroHealth>> {
        self.open.as_ref().map(|open| &open.health)
    }

    /// The store metadata load.
    #[must_use]
    pub fn metadata(&self) -> Option<&Load<StoreMetadata>> {
        self.open.as_ref().map(|open| &open.metadata)
    }
}

#[cfg(test)]
mod tests;
