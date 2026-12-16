//! Community tap profile indexing.

use super::helpers::*;
use super::{db, MetadataStoreError};
use crate::community::taps::{pin_matches_head, CommunityTapSyncResult};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};

/// Index a community tap and its trainer sources using one resolved identity.
///
/// Profiles and trainer sources are replaced in one savepoint. The trainer
/// sources step always runs, also with an empty list, so a tap that stops
/// shipping `trainer-sources.json` (or ships one that fails to parse) clears
/// the rows its earlier syncs stored.
pub fn index_community_tap_result_with_trainers(
    conn: &mut Connection,
    result: &CommunityTapSyncResult,
) -> Result<(), MetadataStoreError> {
    let tx = crate::metadata::util::write_savepoint(conn).map_err(|source| {
        MetadataStoreError::Database {
            action: "start a community tap index transaction",
            source,
        }
    })?;
    let tap_id = index_community_tap_result(&tx, result)?;
    super::trainer_sources::index_trainer_sources(&tx, &tap_id, &result.index.trainer_sources)?;
    tx.commit().map_err(|source| MetadataStoreError::Database {
        action: "commit the community tap index transaction",
        source,
    })
}

/// Advance the watermark and replace profiles in one savepoint.
fn index_community_tap_result(
    conn: &Connection,
    result: &CommunityTapSyncResult,
) -> Result<String, MetadataStoreError> {
    let [tap_url, tap_branch, tap_pin] = tap_identity(&result.workspace.subscription);
    let now = Utc::now().to_rfc3339();
    let local_path = result.workspace.local_path.to_string_lossy();
    let profile_count = result.index.entries.len() as i64;

    // Transactional UPSERT+DELETE+INSERT so watermark does not advance on partial failures.
    let tx = crate::metadata::util::write_savepoint(conn).map_err(|source| {
        MetadataStoreError::Database {
            action: "start a community profiles re-index transaction",
            source,
        }
    })?;

    // A migrated row has no pin identity. Adopt it in place when the
    // resolved workspace matches and the current checkout agrees with the pin.
    if tap_pin.is_empty() || pin_matches_head(tap_pin, &result.head_commit) {
        tx.execute(
            "UPDATE community_taps SET pinned_commit = ?3
             WHERE tap_url = ?1 AND tap_branch = ?2 AND pinned_commit IS NULL AND local_path = ?4
               AND NOT EXISTS (
                   SELECT 1 FROM community_taps
                   WHERE tap_url = ?1 AND tap_branch = ?2 AND pinned_commit = ?3
               )",
            params![tap_url, tap_branch, tap_pin, local_path.as_ref()],
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "adopt legacy community tap identity",
            source,
        })?;
    }

    let indexed_id = tx
        .query_row(
            "SELECT tap_id FROM community_taps
             WHERE tap_url = ?1 AND tap_branch = ?2 AND pinned_commit = ?3
               AND local_path = ?4 AND last_head_commit = ?5",
            params![
                tap_url,
                tap_branch,
                tap_pin,
                local_path.as_ref(),
                result.head_commit
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(|source| MetadataStoreError::Database {
            action: "look up tap HEAD commit watermark",
            source,
        })?;
    if let Some(tap_id) = indexed_id {
        return commit_index(tx, tap_id);
    }

    let tap_id: String = tx
        .query_row(
            "INSERT INTO community_taps (
            tap_id, tap_url, tap_branch, pinned_commit, local_path,
            last_head_commit, profile_count, last_indexed_at,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        ON CONFLICT(tap_url, tap_branch, pinned_commit) DO UPDATE SET
            local_path = excluded.local_path,
            last_head_commit = excluded.last_head_commit,
            profile_count = excluded.profile_count,
            last_indexed_at = excluded.last_indexed_at,
            updated_at = excluded.updated_at
        RETURNING tap_id",
            params![
                db::new_id(),
                tap_url,
                tap_branch,
                tap_pin,
                local_path.as_ref(),
                result.head_commit,
                profile_count,
                now,
                now,
                now,
            ],
            |row| row.get(0),
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "upsert a community_taps row",
            source,
        })?;

    tx.execute(
        "DELETE FROM community_profiles WHERE tap_id = ?1",
        params![tap_id],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "delete stale community_profiles rows for tap",
        source,
    })?;

    for entry in &result.index.entries {
        let platform_tags = match check_a6_bounds(entry) {
            Ok(joined_tags) => joined_tags,
            Err(reason) => {
                tracing::warn!(
                    relative_path = %entry.relative_path.display(),
                    reason = %reason,
                    "skipping community profile entry due to A6 field length violation"
                );
                continue;
            }
        };
        let relative_path = entry.relative_path.to_string_lossy();
        let manifest_path = entry.manifest_path.to_string_lossy();
        let compatibility_rating = compatibility_rating_str(entry);

        tx.execute(
            "INSERT INTO community_profiles (
                tap_id, relative_path, manifest_path,
                game_name, game_version, trainer_name, trainer_version,
                proton_version, compatibility_rating, author, description,
                platform_tags, trainer_loading_mode, schema_version, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                tap_id,
                relative_path.as_ref(),
                manifest_path.as_ref(),
                nullable_text(&entry.manifest.metadata.game_name),
                nullable_text(&entry.manifest.metadata.game_version),
                nullable_text(&entry.manifest.metadata.trainer_name),
                nullable_text(&entry.manifest.metadata.trainer_version),
                nullable_text(&entry.manifest.metadata.proton_version),
                compatibility_rating,
                nullable_text(&entry.manifest.metadata.author),
                nullable_text(&entry.manifest.metadata.description),
                nullable_text(&platform_tags),
                entry.manifest.profile.trainer.loading_mode.as_str(),
                entry.manifest.schema_version as i64,
                now,
            ],
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "insert a community_profiles row",
            source,
        })?;
    }

    // Update profile_count to the actual inserted count.
    tx.execute(
        "UPDATE community_taps
         SET profile_count = (SELECT COUNT(*) FROM community_profiles WHERE tap_id = ?1)
         WHERE tap_id = ?1",
        params![tap_id],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "update community_taps profile_count after re-index",
        source,
    })?;

    commit_index(tx, tap_id)
}

fn commit_index(
    tx: crate::metadata::util::WriteSavepoint<'_>,
    tap_id: String,
) -> Result<String, MetadataStoreError> {
    tx.commit().map_err(|source| MetadataStoreError::Database {
        action: "commit the community profiles re-index transaction",
        source,
    })?;
    Ok(tap_id)
}
