use super::models::{
    VersionCorrelationStatus, VersionSnapshotRow, MAX_VERSION_SNAPSHOTS_PER_PROFILE,
};
use super::MetadataStoreError;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};

pub fn upsert_version_snapshot(
    conn: &Connection,
    profile_id: &str,
    steam_app_id: &str,
    steam_build_id: Option<&str>,
    trainer_version: Option<&str>,
    trainer_file_hash: Option<&str>,
    human_game_ver: Option<&str>,
    status: &str,
) -> Result<(), MetadataStoreError> {
    let checked_at = Utc::now().to_rfc3339();

    let tx = super::util::write_savepoint(conn).map_err(|source| MetadataStoreError::Database {
        action: "start a version snapshot transaction",
        source,
    })?;

    tx.execute(
        "INSERT INTO version_snapshots
             (profile_id, steam_app_id, steam_build_id, trainer_version,
              trainer_file_hash, human_game_ver, status, checked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            profile_id,
            steam_app_id,
            steam_build_id,
            trainer_version,
            trainer_file_hash,
            human_game_ver,
            status,
            checked_at,
        ],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "insert a version snapshot row",
        source,
    })?;

    prune_and_commit(tx, profile_id)
}

/// Records a manually entered trainer version as a new snapshot row that
/// copies every other field (app and build IDs, trainer hash, game version,
/// status) from the profile's latest snapshot in one `INSERT ... SELECT`, so a
/// snapshot written concurrently is never overwritten with older values. With
/// no snapshot yet the row is `untracked` with an empty app ID.
pub fn record_trainer_version(
    conn: &Connection,
    profile_id: &str,
    trainer_version: &str,
) -> Result<(), MetadataStoreError> {
    let checked_at = Utc::now().to_rfc3339();

    let tx = super::util::write_savepoint(conn).map_err(|source| MetadataStoreError::Database {
        action: "start a trainer version transaction",
        source,
    })?;

    tx.execute(
        "INSERT INTO version_snapshots
             (profile_id, steam_app_id, steam_build_id, trainer_version,
              trainer_file_hash, human_game_ver, status, checked_at)
         SELECT ?1, COALESCE(latest.steam_app_id, ''), latest.steam_build_id, ?2,
                latest.trainer_file_hash, latest.human_game_ver,
                COALESCE(latest.status, ?3), ?4
         FROM (SELECT 1)
         LEFT JOIN (
             SELECT steam_app_id, steam_build_id, trainer_file_hash,
                    human_game_ver, status
             FROM version_snapshots
             WHERE profile_id = ?1
             ORDER BY checked_at DESC, id DESC
             LIMIT 1
         ) AS latest",
        params![
            profile_id,
            trainer_version,
            VersionCorrelationStatus::Untracked.as_str(),
            checked_at,
        ],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "insert a trainer version snapshot row",
        source,
    })?;

    prune_and_commit(tx, profile_id)
}

/// Keeps the newest [`MAX_VERSION_SNAPSHOTS_PER_PROFILE`] rows for the profile
/// and commits the write savepoint.
fn prune_and_commit(
    tx: super::util::WriteSavepoint<'_>,
    profile_id: &str,
) -> Result<(), MetadataStoreError> {
    tx.execute(
        "DELETE FROM version_snapshots
         WHERE profile_id = ?1
           AND id NOT IN (
               SELECT id FROM version_snapshots
               WHERE profile_id = ?1
               ORDER BY checked_at DESC, id DESC
               LIMIT ?2
           )",
        params![profile_id, MAX_VERSION_SNAPSHOTS_PER_PROFILE as i64],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "prune old version snapshot rows",
        source,
    })?;

    tx.commit().map_err(|source| MetadataStoreError::Database {
        action: "commit the version snapshot transaction",
        source,
    })?;

    Ok(())
}

pub fn lookup_latest_version_snapshot(
    conn: &Connection,
    profile_id: &str,
) -> Result<Option<VersionSnapshotRow>, MetadataStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, profile_id, steam_app_id, steam_build_id, trainer_version,
                    trainer_file_hash, human_game_ver, status, checked_at
             FROM version_snapshots
             WHERE profile_id = ?1
             ORDER BY checked_at DESC, id DESC
             LIMIT 1",
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "prepare lookup latest version snapshot query",
            source,
        })?;

    stmt.query_row(params![profile_id], |row| {
        Ok(VersionSnapshotRow {
            id: row.get(0)?,
            profile_id: row.get(1)?,
            steam_app_id: row.get(2)?,
            steam_build_id: row.get(3)?,
            trainer_version: row.get(4)?,
            trainer_file_hash: row.get(5)?,
            human_game_ver: row.get(6)?,
            status: row.get(7)?,
            checked_at: row.get(8)?,
        })
    })
    .optional()
    .map_err(|source| MetadataStoreError::Database {
        action: "lookup latest version snapshot by profile_id",
        source,
    })
}

pub fn load_version_snapshots_for_profiles(
    conn: &Connection,
) -> Result<Vec<VersionSnapshotRow>, MetadataStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, profile_id, steam_app_id, steam_build_id, trainer_version,
                    trainer_file_hash, human_game_ver, status, checked_at
             FROM version_snapshots
             WHERE id IN (SELECT MAX(id) FROM version_snapshots GROUP BY profile_id)",
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "prepare load version snapshots for profiles query",
            source,
        })?;

    let rows = stmt
        .query_map([], |row| {
            Ok(VersionSnapshotRow {
                id: row.get(0)?,
                profile_id: row.get(1)?,
                steam_app_id: row.get(2)?,
                steam_build_id: row.get(3)?,
                trainer_version: row.get(4)?,
                trainer_file_hash: row.get(5)?,
                human_game_ver: row.get(6)?,
                status: row.get(7)?,
                checked_at: row.get(8)?,
            })
        })
        .map_err(|source| MetadataStoreError::Database {
            action: "query version snapshots for profiles",
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| MetadataStoreError::Database {
            action: "collect version snapshot rows",
            source,
        })?;

    Ok(rows)
}

pub fn acknowledge_version_change(
    conn: &Connection,
    profile_id: &str,
) -> Result<(), MetadataStoreError> {
    conn.execute(
        "UPDATE version_snapshots
         SET status = 'matched'
         WHERE id = (
             SELECT id FROM version_snapshots
             WHERE profile_id = ?1
             ORDER BY checked_at DESC, id DESC
             LIMIT 1
         )",
        params![profile_id],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "acknowledge version change for profile",
        source,
    })?;

    Ok(())
}

/// Pure comparison function — no I/O. Determines the correlation status between
/// the current game build and the last recorded snapshot.
///
/// Returns `UpdateInProgress` when `state_flags` is `Some(n)` where `n != 4`
/// (Steam is actively updating the game). When `state_flags` is `None` (manifest
/// not found), proceeds normally. Returns `Untracked` when no snapshot exists.
/// Otherwise compares build ID and trainer hash to detect changes.
pub fn compute_correlation_status(
    current_build_id: &str,
    snapshot_build_id: Option<&str>,
    current_trainer_hash: Option<&str>,
    snapshot_trainer_hash: Option<&str>,
    state_flags: Option<u32>,
) -> VersionCorrelationStatus {
    if let Some(flags) = state_flags {
        if flags != 4 {
            return VersionCorrelationStatus::UpdateInProgress;
        }
    }

    let Some(snapshot_build) = snapshot_build_id else {
        return VersionCorrelationStatus::Untracked;
    };

    let build_changed = current_build_id != snapshot_build;
    let trainer_changed = current_trainer_hash != snapshot_trainer_hash;

    match (build_changed, trainer_changed) {
        (true, true) => VersionCorrelationStatus::BothChanged,
        (true, false) => VersionCorrelationStatus::GameUpdated,
        (false, true) => VersionCorrelationStatus::TrainerChanged,
        (false, false) => VersionCorrelationStatus::Matched,
    }
}
