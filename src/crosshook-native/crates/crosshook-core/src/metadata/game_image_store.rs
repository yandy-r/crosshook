use super::MetadataStoreError;
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, Clone)]
pub struct GameImageCacheRow {
    pub cache_id: String,
    pub steam_app_id: String,
    pub image_type: String,
    pub source: String,
    pub file_path: String,
    pub file_size: i64,
    pub content_hash: String,
    pub mime_type: String,
    pub source_url: String,
    pub expires_at: Option<String>,
    pub fetched_at: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Records the cached image for `(steam_app_id, image_type)` from `source`.
///
/// One image serves each `(steam_app_id, image_type)`, so rows another source
/// wrote for the same pair are deleted first; otherwise a stale row from the
/// other source could be the one [`get_game_image`] reads back. Run it inside
/// the store's transaction (`MetadataStore::upsert_game_image`) so the delete
/// and the insert land together.
pub fn upsert_game_image(
    conn: &Connection,
    steam_app_id: &str,
    image_type: &str,
    source: &str,
    file_path: &str,
    file_size: Option<i64>,
    content_hash: Option<&str>,
    mime_type: Option<&str>,
    source_url: Option<&str>,
    expires_at: Option<&str>,
) -> Result<(), MetadataStoreError> {
    conn.execute(
        "DELETE FROM game_image_cache
         WHERE steam_app_id = ?1 AND image_type = ?2 AND source <> ?3",
        params![steam_app_id, image_type, source],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "delete game image cache rows from other sources",
        source,
    })?;

    conn.execute(
        "INSERT INTO game_image_cache
             (cache_id, steam_app_id, image_type, source, file_path, file_size,
              content_hash, mime_type, source_url, fetched_at, created_at, updated_at, expires_at)
         VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 datetime('now'), datetime('now'), datetime('now'), ?9)
         ON CONFLICT(steam_app_id, image_type, source) DO UPDATE SET
             file_path     = excluded.file_path,
             file_size     = excluded.file_size,
             content_hash  = excluded.content_hash,
             mime_type     = excluded.mime_type,
             source_url    = excluded.source_url,
             updated_at    = datetime('now'),
             expires_at    = excluded.expires_at",
        params![
            steam_app_id,
            image_type,
            source,
            file_path,
            file_size.unwrap_or(0),
            content_hash.unwrap_or(""),
            mime_type.unwrap_or("image/jpeg"),
            source_url.unwrap_or(""),
            expires_at,
        ],
    )
    .map_err(|source| MetadataStoreError::Database {
        action: "upsert a game image cache row",
        source,
    })?;

    Ok(())
}

/// The cached image for `(steam_app_id, image_type)`. Should rows from several
/// sources exist (written before [`upsert_game_image`] removed the other
/// sources), the most recently written one is returned.
pub fn get_game_image(
    conn: &Connection,
    steam_app_id: &str,
    image_type: &str,
) -> Result<Option<GameImageCacheRow>, MetadataStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT cache_id, steam_app_id, image_type, source, file_path, file_size,
                    content_hash, mime_type, source_url,
                    expires_at, fetched_at, created_at, updated_at
             FROM game_image_cache
             WHERE steam_app_id = ?1 AND image_type = ?2
             ORDER BY updated_at DESC, rowid DESC
             LIMIT 1",
        )
        .map_err(|source| MetadataStoreError::Database {
            action: "prepare get game image query",
            source,
        })?;

    stmt.query_row(params![steam_app_id, image_type], |row| {
        Ok(GameImageCacheRow {
            cache_id: row.get(0)?,
            steam_app_id: row.get(1)?,
            image_type: row.get(2)?,
            source: row.get(3)?,
            file_path: row.get(4)?,
            file_size: row.get(5)?,
            content_hash: row.get(6)?,
            mime_type: row.get(7)?,
            source_url: row.get(8)?,
            expires_at: row.get(9)?,
            fetched_at: row.get(10)?,
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
        })
    })
    .optional()
    .map_err(|source| MetadataStoreError::Database {
        action: "get game image by steam_app_id and image_type",
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{db, migrations};
    use rusqlite::Connection;

    fn open_test_db() -> Connection {
        let conn = db::open_in_memory().expect("open in-memory db");
        migrations::run_migrations(&conn).expect("run migrations");
        conn
    }

    #[test]
    fn upsert_then_get_returns_correct_data() {
        let conn = open_test_db();

        upsert_game_image(
            &conn,
            "1245620",
            "cover",
            "steam_cdn",
            "/cache/covers/1245620.jpg",
            Some(102_400),
            Some("abc123"),
            Some("image/jpeg"),
            Some("https://cdn.steam.example/1245620/cover.jpg"),
            None,
        )
        .unwrap();

        let row = get_game_image(&conn, "1245620", "cover")
            .unwrap()
            .expect("row should exist after upsert");

        assert_eq!(row.steam_app_id, "1245620");
        assert_eq!(row.image_type, "cover");
        assert_eq!(row.source, "steam_cdn");
        assert_eq!(row.file_path, "/cache/covers/1245620.jpg");
        assert_eq!(row.file_size, 102_400);
        assert_eq!(row.content_hash, "abc123");
        assert_eq!(row.mime_type, "image/jpeg");
        assert_eq!(
            row.source_url,
            "https://cdn.steam.example/1245620/cover.jpg"
        );
        assert!(row.expires_at.is_none());
    }

    #[test]
    fn upsert_with_same_key_updates_existing_row() {
        let conn = open_test_db();

        upsert_game_image(
            &conn,
            "570",
            "cover",
            "steam_cdn",
            "/cache/covers/570_v1.jpg",
            Some(50_000),
            Some("hash_v1"),
            Some("image/jpeg"),
            None,
            None,
        )
        .unwrap();

        // Upsert again with updated data for the same (steam_app_id, image_type, source) key.
        upsert_game_image(
            &conn,
            "570",
            "cover",
            "steam_cdn",
            "/cache/covers/570_v2.jpg",
            Some(60_000),
            Some("hash_v2"),
            Some("image/png"),
            Some("https://cdn.example/570/cover.png"),
            None,
        )
        .unwrap();

        let row = get_game_image(&conn, "570", "cover")
            .unwrap()
            .expect("row should exist after second upsert");

        assert_eq!(row.file_path, "/cache/covers/570_v2.jpg");
        assert_eq!(row.file_size, 60_000);
        assert_eq!(row.content_hash, "hash_v2");
        assert_eq!(row.mime_type, "image/png");
        assert_eq!(row.source_url, "https://cdn.example/570/cover.png");

        // Verify only one row exists for this key.
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM game_image_cache WHERE steam_app_id = '570' AND image_type = 'cover'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "upsert must not create duplicate rows");
    }

    #[test]
    fn get_returns_none_for_missing_entry() {
        let conn = open_test_db();
        let result = get_game_image(&conn, "999999", "cover").unwrap();
        assert!(result.is_none());
    }

    fn insert_row(conn: &Connection, source: &str, expires_at: &str, updated_at: &str) {
        conn.execute(
            "INSERT INTO game_image_cache
                 (cache_id, steam_app_id, image_type, source, file_path, file_size,
                  content_hash, mime_type, source_url, fetched_at, created_at, updated_at,
                  expires_at)
             VALUES (?1, '440', 'cover', ?1, ?2, 0, '', 'image/jpeg', '', ?3, ?3, ?3, ?4)",
            params![
                source,
                format!("/cache/{source}.jpg"),
                updated_at,
                expires_at
            ],
        )
        .unwrap();
    }

    #[test]
    fn upsert_replaces_the_row_another_source_wrote() {
        let conn = open_test_db();
        upsert_game_image(
            &conn,
            "440",
            "cover",
            "steam_cdn",
            "/cache/cover_steam_cdn.jpg",
            None,
            None,
            None,
            None,
            Some("2000-01-01T00:00:00Z"),
        )
        .unwrap();
        upsert_game_image(
            &conn,
            "440",
            "cover",
            "steamgriddb",
            "/cache/cover_steamgriddb.jpg",
            None,
            None,
            None,
            None,
            Some("2999-01-01T00:00:00Z"),
        )
        .unwrap();

        let row = get_game_image(&conn, "440", "cover").unwrap().unwrap();
        assert_eq!(row.source, "steamgriddb");
        assert_eq!(row.file_path, "/cache/cover_steamgriddb.jpg");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM game_image_cache WHERE steam_app_id = '440' AND image_type = 'cover'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "the other source's row must be removed");
    }

    #[test]
    fn upsert_keeps_rows_for_other_apps_and_image_types() {
        let conn = open_test_db();
        for (app_id, image_type, source) in [
            ("440", "hero", "steam_cdn"),
            ("570", "cover", "steam_cdn"),
            ("440", "cover", "steamgriddb"),
        ] {
            upsert_game_image(
                &conn,
                app_id,
                image_type,
                source,
                "/cache/x.jpg",
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        }
        assert!(get_game_image(&conn, "440", "hero").unwrap().is_some());
        assert!(get_game_image(&conn, "570", "cover").unwrap().is_some());
    }

    #[test]
    fn get_returns_the_newest_row_when_sources_left_duplicates() {
        // Rows from both sources, as databases written before the upsert removed
        // other sources may hold: the expired CDN row sorts first in the unique
        // index, but the fresh SteamGridDB row is the newer one.
        let conn = open_test_db();
        insert_row(
            &conn,
            "steamgriddb",
            "2999-01-01T00:00:00Z",
            "2026-02-01 00:00:00",
        );
        insert_row(
            &conn,
            "steam_cdn",
            "2000-01-01T00:00:00Z",
            "2026-01-01 00:00:00",
        );

        let row = get_game_image(&conn, "440", "cover").unwrap().unwrap();
        assert_eq!(row.source, "steamgriddb");
    }
}
