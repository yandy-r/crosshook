//! Persistent store construction and the service bundle built on top.
//!
//! Construction order is fixed by the Phase-B contract: the settings store
//! first ([`init_settings`]) so logging can start before the remaining stores,
//! then [`init_remaining`] for profiles, recent files, community taps and the
//! metadata store. Metadata failure is degraded, never fatal: the store falls
//! back to [`MetadataStore::disabled`] and the sanitized reason is returned
//! for the startup report.
//!
//! [`StoreRoots::Explicit`] is honored by every constructor (no XDG
//! fallback), so tests and portable runs never touch real user directories.

use std::sync::Arc;
use std::time::SystemTime;

use crosshook_core::community::CommunityTapStore;
use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::ProfileStore;
use crosshook_core::runtime_files::{
    self, open_private_dir, CandidateRoot, LogDirCandidate, PrivateDir, RetentionPolicy,
    RuntimeDirError,
};
use crosshook_core::settings::{AppSettingsData, RecentFilesStore, SettingsStore};

use super::options::StoreRoots;
use super::{BootstrapError, StoreKind};
use crate::events::EventBus;
use crate::jobs::{JobRegistry, LogDir};
use crate::services::{
    BackgroundGrantHolder, CatalogService, CollectionsService, CommunityService,
    DiagnosticsService, DiscoveryService, HealthService, HostToolsService, InstallService,
    LaunchService, LauncherExportService, LutrisService, ModsService, OfflineService,
    OnboardingService, PrefixDepsService, ProfileWriter, ProtonDbService, ProtonMigrationService,
    ProtonUpService, RecentFilesService, RunExecutableService, SettingsService,
    SteamLibraryService, SteamService, StorageService, UmuService, UpdateService, VersionService,
};

/// The persistent stores the application owns. Clones are cheap; clones of
/// each store share its on-disk location and I/O locking.
#[derive(Clone)]
pub struct Stores {
    /// User preferences (`settings.toml`).
    pub settings: SettingsStore,
    /// Game profiles.
    pub profiles: ProfileStore,
    /// Recently used files (`recent.toml`).
    pub recent_files: RecentFilesStore,
    /// Community tap subscriptions.
    pub community_taps: CommunityTapStore,
    /// SQLite metadata, health and history database.
    pub metadata: MetadataStore,
}

/// Toolkit-independent services built over [`Stores`]. Clones are cheap.
#[derive(Clone)]
pub struct Services {
    /// Optimization, command-argument and MangoHud preset catalogs.
    pub catalog: CatalogService,
    /// Typed settings reads and saves.
    pub settings: SettingsService,
    /// Recent-files lists.
    pub recent_files: RecentFilesService,
    /// Diagnostic bundle export.
    pub diagnostics: DiagnosticsService,
    /// Profile health summaries and cached snapshots.
    pub health: HealthService,
    /// Readiness checks, cached host snapshot, capabilities and nag dismissals.
    pub onboarding: OnboardingService,
    /// Host-tool details and platform queries.
    pub host_tools: HostToolsService,
    /// Offline readiness, trainer hash verification and trainer type catalog.
    pub offline: OfflineService,
    /// Profile mutation, revision and rollback pipeline.
    pub profiles: ProfileWriter,
    /// Background-protection portal grant holder.
    pub background: Arc<BackgroundGrantHolder>,
    /// Launch pipeline: validation, spawn, log streaming and session finalization.
    pub launch: LaunchService,
    /// Prefix storage scan job, hardened cleanup and history.
    pub storage: StorageService,
    /// Per-profile mod registry, detection and coexistence analysis.
    pub mods: ModsService,
    /// Collections, their defaults and TOML export/import preview.
    pub collections: CollectionsService,
    /// External launcher export, preview, list, rename and delete.
    pub launcher_export: LauncherExportService,
    /// Version snapshots and correlation.
    pub version: VersionService,
    /// Steam client path, Proton installs, auto-populate and game metadata/art.
    pub steam: SteamService,
    /// Community tap subscriptions, authorized imports and supervised sync.
    pub community: CommunityService,
    /// Lutris library preview and supervised import batches (take-once results).
    pub lutris: LutrisService,
    /// Steam library scan and bulk profile import.
    pub steam_library: SteamLibraryService,
    /// Trainer discovery catalog, external search and source management.
    pub discovery: DiscoveryService,
    /// ProtonDB lookup, suggestions and dismissals.
    pub protondb: ProtonDbService,
    /// Proton install catalog, supervised installs, uninstall and root discovery.
    pub protonup: ProtonUpService,
    /// Proton version migration scan and profile apply.
    pub proton_migration: ProtonMigrationService,
    /// umu database refresh, coverage lookup and game-id cache clearing.
    pub umu: UmuService,
    /// Game installer runs: default prefix, validation and supervised install.
    pub install: InstallService,
    /// Game update runs: validation, supervised update and owner cancel.
    pub update: UpdateService,
    /// Ad-hoc executable runs: validation, supervised run, cancel and stop.
    pub run_executable: RunExecutableService,
    /// Prefix dependency installs, Windows-version repair and journal recovery.
    pub prefix_deps: PrefixDepsService,
}

impl Services {
    /// Builds the service bundle over `stores`; `events` is the app bus that
    /// services publish change notifications on, and `jobs` is the app job
    /// registry (cancelled on app shutdown) that supervises storage scan,
    /// health batch, readiness, Lutris import batches and the prefix-keyed
    /// process jobs (install, update, run-executable, prefix deps). `log_dir`
    /// is the private launch log directory ([`open_log_dir`]) that the
    /// launch, install, update, run-executable and prefix-deps services create
    /// their logs in.
    pub fn new(stores: &Stores, events: EventBus, jobs: JobRegistry, log_dir: LogDir) -> Self {
        let background = Arc::new(BackgroundGrantHolder::new());
        let steam = SteamService::new(stores.metadata.clone(), stores.settings.clone());
        let writer = ProfileWriter::new(
            stores.profiles.clone(),
            stores.metadata.clone(),
            stores.settings.clone(),
            events.clone(),
        );
        Self {
            catalog: CatalogService,
            settings: SettingsService::new(
                stores.settings.clone(),
                stores.profiles.base_path.clone(),
            ),
            recent_files: RecentFilesService::new(
                stores.settings.clone(),
                stores.recent_files.clone(),
            ),
            diagnostics: DiagnosticsService::new(
                stores.profiles.clone(),
                stores.settings.clone(),
                stores.recent_files.clone(),
                stores.metadata.clone(),
            ),
            health: HealthService::new(
                stores.profiles.clone(),
                stores.metadata.clone(),
                jobs.clone(),
            ),
            onboarding: OnboardingService::new(
                stores.settings.clone(),
                stores.metadata.clone(),
                jobs.clone(),
            ),
            host_tools: HostToolsService::new(jobs.clone()),
            offline: OfflineService::new(stores.profiles.clone(), stores.metadata.clone()),
            profiles: writer.clone(),
            protonup: ProtonUpService::new(
                stores.metadata.clone(),
                stores.settings.clone(),
                steam.clone(),
                jobs.clone(),
            ),
            proton_migration: ProtonMigrationService::new(
                stores.profiles.clone(),
                writer.clone(),
                steam.clone(),
            ),
            umu: UmuService::new(stores.metadata.clone(), stores.settings.clone()),
            community: CommunityService::new(
                stores.settings.clone(),
                stores.community_taps.clone(),
                stores.profiles.clone(),
                stores.metadata.clone(),
                writer.clone(),
                jobs.clone(),
            ),
            lutris: LutrisService::new(stores.profiles.clone(), writer.clone(), jobs.clone()),
            steam_library: SteamLibraryService::new(stores.profiles.clone(), writer),
            discovery: DiscoveryService::new(
                stores.settings.clone(),
                stores.metadata.clone(),
                stores.community_taps.clone(),
            ),
            protondb: ProtonDbService::new(stores.metadata.clone(), stores.profiles.clone()),
            launch: LaunchService::new(
                stores.profiles.clone(),
                stores.settings.clone(),
                stores.metadata.clone(),
                events,
                Some(background.clone()),
                log_dir.clone(),
            ),
            storage: StorageService::new(
                stores.profiles.clone(),
                stores.metadata.clone(),
                jobs.clone(),
            ),
            mods: ModsService::new(
                stores.profiles.clone(),
                stores.metadata.clone(),
                jobs.clone(),
            ),
            collections: CollectionsService::new(stores.metadata.clone(), stores.profiles.clone()),
            launcher_export: LauncherExportService::new(
                stores.profiles.clone(),
                stores.settings.clone(),
                stores.metadata.clone(),
            ),
            version: VersionService::new(stores.profiles.clone(), stores.metadata.clone()),
            install: InstallService::new(jobs.clone(), log_dir.clone()),
            update: UpdateService::new(jobs.clone(), log_dir.clone()),
            run_executable: RunExecutableService::new(jobs.clone(), log_dir.clone()),
            prefix_deps: PrefixDepsService::new(
                stores.settings.clone(),
                stores.profiles.clone(),
                stores.metadata.clone(),
                jobs,
                log_dir,
            ),
            steam,
            background,
        }
    }
}

/// Opens the private launch log directory and prunes stale logs from it.
///
/// Runs after `pre_runtime` (the XDG override and Flatpak gate have settled the
/// environment the resolver reads). [`StoreRoots::Xdg`] resolves the runtime
/// directory (state directory fallback) through
/// [`runtime_files::launch_log_dir`]; [`StoreRoots::Explicit`] keeps
/// everything under its `data_dir` (`<data_dir>/logs`), so isolated runs never
/// touch real user directories. Blocking filesystem work: the caller is the
/// synchronous bootstrap, before any job runs.
///
/// An unusable directory is not fatal: it is logged (reason only, no path in
/// the error) and held as unusable, so only job starts that need a log fail.
/// Pruning is best-effort and never fails the open. The same resolution
/// re-resolves the directory when it is deleted while the app runs (see
/// [`LogDir::create_log_file`]).
pub(crate) fn open_log_dir(roots: &StoreRoots) -> LogDir {
    let reopen: Box<dyn Fn() -> Result<PrivateDir, RuntimeDirError> + Send + Sync> = match roots {
        StoreRoots::Xdg => Box::new(runtime_files::launch_log_dir),
        StoreRoots::Explicit { data_dir, .. } => {
            let candidate = LogDirCandidate {
                root: data_dir.clone(),
                relative: vec![runtime_files::LOG_SUBDIR],
                kind: CandidateRoot::State,
            };
            Box::new(move || open_private_dir(&candidate))
        }
    };
    let opened = reopen();
    match &opened {
        Ok(dir) => {
            runtime_files::prune_stale(dir, &RetentionPolicy::default(), SystemTime::now());
        }
        Err(error) => {
            tracing::warn!(reason = %error, "no private launch log directory; log-writing jobs will fail to start");
        }
    }
    LogDir::new(opened, reopen)
}

/// Initializes the settings store. Fatal on failure (the caller converts the
/// error into a user-facing dialog); created first so logging can start
/// before the remaining stores are built.
///
/// An unusable config *root* is fatal ([`BootstrapError::StoreInit`]); an
/// unreadable settings *file* inside a usable root is not — that degrades to
/// default settings with `settings_unreadable` in the report.
pub(crate) fn init_settings(roots: &StoreRoots) -> Result<SettingsStore, BootstrapError> {
    let store = match roots {
        StoreRoots::Xdg => {
            SettingsStore::try_new().map_err(|detail| store_init(StoreKind::Settings, detail))?
        }
        StoreRoots::Explicit { config_dir, .. } => {
            SettingsStore::with_base_path(config_dir.clone())
        }
    };
    // Validate and create the root now so a file-as-root (or otherwise
    // unusable) config directory fails here instead of surfacing as a later
    // load/save error.
    ensure_directory_root(&store.base_path, StoreKind::Settings)?;
    Ok(store)
}

/// Initializes the remaining stores after settings and logging are up.
///
/// Returns the store bundle plus the sanitized metadata-unavailable detail
/// (`None` when the metadata store opened successfully). Profiles, recent
/// files and community taps are fatal on failure; metadata degrades to
/// [`MetadataStore::disabled`] instead.
pub(crate) fn init_remaining(
    roots: &StoreRoots,
    settings: &SettingsStore,
    settings_data: &AppSettingsData,
) -> Result<(Stores, Option<String>), BootstrapError> {
    // Same constructor for both roots so a settings-configured profiles
    // directory is honored; the fallback root is `<config>/profiles`.
    let profiles = ProfileStore::try_new_with_settings_data(settings_data, &settings.base_path)
        .map_err(|detail| store_init(StoreKind::Profiles, detail))?;

    let recent_files = match roots {
        StoreRoots::Xdg => RecentFilesStore::try_new()
            .map_err(|detail| store_init(StoreKind::RecentFiles, detail))?,
        StoreRoots::Explicit { data_dir, .. } => {
            let store = RecentFilesStore::with_path(data_dir.join("recent.toml"));
            // Fatal parity with profiles: an unusable data root must fail here,
            // not on the first user write.
            ensure_directory_root(data_dir, StoreKind::RecentFiles)?;
            store
        }
    };

    let community_taps = match roots {
        StoreRoots::Xdg => CommunityTapStore::try_new()
            .map_err(|detail| store_init(StoreKind::CommunityTaps, detail))?,
        StoreRoots::Explicit { data_dir, .. } => {
            ensure_directory_root(data_dir, StoreKind::CommunityTaps)?;
            CommunityTapStore::with_base_path(data_dir.join("community").join("taps"))
        }
    };

    let (metadata, metadata_error) = match roots {
        StoreRoots::Xdg => match MetadataStore::try_new() {
            Ok(store) => (store, None),
            Err(error) => {
                tracing::warn!(%error, "metadata store unavailable — SQLite features disabled");
                (
                    MetadataStore::disabled(),
                    Some(crate::presenter::sanitize_message(&error)),
                )
            }
        },
        StoreRoots::Explicit { data_dir, .. } => {
            let path = data_dir.join("metadata.db");
            match MetadataStore::with_path(&path) {
                Ok(store) => (store, None),
                Err(error) => {
                    tracing::warn!(%error, "metadata store unavailable — SQLite features disabled");
                    (
                        MetadataStore::disabled(),
                        Some(crate::presenter::sanitize_message(&error.to_string())),
                    )
                }
            }
        }
    };

    Ok((
        Stores {
            settings: settings.clone(),
            profiles,
            recent_files,
            community_taps,
            metadata,
        },
        metadata_error,
    ))
}

/// Fatal validation that `dir` is (or can become) an accessible directory.
/// The message names the failing root by store kind (`settings` →
/// configuration directory, everything else → data directory). An existing
/// directory is probed with `read_dir` so an inaccessible root (e.g. the
/// manual `chmod 000` scenario) fails here instead of on first write.
fn ensure_directory_root(dir: &std::path::Path, store: StoreKind) -> Result<(), BootstrapError> {
    let label = match store {
        StoreKind::Settings => "configuration directory",
        _ => "data directory",
    };
    if dir.is_dir() {
        return std::fs::read_dir(dir).map(|_| ()).map_err(|error| {
            store_init(
                store,
                format!("{label} {} is not accessible: {error}", dir.display()),
            )
        });
    }
    if dir.exists() {
        return Err(store_init(
            store,
            format!("{label} {} is not a directory", dir.display()),
        ));
    }
    std::fs::create_dir_all(dir)
        .map_err(|error| store_init(store, format!("{label} {}: {error}", dir.display())))
}

fn store_init(store: StoreKind, detail: String) -> BootstrapError {
    BootstrapError::StoreInit { store, detail }
}

#[cfg(test)]
mod tests;
