use rusqlite::Connection;

use crate::metadata::{util::write_savepoint, MetadataStoreError};

/// A NULL pin identifies a v29 row whose configured pin was never persisted.
/// Current subscriptions always write an empty string or the configured pin.
pub(super) fn migrate_29_to_30(conn: &Connection) -> Result<(), MetadataStoreError> {
    let error = |source| MetadataStoreError::Database {
        action: "run metadata migration 29 to 30",
        source,
    };
    let tx = write_savepoint(conn).map_err(error)?;
    tx.execute_batch(
        "ALTER TABLE community_taps ADD COLUMN pinned_commit TEXT;
         DROP INDEX idx_community_taps_url_branch;
         CREATE UNIQUE INDEX idx_community_taps_url_branch_pin
             ON community_taps(tap_url, tap_branch, pinned_commit);
         CREATE UNIQUE INDEX idx_community_taps_legacy
             ON community_taps(tap_url, tap_branch) WHERE pinned_commit IS NULL;",
    )
    .map_err(error)?;
    tx.commit().map_err(error)
}
