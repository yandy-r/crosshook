//! The Health dashboard: batch validation results, the issue table's sort, filter
//! and search, and rechecks.

#[cfg(feature = "app")]
mod app;
pub mod dashboard;
pub mod model;
pub mod offline;
pub mod signals;
pub mod table;

pub use dashboard::{HealthDashboard, HealthEffect, HealthIntent};
pub use model::{
    CachedSnapshot, Issue, Metadata, OfflineBrief, Report, Severity, StartupHealth,
    StartupVersionScan, Status, Summary, UNKNOWN_PROFILE,
};
pub use table::{Sort, SortDirection, SortField, StatusFilter};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod favorites_tests;

#[cfg(test)]
mod versions_tests;

#[cfg(test)]
mod offline_tests;
