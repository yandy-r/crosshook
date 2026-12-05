//! Settings page state machine: snapshot, drafts, partial patches,
//! per-section save status and restart detection. Pure: time (the save
//! debounce) lives in the bridge, which coalesces the
//! [`PageEffect::SaveSection`] effects this model emits immediately.

use super::live_lists::LiveData;
use super::page::{
    ContrastChoice, ControllerChoice, DensityChoice, MotionChoice, RendererChoice, RendererSource,
    RunnerChoice, SettingsSection,
};
use super::LogFilter;
use crate::error::ServiceError;
use crate::secret::Secret;

/// Message shown when `recent_files_limit` text is not an integer in
/// `1..=100` (shared with the worked example).
pub const PAGE_RECENT_LIMIT_MESSAGE: &str = "Enter a whole number from 1 to 100.";
/// Message shown when `config_history_max_revisions` text is not an
/// integer in `5..=100`.
pub const PAGE_HISTORY_LIMIT_MESSAGE: &str = "Enter a whole number from 5 to 100.";
/// Message shown when the UI scale text is not a number in `0.75..=2.0`.
pub const PAGE_SCALE_MESSAGE: &str = "Enter a scale from 0.75 to 2.0.";

/// Recent-files lists as the page shows them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecentFiles {
    /// Game executable paths, most recent first.
    pub game_paths: Vec<String>,
    /// Trainer executable paths, most recent first.
    pub trainer_paths: Vec<String>,
    /// DLL paths, most recent first.
    pub dll_paths: Vec<String>,
}

/// Renderer state the Appearance section shows: what is persisted, what
/// this process actually runs, and where the request came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererInfo {
    /// `[ui].renderer` as stored.
    pub persisted: RendererChoice,
    /// Renderer this process runs with (the bridge plan).
    pub effective: RendererChoice,
    /// The request `effective` came from: `Auto` when the automatic decision
    /// picked it (M5-03), so a draft of `auto` needs no restart even while
    /// `auto` runs a fallback renderer.
    pub requested: RendererChoice,
    /// Where the effective request came from.
    pub source: RendererSource,
    /// Why the effective renderer was chosen, as a path-free clause
    /// ("it is the preferred GPU path"); empty when unknown.
    pub reason: String,
}

impl RendererInfo {
    /// The Appearance section's "Active renderer" line: the renderer, where
    /// the request came from and, when known, why (M5-03).
    pub fn active_text(&self) -> String {
        let base = format!("{} (from {})", self.effective.label(), self.source.as_str());
        if self.reason.is_empty() {
            base
        } else {
            format!("{base}, because {}", self.reason)
        }
    }
}

impl Default for RendererInfo {
    fn default() -> Self {
        Self {
            persisted: RendererChoice::Auto,
            effective: RendererChoice::Auto,
            requested: RendererChoice::Auto,
            source: RendererSource::Default,
            reason: String::new(),
        }
    }
}

/// Settings as loaded, before any edit: the baseline every draft is
/// compared against. Plain data; the bridge maps core/app types into it.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsSnapshot {
    /// Open the most recently used profile on startup.
    pub auto_load_last_profile: bool,
    /// Most recently used profile name (read-only in the UI).
    pub last_used_profile: String,
    /// Default Proton path for new profiles; empty = built-in detection.
    pub default_proton_path: String,
    /// Default launch method for new profiles; empty = auto.
    pub default_launch_method: String,
    /// Bundled optimization preset id for new profiles; empty = none.
    pub default_bundled_preset_id: String,
    /// `source_directory` or `copy_to_prefix`.
    pub default_trainer_loading_mode: String,
    /// Global runner preference.
    pub runner: RunnerChoice,
    /// Online umu GAMEID lookup enabled.
    pub umu_lookup_enabled: bool,
    /// Effective Steam client install path (read-only display).
    pub steam_client_path: String,
    /// Preselected Proton Manager provider id.
    pub proton_provider: String,
    /// Proton install-root override; empty = auto-pick.
    pub proton_install_root: String,
    /// Include prereleases in the Proton catalog.
    pub proton_include_prereleases: bool,
    /// Show ProtonUp runtime suggestions.
    pub proton_auto_suggest: bool,
    /// ProtonUp binary override; empty = auto-detect.
    pub proton_binary_path: String,
    /// `[ui] ui_scale` in `0.75..=2.0`.
    pub ui_scale: f64,
    /// `[ui] density`.
    pub density: DensityChoice,
    /// Log verbosity.
    pub log_filter: LogFilter,
    /// Start with the console drawer collapsed.
    pub console_collapsed_default: bool,
    /// Max recent paths per list, `1..=100`.
    pub recent_files_limit: u32,
    /// Recent-files lists.
    pub recent_files: RecentFiles,
    /// High-contrast preference.
    pub contrast: ContrastChoice,
    /// Reduced-motion preference.
    pub motion: MotionChoice,
    /// Controller navigation preference.
    pub controller: ControllerChoice,
    /// Winetricks/protontricks binary override; empty = auto-detect.
    pub protontricks_path: String,
    /// Auto-install missing prefix deps on first launch.
    pub auto_install_prefix_deps: bool,
    /// Profiles directory override; empty = default.
    pub profiles_directory: String,
    /// Profiles directory resolved from the override.
    pub resolved_profiles_directory: String,
    /// Profiles directory this process actually uses.
    pub active_profiles_directory: String,
    /// Whether the resolved directory needs a restart to take effect.
    pub profiles_requires_restart: bool,
    /// Config-history retention cap per profile, `5..=100`.
    pub config_history_max: u32,
    /// Whether a SteamGridDB key is stored (the key itself never loads).
    pub has_steamgriddb_key: bool,
    /// Renderer state for the Appearance section.
    pub renderer: RendererInfo,
}

impl Default for SettingsSnapshot {
    fn default() -> Self {
        Self {
            auto_load_last_profile: false,
            last_used_profile: String::new(),
            default_proton_path: String::new(),
            default_launch_method: String::new(),
            default_bundled_preset_id: String::new(),
            default_trainer_loading_mode: "source_directory".to_owned(),
            runner: RunnerChoice::Auto,
            umu_lookup_enabled: false,
            steam_client_path: String::new(),
            proton_provider: "ge-proton".to_owned(),
            proton_install_root: String::new(),
            proton_include_prereleases: false,
            proton_auto_suggest: true,
            proton_binary_path: String::new(),
            ui_scale: 1.0,
            density: DensityChoice::Comfortable,
            log_filter: LogFilter::Info,
            console_collapsed_default: true,
            recent_files_limit: 10,
            recent_files: RecentFiles::default(),
            contrast: ContrastChoice::Auto,
            motion: MotionChoice::Auto,
            controller: ControllerChoice::Auto,
            protontricks_path: String::new(),
            auto_install_prefix_deps: false,
            profiles_directory: String::new(),
            resolved_profiles_directory: String::new(),
            active_profiles_directory: String::new(),
            profiles_requires_restart: false,
            config_history_max: 20,
            has_steamgriddb_key: false,
            renderer: RendererInfo::default(),
        }
    }
}

/// Editable draft values, as the inputs hold them. Text fields keep the
/// typed text; the patch builder trims and parses.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsDraft {
    /// See [`SettingsSnapshot::auto_load_last_profile`].
    pub auto_load_last_profile: bool,
    /// See [`SettingsSnapshot::default_proton_path`].
    pub default_proton_path: String,
    /// See [`SettingsSnapshot::default_launch_method`].
    pub default_launch_method: String,
    /// See [`SettingsSnapshot::default_bundled_preset_id`].
    pub default_bundled_preset_id: String,
    /// See [`SettingsSnapshot::default_trainer_loading_mode`].
    pub default_trainer_loading_mode: String,
    /// See [`SettingsSnapshot::runner`].
    pub runner: RunnerChoice,
    /// See [`SettingsSnapshot::umu_lookup_enabled`].
    pub umu_lookup_enabled: bool,
    /// See [`SettingsSnapshot::proton_provider`].
    pub proton_provider: String,
    /// See [`SettingsSnapshot::proton_install_root`].
    pub proton_install_root: String,
    /// See [`SettingsSnapshot::proton_include_prereleases`].
    pub proton_include_prereleases: bool,
    /// See [`SettingsSnapshot::proton_auto_suggest`].
    pub proton_auto_suggest: bool,
    /// See [`SettingsSnapshot::proton_binary_path`].
    pub proton_binary_path: String,
    /// UI scale as typed; parsed to `0.75..=2.0` for the patch.
    pub ui_scale_text: String,
    /// See [`SettingsSnapshot::density`].
    pub density: DensityChoice,
    /// See [`SettingsSnapshot::renderer`].
    pub renderer: RendererChoice,
    /// See [`SettingsSnapshot::log_filter`].
    pub log_filter: LogFilter,
    /// Start with the console drawer expanded (inverse of the stored
    /// `console_drawer_collapsed_default`, matching Classic's label).
    pub console_expanded_default: bool,
    /// Recent-files limit as typed; parsed to `1..=100`.
    pub recent_files_limit_text: String,
    /// See [`SettingsSnapshot::contrast`].
    pub contrast: ContrastChoice,
    /// See [`SettingsSnapshot::motion`].
    pub motion: MotionChoice,
    /// See [`SettingsSnapshot::controller`].
    pub controller: ControllerChoice,
    /// See [`SettingsSnapshot::protontricks_path`].
    pub protontricks_path: String,
    /// See [`SettingsSnapshot::auto_install_prefix_deps`].
    pub auto_install_prefix_deps: bool,
    /// See [`SettingsSnapshot::profiles_directory`].
    pub profiles_directory: String,
    /// Config-history cap as typed; parsed to `5..=100`.
    pub config_history_text: String,
    /// New SteamGridDB key being typed (empty = no change pending).
    /// Never logged; `Debug` is redacted through [`Secret`].
    pub steamgriddb_key: Secret,
}

impl SettingsDraft {
    /// Draft seeded from a loaded snapshot.
    pub fn from_snapshot(snapshot: &SettingsSnapshot) -> Self {
        Self {
            auto_load_last_profile: snapshot.auto_load_last_profile,
            default_proton_path: snapshot.default_proton_path.clone(),
            default_launch_method: snapshot.default_launch_method.clone(),
            default_bundled_preset_id: snapshot.default_bundled_preset_id.clone(),
            default_trainer_loading_mode: snapshot.default_trainer_loading_mode.clone(),
            runner: snapshot.runner,
            umu_lookup_enabled: snapshot.umu_lookup_enabled,
            proton_provider: snapshot.proton_provider.clone(),
            proton_install_root: snapshot.proton_install_root.clone(),
            proton_include_prereleases: snapshot.proton_include_prereleases,
            proton_auto_suggest: snapshot.proton_auto_suggest,
            proton_binary_path: snapshot.proton_binary_path.clone(),
            ui_scale_text: format_scale(snapshot.ui_scale),
            density: snapshot.density,
            renderer: snapshot.renderer.persisted,
            log_filter: snapshot.log_filter,
            console_expanded_default: !snapshot.console_collapsed_default,
            recent_files_limit_text: snapshot.recent_files_limit.to_string(),
            contrast: snapshot.contrast,
            motion: snapshot.motion,
            controller: snapshot.controller,
            protontricks_path: snapshot.protontricks_path.clone(),
            auto_install_prefix_deps: snapshot.auto_install_prefix_deps,
            profiles_directory: snapshot.profiles_directory.clone(),
            config_history_text: snapshot.config_history_max.to_string(),
            steamgriddb_key: Secret::default(),
        }
    }
}

/// Formats a scale without trailing noise (`1` for `1.0`, `1.25` stays).
fn format_scale(scale: f64) -> String {
    if scale.fract() == 0.0 {
        format!("{}", scale as i64)
    } else {
        format!("{scale}")
    }
}

/// Parses UI-scale text to `0.75..=2.0`.
pub fn parse_scale(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && (0.75..=2.0).contains(v))
}

/// Parses recent-files limit text to `1..=100`.
pub fn parse_recent_limit(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|v| (1..=100).contains(v))
}

/// Parses config-history cap text to `5..=100`.
pub fn parse_history_limit(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|v| (5..=100).contains(v))
}

/// Typed partial update for one section: only the fields that changed.
/// The bridge applies it with `SettingsService::update`, so layout keys,
/// the SteamGridDB key and unknown keys are never touched. `Debug` never
/// holds a secret: the key travels only in [`PageEffect::SaveSteamKey`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsPatch {
    /// General: auto-load last profile.
    pub auto_load_last_profile: Option<bool>,
    /// General: default Proton path (trimmed).
    pub default_proton_path: Option<String>,
    /// General: default launch method.
    pub default_launch_method: Option<String>,
    /// General: bundled preset id (trimmed).
    pub default_bundled_preset_id: Option<String>,
    /// General: trainer loading mode.
    pub default_trainer_loading_mode: Option<String>,
    /// Runner: runner preference.
    pub runner: Option<RunnerChoice>,
    /// Runner: umu lookup enabled.
    pub umu_lookup_enabled: Option<bool>,
    /// Proton defaults: provider id (trimmed).
    pub proton_provider: Option<String>,
    /// Proton defaults: install root (trimmed).
    pub proton_install_root: Option<String>,
    /// Proton defaults: include prereleases.
    pub proton_include_prereleases: Option<bool>,
    /// Proton defaults: auto-suggest.
    pub proton_auto_suggest: Option<bool>,
    /// Proton defaults: binary path (trimmed).
    pub proton_binary_path: Option<String>,
    /// Appearance: `[ui] ui_scale`.
    pub ui_scale: Option<f64>,
    /// Appearance: `[ui] density`.
    pub density: Option<DensityChoice>,
    /// Appearance: `[ui] renderer`.
    pub renderer: Option<RendererChoice>,
    /// Appearance: log filter.
    pub log_filter: Option<LogFilter>,
    /// Appearance: stored `console_drawer_collapsed_default`.
    pub console_collapsed_default: Option<bool>,
    /// Appearance: recent-files limit.
    pub recent_files_limit: Option<u32>,
    /// Accessibility: high contrast.
    pub contrast: Option<ContrastChoice>,
    /// Accessibility: reduced motion.
    pub motion: Option<MotionChoice>,
    /// Accessibility: `[ui] controller_mode`.
    pub controller: Option<ControllerChoice>,
    /// Prefix deps: binary path (trimmed).
    pub protontricks_path: Option<String>,
    /// Prefix deps: auto-install on first launch.
    pub auto_install_prefix_deps: Option<bool>,
    /// Profiles: directory override (trimmed).
    pub profiles_directory: Option<String>,
    /// Profiles: config-history cap.
    pub config_history_max: Option<u32>,
}

impl SettingsPatch {
    /// Whether the patch changes nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// One user edit. Each variant names the field it changes; the reducer
/// updates the draft, validates, and emits the section save.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsEdit {
    /// General: auto-load toggle.
    AutoLoad(bool),
    /// General: default Proton path text.
    DefaultProtonPath(String),
    /// General: default launch method.
    DefaultLaunchMethod(String),
    /// General: bundled preset id text.
    DefaultBundledPreset(String),
    /// General: trainer loading mode.
    DefaultTrainerMode(String),
    /// Runner: runner preference.
    Runner(RunnerChoice),
    /// Runner: umu lookup toggle.
    UmuLookup(bool),
    /// Proton defaults: provider text.
    ProtonProvider(String),
    /// Proton defaults: install root text.
    ProtonInstallRoot(String),
    /// Proton defaults: include prereleases toggle.
    ProtonPrereleases(bool),
    /// Proton defaults: auto-suggest toggle.
    ProtonAutoSuggest(bool),
    /// Proton defaults: binary path text.
    ProtonBinaryPath(String),
    /// Appearance: UI scale text.
    UiScale(String),
    /// Appearance: density.
    Density(DensityChoice),
    /// Appearance: renderer.
    Renderer(RendererChoice),
    /// Appearance: log filter.
    LogFilter(LogFilter),
    /// Appearance: start with drawer expanded toggle.
    ConsoleExpanded(bool),
    /// Appearance: recent-files limit text.
    RecentLimit(String),
    /// Accessibility: high contrast.
    Contrast(ContrastChoice),
    /// Accessibility: motion.
    Motion(MotionChoice),
    /// Accessibility: controller mode.
    Controller(ControllerChoice),
    /// Prefix deps: binary path text.
    ProtontricksPath(String),
    /// Prefix deps: auto-install toggle.
    AutoInstallDeps(bool),
    /// Profiles: directory text.
    ProfilesDirectory(String),
    /// Profiles: config-history cap text.
    ConfigHistory(String),
    /// SteamGridDB: key text being typed.
    SteamKey(Secret),
}

impl SettingsEdit {
    /// Section that owns this edit.
    pub fn section(&self) -> SettingsSection {
        match self {
            Self::AutoLoad(_)
            | Self::DefaultProtonPath(_)
            | Self::DefaultLaunchMethod(_)
            | Self::DefaultBundledPreset(_)
            | Self::DefaultTrainerMode(_) => SettingsSection::General,
            Self::Runner(_) => SettingsSection::Runner,
            Self::UmuLookup(_) => SettingsSection::Advanced,
            Self::ProtonProvider(_)
            | Self::ProtonInstallRoot(_)
            | Self::ProtonPrereleases(_)
            | Self::ProtonAutoSuggest(_)
            | Self::ProtonBinaryPath(_) => SettingsSection::ProtonDefaults,
            Self::UiScale(_)
            | Self::Density(_)
            | Self::Renderer(_)
            | Self::LogFilter(_)
            | Self::ConsoleExpanded(_)
            | Self::RecentLimit(_) => SettingsSection::Appearance,
            Self::Contrast(_) | Self::Motion(_) | Self::Controller(_) => {
                SettingsSection::Accessibility
            }
            Self::ProtontricksPath(_) | Self::AutoInstallDeps(_) => SettingsSection::PrefixDeps,
            Self::ProfilesDirectory(_) | Self::ConfigHistory(_) => SettingsSection::Profiles,
            Self::SteamKey(_) => SettingsSection::SteamGridDb,
        }
    }
}

/// Save lifecycle of one section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SectionSave {
    /// No save attempted, or the section is pristine.
    #[default]
    Idle,
    /// A save is in flight (bridge debounce + write).
    Saving,
    /// The last save landed.
    Saved,
    /// The last save failed; the message is sanitized, retry re-sends.
    Failed(String),
}

/// Identifies one section save so a late result cannot overwrite a newer
/// edit. Increases monotonically per [`SettingsPageModel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SaveId(pub u64);

/// User actions and service results of the Settings page.
#[derive(Debug, Clone, PartialEq)]
pub enum PageIntent {
    /// Settings loaded; resets drafts, baselines and save states.
    Loaded(SettingsSnapshot),
    /// Loading failed; keeps defaults in memory and shows the error.
    /// The broken file is never overwritten until the user edits.
    LoadFailed(ServiceError),
    /// Section selected in the list (shell records it in history).
    SelectSection(SettingsSection),
    /// History restored a section (back/forward): no new history entry.
    RestoreSection(SettingsSection),
    /// One field edited.
    Edit(SettingsEdit),
    /// Save the SteamGridDB key (dedicated command only).
    SaveSteamKey,
    /// Clear the stored SteamGridDB key.
    ClearSteamKey,
    /// Result of [`PageEffect::SaveSteamKey`]: whether a key is now
    /// stored, and the value that was submitted (empty for a clear) so
    /// a newer typed replacement is never erased by a late success.
    SteamKeyFinished(Result<bool, ServiceError>, Secret),
    /// Clear the recent-files lists.
    ClearRecentFiles,
    /// Classic's Refresh button: reload the recent files and the live
    /// lists. Drafts and baselines are untouched.
    Refresh,
    /// Result of [`PageEffect::LoadRecentFiles`].
    RecentRefreshed(Result<RecentFiles, ServiceError>),
    /// Fetch the live lists (mount).
    LoadLive,
    /// Result of [`PageEffect::LoadLiveData`] request `seq`
    /// (runtime-only lists).
    LiveDataLoaded {
        /// Request sequence number from the effect.
        seq: u64,
        /// The lists.
        data: LiveData,
    },
    /// Result of [`PageEffect::ClearRecentFiles`].
    RecentCleared(Result<(), ServiceError>),
    /// Reset layout preferences (layout keys only).
    ResetLayout,
    /// Result of [`PageEffect::ResetLayout`].
    LayoutReset(Result<(), ServiceError>),
    /// Result of a [`PageEffect::SaveSection`].
    SaveFinished {
        /// Section the save belonged to.
        section: SettingsSection,
        /// Id from the effect.
        id: SaveId,
        /// Service result; on success the bridge returns the reloaded
        /// snapshot so resolved paths and restart flags stay truthful.
        result: Result<SettingsSnapshot, ServiceError>,
    },
    /// Retry the selected section's failed save.
    RetrySave(SettingsSection),
    /// Browse for the profiles directory (portal picker).
    BrowseProfilesDirectory,
    /// Browse for the winetricks/protontricks binary (portal picker).
    BrowseProtontricksBinary,
    /// A picker answered with a path for the profiles directory.
    ProfilesDirectoryPicked(String),
    /// A picker answered with a path for the protontricks binary.
    ProtontricksPicked(String),
    /// Open the SteamGridDB key page (allow-listed OpenURI).
    OpenSteamGridDbPage,
    /// Restart now to apply the renderer / profiles directory.
    RestartApp,
}

/// Service calls the Settings page requests. Effects are plain data;
/// the bridge runs them off the UI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum PageEffect {
    /// Load the settings snapshot (mount and post-save reload).
    Load,
    /// Save one section's partial patch; report back with
    /// [`PageIntent::SaveFinished`] and the reloaded snapshot.
    SaveSection {
        /// Section being saved.
        section: SettingsSection,
        /// Save attempt id to echo back.
        id: SaveId,
        /// Changed fields only (boxed: the patch dwarfs the other
        /// variants).
        patch: Box<SettingsPatch>,
    },
    /// Save (`Some`) or clear (`None`) the SteamGridDB key through the
    /// dedicated service call. `Debug` stays redacted via [`Secret`].
    SaveSteamKey {
        /// Key to store (trimmed by the service); `None` clears.
        key: Option<Secret>,
    },
    /// Clear every recent-files list.
    ClearRecentFiles,
    /// Reload only the recent-files lists; answer with
    /// [`PageIntent::RecentRefreshed`].
    LoadRecentFiles,
    /// Fetch the runtime-only lists: Proton providers, install roots and
    /// winetricks/protontricks detection; answer with
    /// [`PageIntent::LiveDataLoaded`] carrying `seq`.
    LoadLiveData {
        /// Request sequence number to echo back.
        seq: u64,
    },
    /// Clear only the `[ui]` layout keys (widths, sidebar, palette,
    /// panes); every other key is preserved.
    ResetLayout,
    /// Show the portal directory picker for the profiles directory.
    PickProfilesDirectory,
    /// Show the portal file picker for the protontricks binary.
    PickProtontricksBinary,
    /// Open `https://www.steamgriddb.com/` through the OpenURI adapter.
    OpenKeyPage,
    /// Restart the app so the renderer / profiles directory applies.
    Restart,
}
