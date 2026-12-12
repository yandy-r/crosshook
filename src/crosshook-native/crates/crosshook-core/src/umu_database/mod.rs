//! umu-database CSV coverage module.
//!
//! Provides CSV-based coverage lookup for umu-launcher's protonfix database,
//! an HTTP cache refresh client, and path resolution across multiple system
//! install locations.

pub mod api_client;
pub mod client;
pub mod coverage;
pub mod paths;
pub mod resolver;

/// Relative path under `data_local_dir()` where CrossHook caches the umu-database CSV.
///
/// Shared between [`client`] (write path) and [`paths`] (read / resolution path) so
/// the two never drift out of sync.
pub(crate) const CROSSHOOK_UMU_DATABASE_CSV_SUBPATH: &str = "crosshook/umu-database.csv";

use serde::{Deserialize, Serialize};

/// Result of looking up a Steam app id in umu-launcher's protonfix CSV.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CsvCoverage {
    /// CSV is readable and the app id has a matching row.
    Found,
    /// CSV is readable but the app id has no matching row.
    ///
    /// The upstream `umu-database` only lists titles that need protonfixes; it is
    /// not a complete catalog. Missing is the expected state for most Steam titles
    /// that still work fine with umu's global defaults.
    Missing,
    /// CSV source not reachable — coverage cannot be determined.
    Unknown,
}

pub use client::{refresh_umu_database, Error, UmuDatabaseRefreshStatus};
pub use coverage::{check_coverage, database_snapshot, DatabaseSnapshot};
pub use paths::resolve_umu_database_path;
pub use resolver::resolve_umu_game_id;

/// Serializes the `api_client` and `resolver` tests that set
/// `CROSSHOOK_TEST_UMU_GAMEID_API_URL` and `CROSSHOOK_TEST_ALLOW_REMOTE_HTTP`.
/// One lock for both modules, so neither changes the variables while the
/// other reads them. Async tests take it with `lock().await`, sync tests with
/// `blocking_lock()`.
#[cfg(test)]
pub(crate) static API_URL_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
