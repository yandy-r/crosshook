//! The Proton Manager page (M3-05): provider picker, install roots, the
//! available catalog, the installed tools, and supervised installs with
//! owner-scoped cancel.
//!
//! Parity oracle: Classic `ProtonManagerPanel.tsx` and `useProtonManager.ts`.
//!
//! The view-model never sees a download URL or a checksum: an install names a
//! catalog row by [`VersionKey`] and the bridge passes that row's own catalog
//! entry to the service, which still verifies it against the server catalog.
//! The install root is always one of the backend-resolved [`InstallRoot`]s.
//!
//! Everything here is runtime-only (selection, progress, banners); the
//! catalog cache lives in the backend's `proton_release_catalog` table and the
//! defaults come from `settings.toml` (`protonup_default_provider`,
//! `protonup_default_install_root`).

pub mod migration;
#[cfg(test)]
mod migration_tests;
mod reduce;
mod select;
#[cfg(test)]
mod tests;
mod uninstall;
#[cfg(test)]
mod uninstall_tests;

pub use reduce::{NO_WRITABLE_ROOT, OFFLINE_INSTALLS, STREAM_LOST};
pub use select::{classify_install_provider, normalize_install_to_tag, InstalledRow};
pub use uninstall::{PendingUninstall, UninstallPlan, UninstallStage};

use crate::ServiceError;

/// A catalog row's identity: provider id and release tag.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VersionKey {
    /// Provider id (`ge-proton`, `proton-cachyos`, …).
    pub provider: String,
    /// Release tag.
    pub version: String,
}

impl VersionKey {
    /// A key for `provider` and `version`.
    pub fn new(provider: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            version: version.into(),
        }
    }
}

/// How a provider's archives are verified (Classic's checksum badge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumKind {
    /// A `.sha512sum` sidecar.
    Sha512Sidecar,
    /// A `sha256` manifest.
    Sha256Manifest,
    /// No checksum is published.
    None,
}

impl ChecksumKind {
    /// The badge text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Sha512Sidecar => "SHA-512",
            Self::Sha256Manifest => "SHA-256",
            Self::None => "no checksum",
        }
    }
}

/// One registered release provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderInfo {
    /// Stable id.
    pub id: String,
    /// Display name.
    pub display_name: String,
    /// Whether its releases can be installed (false: catalog-only).
    pub supports_install: bool,
    /// Checksum scheme.
    pub checksum: ChecksumKind,
}

/// Which Steam an install root belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootKind {
    /// The host's Steam.
    NativeSteam,
    /// Steam from Flathub.
    FlatpakSteam,
}

impl RootKind {
    /// The badge text.
    pub fn label(self) -> &'static str {
        match self {
            Self::NativeSteam => "Native Steam",
            Self::FlatpakSteam => "Flatpak Steam",
        }
    }
}

/// A backend-resolved install root (`compatibilitytools.d`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRoot {
    /// Which Steam it belongs to.
    pub kind: RootKind,
    /// The path the backend returned; sent back unchanged as the install
    /// target (the service accepts only its own roots).
    pub path: String,
    /// The path for display (home shown as `~`).
    pub display: String,
    /// Whether installs can write there.
    pub writable: bool,
}

/// One catalog release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogVersion {
    /// Identity.
    pub key: VersionKey,
    /// ISO-8601 release time, when known.
    pub published_at: Option<String>,
    /// Archive size in bytes, when known.
    pub asset_size: Option<u64>,
}

/// One provider's catalog answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CatalogPage {
    /// The releases.
    pub versions: Vec<CatalogVersion>,
    /// The cache may be out of date.
    pub stale: bool,
    /// The live fetch failed or was not allowed; this is cached data.
    pub offline: bool,
}

/// An installed compatibility tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledTool {
    /// Directory name.
    pub name: String,
    /// The tool directory as discovered by the backend; sent back unchanged to plan or
    /// remove it.
    pub path: String,
    /// The path for display (home shown as `~`).
    pub display: String,
    /// Whether it is a Valve build (`steamapps/common/Proton …`).
    pub is_official: bool,
}

/// The phase of an install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPhase {
    /// Looking up the release.
    Resolving,
    /// Downloading the archive.
    Downloading,
    /// Checking the checksum.
    Verifying,
    /// Unpacking.
    Extracting,
    /// Moving into place.
    Finalizing,
    /// Installed.
    Done,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

impl InstallPhase {
    /// Whether the install has ended.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// One progress snapshot (the latest one wins).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallProgress {
    /// Phase.
    pub phase: InstallPhase,
    /// Bytes downloaded so far.
    pub bytes_done: u64,
    /// Archive size, when known.
    pub bytes_total: Option<u64>,
    /// Fixed, path-free status text from the service.
    pub message: Option<String>,
}

impl InstallProgress {
    /// Percent downloaded, when the size is known.
    pub fn percent(&self) -> Option<u8> {
        let total = self.bytes_total.filter(|total| *total > 0)?;
        let percent = self.bytes_done.min(total).saturating_mul(100) / total;
        u8::try_from(percent).ok()
    }

    /// The phase line Classic's `InstallProgressBar` shows.
    pub fn phase_label(&self) -> String {
        match self.phase {
            InstallPhase::Resolving => "Resolving…".into(),
            InstallPhase::Downloading => match self.percent() {
                Some(percent) => format!("Downloading {percent}%"),
                None => "Downloading…".into(),
            },
            InstallPhase::Verifying => "Verifying…".into(),
            InstallPhase::Extracting => "Extracting…".into(),
            InstallPhase::Finalizing => "Finalizing…".into(),
            InstallPhase::Done => "Completed".into(),
            InstallPhase::Failed => "Failed".into(),
            InstallPhase::Cancelled => "Cancelled".into(),
        }
    }
}

/// An install this page started (its progress card).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveInstall {
    /// The job id (`op_id`); the cancel and subscription identity.
    pub op_id: String,
    /// The catalog row being installed.
    pub key: VersionKey,
    /// The latest snapshot; `None` until the first arrives.
    pub progress: Option<InstallProgress>,
    /// A cancel was sent and has not been answered yet.
    pub cancel_pending: bool,
}

impl ActiveInstall {
    /// The phase, `Resolving` until the first snapshot.
    pub fn phase(&self) -> InstallPhase {
        self.progress
            .as_ref()
            .map_or(InstallPhase::Resolving, |progress| progress.phase)
    }
}

/// Where the first load stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoadState {
    /// Providers and roots are loading.
    #[default]
    Loading,
    /// Loaded (individual errors are banners).
    Loaded,
}

/// User and service input.
#[derive(Debug, Clone, PartialEq)]
pub enum ProtonManagerIntent {
    /// The page opened: load everything.
    Mount,
    /// Reload providers, roots, installs and the catalog (Retry).
    Reload,
    /// The stored defaults (`protonup_default_provider`,
    /// `protonup_default_install_root`; empty means none).
    DefaultsLoaded {
        /// Default provider id.
        provider: String,
        /// Default install root path.
        root: String,
    },
    /// The provider list.
    ProvidersLoaded(Vec<ProviderInfo>),
    /// The install roots.
    RootsLoaded(Result<Vec<InstallRoot>, ServiceError>),
    /// The installed tools.
    InstallsLoaded(Result<Vec<InstalledTool>, ServiceError>),
    /// Catalog pages for the providers a `LoadCatalog` named, in order.
    CatalogLoaded {
        /// The `LoadCatalog` generation this answers.
        generation: u64,
        /// One page (or error) per provider.
        pages: Vec<(String, Result<CatalogPage, ServiceError>)>,
    },
    /// Pick a provider (`None` = All).
    SelectProvider(Option<String>),
    /// Pick an install root by path.
    SelectRoot(String),
    /// Refresh the catalog from the network.
    RefreshCatalog,
    /// Install a catalog row.
    Install(VersionKey),
    /// The install started (`op_id`) or was refused.
    InstallStarted {
        /// The row.
        key: VersionKey,
        /// The job id, or why nothing started.
        result: Result<String, ServiceError>,
    },
    /// A progress snapshot of `op_id`.
    Progress {
        /// The job id.
        op_id: String,
        /// The snapshot.
        progress: InstallProgress,
    },
    /// The progress stream of `op_id` ended.
    ProgressEnded(String),
    /// Ask to cancel `op_id`.
    Cancel(String),
    /// The cancel answer.
    CancelAnswered {
        /// The job id.
        op_id: String,
        /// `NotFound` means there was nothing (left) to cancel.
        result: Result<(), ServiceError>,
    },
    /// Remove a finished progress card.
    Dismiss(String),
    /// Uninstall the installed tool at this path (asks for its plan first).
    Uninstall(String),
    /// The removal plan of the tool at `path`.
    UninstallPlanned {
        /// The tool path.
        path: String,
        /// The plan, or why removal is refused (path-free text).
        result: Result<UninstallPlan, ServiceError>,
    },
    /// The user answered the plan's confirm dialog.
    UninstallAnswered {
        /// The tool path.
        path: String,
        /// Only an explicit Confirm removes anything.
        confirmed: bool,
    },
    /// A migration-review input.
    Migration(migration::MigrationIntent),
    /// The removal finished.
    Uninstalled {
        /// The tool path.
        path: String,
        /// Done, or why not (path-free text).
        result: Result<(), ServiceError>,
    },
}

/// Service calls, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtonManagerEffect {
    /// Read the Proton Manager defaults from settings.
    LoadDefaults,
    /// List the providers.
    LoadProviders,
    /// Resolve the install roots.
    LoadRoots,
    /// List the installed tools.
    LoadInstalls,
    /// Fetch the catalog of each provider in `providers`.
    LoadCatalog {
        /// Provider ids, in order.
        providers: Vec<String>,
        /// Bypass the cache.
        force_refresh: bool,
        /// Echoed in `CatalogLoaded`; older answers are ignored.
        generation: u64,
    },
    /// Start a supervised install of catalog row `key` into `root`.
    StartInstall {
        /// The row.
        key: VersionKey,
        /// A path from `RootsLoaded`, unchanged.
        root: String,
    },
    /// Cancel `op_id` (owner-scoped in the service).
    CancelInstall {
        /// The job id.
        op_id: String,
    },
    /// A migration-review service call.
    Migration(migration::MigrationEffect),
    /// Plan removing the tool at `path` (nothing is touched).
    PlanUninstall {
        /// A path from `InstallsLoaded`, unchanged.
        path: String,
    },
    /// Remove the tool at `path` (sent only after an explicit confirm).
    Uninstall {
        /// A path from `InstallsLoaded`, unchanged.
        path: String,
    },
}

/// A banner above the lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    /// Install could not start; the text is the service's path-free message.
    InstallFailed(String),
    /// Installs are refused because CrossHook is offline.
    InstallOffline(String),
    /// Cancel was refused for another reason than "nothing to cancel".
    CancelFailed(String),
    /// Cancel found nothing to cancel (unknown, foreign or finished).
    NothingToCancel,
    /// The install roots or the installed tools could not be read.
    LoadFailed(String),
    /// Uninstall was refused or failed; the service's path-free text.
    UninstallFailed(String),
    /// A tool was removed; Steam apps that still referenced it are listed.
    Uninstalled {
        /// The tool's directory name.
        name: String,
        /// Steam app ids whose mapping used it.
        conflicting: Vec<String>,
    },
}

/// The page's state.
#[derive(Debug, Clone, Default)]
pub struct ProtonManagerViewModel {
    load: LoadState,
    providers: Vec<ProviderInfo>,
    /// Whether the first provider list has arrived (defaults apply once).
    providers_seen: bool,
    roots: Vec<InstallRoot>,
    installs: Vec<InstalledTool>,
    default_provider: Option<String>,
    default_root: Option<String>,
    /// The user picked a provider; the stored default no longer applies.
    provider_picked: bool,
    /// `None` = All.
    selected_provider: Option<String>,
    selected_root: Option<String>,
    catalog: Vec<CatalogVersion>,
    stale: bool,
    offline: bool,
    catalog_loading: bool,
    catalog_generation: u64,
    /// Rows whose `StartInstall` has not been answered.
    starting: Vec<VersionKey>,
    active: Vec<ActiveInstall>,
    banners: Vec<Banner>,
    uninstall: Option<PendingUninstall>,
    uninstall_seq: u64,
    migration: migration::MigrationReview,
}

impl ProtonManagerViewModel {
    /// Where the first load stands.
    pub fn load_state(&self) -> LoadState {
        self.load
    }

    /// The providers, in registry order.
    pub fn providers(&self) -> &[ProviderInfo] {
        &self.providers
    }

    /// The selected provider (`None` = All).
    pub fn selected_provider(&self) -> Option<&str> {
        self.selected_provider.as_deref()
    }

    /// The install roots, in backend order.
    pub fn roots(&self) -> &[InstallRoot] {
        &self.roots
    }

    /// The installed tools, unfiltered.
    pub fn installs(&self) -> &[InstalledTool] {
        &self.installs
    }

    /// Whether a catalog request is in flight.
    pub fn catalog_loading(&self) -> bool {
        self.catalog_loading
    }

    /// The cached catalog may be out of date.
    pub fn catalog_stale(&self) -> bool {
        self.stale
    }

    /// The catalog is cached data because CrossHook is offline.
    pub fn offline(&self) -> bool {
        self.offline
    }

    /// The progress cards, oldest first.
    pub fn active_installs(&self) -> &[ActiveInstall] {
        &self.active
    }

    /// The migration review.
    pub fn migration(&self) -> &migration::MigrationReview {
        &self.migration
    }

    /// The banners, oldest first.
    pub fn banners(&self) -> &[Banner] {
        &self.banners
    }

    /// Job ids whose progress the page must be subscribed to: every card that
    /// has not ended.
    pub fn live_ops(&self) -> impl Iterator<Item = &str> {
        self.active
            .iter()
            .filter(|install| !install.phase().is_terminal())
            .map(|install| install.op_id.as_str())
    }
}
