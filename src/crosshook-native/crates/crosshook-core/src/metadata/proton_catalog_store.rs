use rusqlite::Connection;

use crate::metadata::MetadataStoreError;

/// A single row from the `proton_release_catalog` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonCatalogRow {
    pub provider_id: String,
    pub version_tag: String,
    pub payload_json: String,
    pub release_url: Option<String>,
    pub download_url: Option<String>,
    pub checksum_url: Option<String>,
    pub checksum_kind: Option<String>,
    pub asset_size: Option<i64>,
    /// ISO-8601 timestamp.
    pub fetched_at: String,
    pub expires_at: Option<String>,
}

/// Batch-upsert rows into `proton_release_catalog`.
///
/// Uses `INSERT OR REPLACE` so repeated fetches for the same `(provider_id, version_tag)` key
/// update the cached payload in place.
pub fn put_proton_catalog_impl(
    conn: &mut Connection,
    rows: &[ProtonCatalogRow],
) -> Result<(), MetadataStoreError> {
    let tx = conn
        .savepoint()
        .map_err(|source| MetadataStoreError::Database {
            action: "begin proton catalog upsert transaction",
            source,
        })?;

    upsert_proton_catalog_rows(&tx, rows)?;

    tx.commit().map_err(|source| MetadataStoreError::Database {
        action: "commit proton catalog upsert transaction",
        source,
    })?;

    Ok(())
}

/// Replace one provider snapshot atomically inside a single transaction.
///
/// Deletes all rows for `provider_id` first, then inserts `rows`.
pub fn replace_proton_catalog_impl(
    conn: &mut Connection,
    provider_id: &str,
    rows: &[ProtonCatalogRow],
) -> Result<(), MetadataStoreError> {
    let tx = conn
        .savepoint()
        .map_err(|source| MetadataStoreError::Database {
            action: "begin proton catalog replace transaction",
            source,
        })?;

    tx.execute(
        "DELETE FROM proton_release_catalog WHERE provider_id = ?1",
        [provider_id],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "clear proton catalog for provider",
        source,
    })?;

    if rows.iter().any(|row| row.provider_id != provider_id) {
        return Err(MetadataStoreError::Validation(format!(
            "replace_proton_catalog rows contain provider ids that do not match target provider '{provider_id}'"
        )));
    }
    upsert_proton_catalog_rows(&tx, rows)?;

    tx.commit().map_err(|source| MetadataStoreError::Database {
        action: "commit proton catalog replace transaction",
        source,
    })?;

    Ok(())
}

fn upsert_proton_catalog_rows(
    tx: &Connection,
    rows: &[ProtonCatalogRow],
) -> Result<(), MetadataStoreError> {
    for row in rows {
        tx.execute(
            "INSERT OR REPLACE INTO proton_release_catalog (
                provider_id, version_tag, payload_json, release_url, download_url,
                checksum_url, checksum_kind, asset_size, fetched_at, expires_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                row.provider_id,
                row.version_tag,
                row.payload_json,
                row.release_url,
                row.download_url,
                row.checksum_url,
                row.checksum_kind,
                row.asset_size,
                row.fetched_at,
                row.expires_at,
            ],
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "upsert proton catalog row",
            source,
        })?;
    }
    Ok(())
}

/// Return all cached rows for `provider_id`, newest snapshot first.
///
/// A snapshot's rows share one `fetched_at`, so ties are broken by `rowid`:
/// [`replace_proton_catalog_impl`] inserts rows in the order the provider
/// returned them (newest release first), and `rowid` keeps that order.
/// Without the tie-break SQLite returns tied rows in index order, which
/// reversed the cached list against the live fetch.
pub fn get_proton_catalog_impl(
    conn: &Connection,
    provider_id: &str,
) -> Result<Vec<ProtonCatalogRow>, MetadataStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT provider_id, version_tag, payload_json, release_url, download_url,
                    checksum_url, checksum_kind, asset_size, fetched_at, expires_at
             FROM proton_release_catalog
             WHERE provider_id = ?1
             ORDER BY fetched_at DESC, rowid ASC",
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "prepare get proton catalog query",
            source,
        })?;

    let rows = stmt
        .query_map([provider_id], |row| {
            Ok(ProtonCatalogRow {
                provider_id: row.get(0)?,
                version_tag: row.get(1)?,
                payload_json: row.get(2)?,
                release_url: row.get(3)?,
                download_url: row.get(4)?,
                checksum_url: row.get(5)?,
                checksum_kind: row.get(6)?,
                asset_size: row.get(7)?,
                fetched_at: row.get(8)?,
                expires_at: row.get(9)?,
            })
        })
        .map_err(|source| MetadataStoreError::Database {
            action: "query proton catalog rows",
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| MetadataStoreError::Database {
            action: "decode proton catalog row",
            source,
        })?;

    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::db;
    use crate::metadata::migrations::run_migrations;

    fn open_v22() -> Connection {
        let conn = db::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn
    }

    #[test]
    fn proton_catalog_round_trip() {
        let mut conn = open_v22();

        let rows = vec![
            ProtonCatalogRow {
                provider_id: "ge-proton".to_string(),
                version_tag: "GE-Proton9-1".to_string(),
                payload_json: r#"{"tag":"GE-Proton9-1"}"#.to_string(),
                release_url: Some("https://example.com/release/9-1".to_string()),
                download_url: Some("https://example.com/GE-Proton9-1.tar.gz".to_string()),
                checksum_url: Some("https://example.com/GE-Proton9-1.sha512sum".to_string()),
                checksum_kind: Some("sha512".to_string()),
                asset_size: Some(512_000_000),
                fetched_at: "2026-04-17T00:00:00Z".to_string(),
                expires_at: Some("2026-04-18T00:00:00Z".to_string()),
            },
            ProtonCatalogRow {
                provider_id: "ge-proton".to_string(),
                version_tag: "GE-Proton9-2".to_string(),
                payload_json: r#"{"tag":"GE-Proton9-2"}"#.to_string(),
                release_url: None,
                download_url: None,
                checksum_url: None,
                checksum_kind: None,
                asset_size: None,
                fetched_at: "2026-04-17T01:00:00Z".to_string(),
                expires_at: None,
            },
        ];

        put_proton_catalog_impl(&mut conn, &rows).unwrap();

        let fetched = get_proton_catalog_impl(&conn, "ge-proton").unwrap();
        assert_eq!(fetched.len(), 2);

        // Ordered by fetched_at DESC — GE-Proton9-2 comes first.
        assert_eq!(fetched[0].version_tag, "GE-Proton9-2");
        assert_eq!(fetched[1].version_tag, "GE-Proton9-1");
        assert_eq!(fetched[1].asset_size, Some(512_000_000));
        assert_eq!(fetched[0].download_url, None);

        // Unknown provider returns empty.
        let empty = get_proton_catalog_impl(&conn, "unknown-provider").unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn proton_catalog_upsert_replaces_existing() {
        let mut conn = open_v22();

        let original = ProtonCatalogRow {
            provider_id: "ge-proton".to_string(),
            version_tag: "GE-Proton9-1".to_string(),
            payload_json: r#"{"original":true}"#.to_string(),
            release_url: None,
            download_url: None,
            checksum_url: None,
            checksum_kind: None,
            asset_size: None,
            fetched_at: "2026-04-17T00:00:00Z".to_string(),
            expires_at: None,
        };
        put_proton_catalog_impl(&mut conn, &[original]).unwrap();

        let updated = ProtonCatalogRow {
            provider_id: "ge-proton".to_string(),
            version_tag: "GE-Proton9-1".to_string(),
            payload_json: r#"{"updated":true}"#.to_string(),
            release_url: Some("https://example.com".to_string()),
            download_url: None,
            checksum_url: None,
            checksum_kind: None,
            asset_size: Some(1),
            fetched_at: "2026-04-17T02:00:00Z".to_string(),
            expires_at: None,
        };
        put_proton_catalog_impl(&mut conn, &[updated]).unwrap();

        let rows = get_proton_catalog_impl(&conn, "ge-proton").unwrap();
        assert_eq!(rows.len(), 1, "upsert must not duplicate the row");
        assert_eq!(rows[0].payload_json, r#"{"updated":true}"#);
        assert_eq!(rows[0].asset_size, Some(1));
    }

    #[test]
    fn replace_proton_catalog_replaces_provider_snapshot_atomically() {
        let mut conn = open_v22();

        let existing_rows = vec![
            ProtonCatalogRow {
                provider_id: "ge-proton".to_string(),
                version_tag: "GE-Proton9-1".to_string(),
                payload_json: r#"{"v":"old-1"}"#.to_string(),
                release_url: None,
                download_url: None,
                checksum_url: None,
                checksum_kind: None,
                asset_size: None,
                fetched_at: "2026-04-17T00:00:00Z".to_string(),
                expires_at: None,
            },
            ProtonCatalogRow {
                provider_id: "ge-proton".to_string(),
                version_tag: "GE-Proton9-2".to_string(),
                payload_json: r#"{"v":"old-2"}"#.to_string(),
                release_url: None,
                download_url: None,
                checksum_url: None,
                checksum_kind: None,
                asset_size: None,
                fetched_at: "2026-04-17T00:00:00Z".to_string(),
                expires_at: None,
            },
        ];
        put_proton_catalog_impl(&mut conn, &existing_rows).unwrap();

        let replacement_rows = vec![ProtonCatalogRow {
            provider_id: "ge-proton".to_string(),
            version_tag: "GE-Proton9-9".to_string(),
            payload_json: r#"{"v":"new"}"#.to_string(),
            release_url: None,
            download_url: None,
            checksum_url: None,
            checksum_kind: None,
            asset_size: None,
            fetched_at: "2026-04-18T00:00:00Z".to_string(),
            expires_at: None,
        }];
        replace_proton_catalog_impl(&mut conn, "ge-proton", &replacement_rows).unwrap();

        let rows = get_proton_catalog_impl(&conn, "ge-proton").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version_tag, "GE-Proton9-9");
    }

    #[test]
    fn replace_proton_catalog_can_clear_provider_when_rows_empty() {
        let mut conn = open_v22();
        let row = ProtonCatalogRow {
            provider_id: "ge-proton".to_string(),
            version_tag: "GE-Proton9-1".to_string(),
            payload_json: "{}".to_string(),
            release_url: None,
            download_url: None,
            checksum_url: None,
            checksum_kind: None,
            asset_size: None,
            fetched_at: "2026-04-17T00:00:00Z".to_string(),
            expires_at: None,
        };
        put_proton_catalog_impl(&mut conn, &[row]).unwrap();

        replace_proton_catalog_impl(&mut conn, "ge-proton", &[]).unwrap();

        let rows = get_proton_catalog_impl(&conn, "ge-proton").unwrap();
        assert!(rows.is_empty());
    }

    #[test]
    fn get_proton_catalog_keeps_insertion_order_within_one_snapshot() {
        let mut conn = open_v22();
        let tags = [
            "GE-Proton10-3",
            "GE-Proton10-2",
            "GE-Proton10-1",
            "GE-Proton9-27",
        ];
        let rows: Vec<ProtonCatalogRow> = tags
            .iter()
            .map(|tag| ProtonCatalogRow {
                provider_id: "ge-proton:stable".to_string(),
                version_tag: (*tag).to_string(),
                payload_json: "{}".to_string(),
                release_url: None,
                download_url: None,
                checksum_url: None,
                checksum_kind: None,
                asset_size: None,
                fetched_at: "2026-04-17T00:00:00Z".to_string(),
                expires_at: None,
            })
            .collect();

        replace_proton_catalog_impl(&mut conn, "ge-proton:stable", &rows).unwrap();

        let fetched: Vec<String> = get_proton_catalog_impl(&conn, "ge-proton:stable")
            .unwrap()
            .into_iter()
            .map(|row| row.version_tag)
            .collect();
        assert_eq!(fetched, tags);
    }
}
