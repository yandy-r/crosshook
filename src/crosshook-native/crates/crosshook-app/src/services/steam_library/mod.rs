//! Steam library service: a read-only scan of the installed Windows games and
//! a bulk import of the selected ones as profiles.
//!
//! Scanning does not write profiles or metadata. Import never trusts
//! frontend-supplied profiles: it takes only App IDs, re-runs the scan on the backend and builds each
//! profile from the scan result. The scan runs outside the writer lock; the
//! ownership of every App ID is re-checked under the lock by
//! [`ProfileWriter::import_steam_library`](super::ProfileWriter::import_steam_library),
//! which publishes one `Imported` event for the written profiles and none when
//! nothing was written.

mod import;
mod scan;
mod types;

use crosshook_core::profile::ProfileStore;

use super::ProfileWriter;

pub use types::{
    SteamLibraryGame, SteamLibraryImportFailure, SteamLibraryImportResult,
    SteamLibraryImportSkipReason, SteamLibraryImportSkipped, SteamLibraryImportedProfile,
    SteamLibraryScanResult, SteamLibrarySkippedApp,
};

/// Maximum number of App IDs accepted by one import request.
pub const MAX_IMPORT_APP_IDS: usize = 2000;

/// Async application service over the Steam library scan and importer.
///
/// Clones share the profile store and the single [`ProfileWriter`], so an
/// import serializes with every other profile write and publishes the shared
/// `Imported` event.
#[derive(Clone)]
pub struct SteamLibraryService {
    profiles: ProfileStore,
    writer: ProfileWriter,
}

impl SteamLibraryService {
    /// Builds the service from the shared profile store and profile writer.
    pub fn new(profiles: ProfileStore, writer: ProfileWriter) -> Self {
        Self { profiles, writer }
    }
}

static_assertions::assert_impl_all!(SteamLibraryService: Clone, Send, Sync);

#[cfg(test)]
mod tests;
