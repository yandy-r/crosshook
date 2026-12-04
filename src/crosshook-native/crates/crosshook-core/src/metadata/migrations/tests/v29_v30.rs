use rusqlite::{params, Connection};

use super::super::{run_migrations, run_migrations_through_29};

#[test]
fn upgrade_preserves_legacy_tap_and_children() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    run_migrations_through_29(&conn, 0).unwrap();
    conn.execute_batch(
        "INSERT INTO community_taps
             (tap_id, tap_url, tap_branch, local_path, last_head_commit, profile_count,
              last_indexed_at, created_at, updated_at)
         VALUES ('legacy', 'https://example.invalid/tap.git', 'main', '/cache/legacy',
                 'abcdef0', 1, 'indexed', 'created', 'updated');
         INSERT INTO community_profiles
             (id, tap_id, relative_path, manifest_path, game_name, created_at)
         VALUES (7, 'legacy', 'community-profile.json', '/cache/legacy/community-profile.json',
                 'Legacy Game', 'created');
         INSERT INTO trainer_sources
             (id, tap_id, game_name, source_name, source_url, relative_path, created_at)
         VALUES (9, 'legacy', 'Legacy Game', 'Trainer', 'https://example.invalid/trainer',
                 'sources.json', 'created');
         INSERT INTO community_tap_offline_state
             (tap_id, has_local_clone, last_sync_at, clone_size_bytes)
         VALUES ('legacy', 1, 'synced', 42);",
    )
    .unwrap();

    run_migrations(&conn).unwrap();

    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
            .unwrap(),
        30
    );
    assert_eq!(
        conn.query_row(
            "SELECT pinned_commit, local_path, last_head_commit, profile_count, last_indexed_at,
                    created_at, updated_at
             FROM community_taps WHERE tap_id = 'legacy'",
            [],
            |row| Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        )
        .unwrap(),
        (
            None,
            "/cache/legacy".into(),
            "abcdef0".into(),
            1,
            "indexed".into(),
            "created".into(),
            "updated".into()
        ),
    );
    assert!(conn
        .query_row(
            "SELECT cp.game_name = 'Legacy Game' AND ts.source_name = 'Trainer'
                AND os.has_local_clone = 1 AND os.last_sync_at = 'synced'
                AND os.clone_size_bytes = 42
         FROM community_profiles cp
         JOIN trainer_sources ts USING(tap_id)
         JOIN community_tap_offline_state os USING(tap_id)
         WHERE cp.tap_id = 'legacy' AND cp.id = 7 AND ts.id = 9",
            [],
            |row| row.get::<_, bool>(0)
        )
        .unwrap());
    let insert = |id, pin| {
        conn.execute(
            "INSERT INTO community_taps
                 (tap_id, tap_url, tap_branch, local_path, pinned_commit, created_at, updated_at)
             VALUES (?1, 'https://example.invalid/tap.git', 'main', '/cache/new', ?2, 'now', 'now')",
            params![id, pin],
        )
    };
    for pin in ["", "abcdef0", "1234567"] {
        assert!(insert(format!("known-{pin}"), Some(pin)).is_ok());
        assert!(insert(format!("duplicate-{pin}"), Some(pin)).is_err());
    }
    assert!(insert("duplicate-legacy".into(), None).is_err());
}
