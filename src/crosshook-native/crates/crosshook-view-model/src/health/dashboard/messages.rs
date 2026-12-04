//! The dashboard's intents (user actions and service results) and effects (service
//! calls for the bridge).

use super::super::model::{CachedSnapshot, Report, StartupHealth, StartupVersionScan, Summary};
use super::super::offline::{HashCheck, OfflineReport, TrainerCatalog};
use super::super::table::{SortField, StatusFilter};
use crate::ServiceError;

/// A user action or a service result.
#[derive(Clone, Debug, PartialEq)]
pub enum HealthIntent {
    /// The page mounted (or must refetch everything, after a bus lag).
    Mount,
    /// The cached snapshots arrived. A failure means the metadata store is unavailable.
    CachedLoaded(Result<Vec<CachedSnapshot>, ServiceError>),
    /// The startup report's health batch was read.
    StartupLoaded(Result<StartupHealth, ServiceError>),
    /// The startup health batch finished: read the startup report again.
    StartupFinished,
    /// Re-check all profiles.
    RecheckAll,
    /// Re-check one profile.
    Recheck(String),
    /// Profiles changed on disk or in metadata (never favorite-only changes).
    ProfilesChanged,
    /// A batch finished.
    BatchLoaded {
        /// The batch's sequence number.
        seq: u64,
        /// Its result.
        result: Result<Summary, ServiceError>,
    },
    /// One profile's re-check finished.
    SingleLoaded {
        /// Profile name.
        name: String,
        /// The profile generation the re-check started in.
        epoch: u64,
        /// Its fresh report (boxed: reports are large).
        result: Result<Box<Report>, ServiceError>,
    },
    /// Sort by a column (flips the active one).
    SortBy(SortField),
    /// Pick a status filter pill.
    Filter(StatusFilter),
    /// Apply the (debounced) search text.
    Search(String),
    /// Check the version status of every displayed profile, one at a time.
    CheckVersions,
    /// One profile's version check finished.
    VersionChecked {
        /// Profile name.
        name: String,
        /// The computed status (`game_updated`, …); `None` when the check failed.
        status: Option<String>,
    },
    /// The cached offline readiness snapshots arrived.
    OfflineCachedLoaded(Result<Vec<OfflineReport>, ServiceError>),
    /// The startup report was read: whether its offline-readiness job has ended.
    StartupOfflineLoaded(Result<bool, ServiceError>),
    /// The startup offline-readiness job finished.
    StartupOfflineFinished,
    /// The live offline readiness scan finished.
    OfflineScanned(Result<Vec<OfflineReport>, ServiceError>),
    /// The offline trainer info dialog opened for a profile: read the trainer types once.
    TrainerInfoOpened,
    /// The trainer type catalog arrived.
    TrainerTypesLoaded(Result<TrainerCatalog, ServiceError>),
    /// Verify a profile's trainer file hash.
    VerifyHash(String),
    /// A hash verification finished.
    HashVerified {
        /// Profile name.
        name: String,
        /// The result.
        result: Result<HashCheck, ServiceError>,
    },
    /// The startup report's version scan was read.
    StartupVersionScanLoaded(Result<StartupVersionScan, ServiceError>),
    /// The startup version scan finished: read it again and re-validate (new statuses).
    StartupVersionScanFinished,
    /// Favorite flags changed: read them again (no re-validation).
    FavoritesChanged,
    /// The favorite profile names arrived.
    FavoritesLoaded(Result<Vec<String>, ServiceError>),
}

/// A service call for the bridge to run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HealthEffect {
    /// Read the cached health snapshots.
    LoadCached,
    /// Read the startup report's health batch.
    LoadStartup,
    /// Run a batch validation (a `health-batch` job).
    Batch {
        /// Sequence number echoed by [`HealthIntent::BatchLoaded`].
        seq: u64,
    },
    /// Validate one profile.
    Single {
        /// Profile name.
        name: String,
        /// Echoed by [`HealthIntent::SingleLoaded`].
        epoch: u64,
    },
    /// Read the favorite profile names.
    LoadFavorites,
    /// Read the cached offline readiness snapshots.
    LoadOfflineCached,
    /// Read whether the startup offline-readiness job has ended.
    LoadStartupOffline,
    /// Score every profile's offline readiness.
    ScanOffline,
    /// Read the trainer type catalog.
    LoadTrainerTypes,
    /// Verify one profile's trainer hash.
    VerifyHash {
        /// Profile name.
        name: String,
    },
    /// Read the startup report's version scan.
    LoadStartupVersionScan,
    /// Check one profile's version status.
    CheckVersion {
        /// Profile name.
        name: String,
    },
}
