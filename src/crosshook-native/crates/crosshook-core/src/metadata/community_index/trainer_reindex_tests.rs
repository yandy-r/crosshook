//! Tests that a tap re-index keeps `trainer_sources` in step with the tap (YAN-1494).

use super::db;
use super::indexing::index_community_tap_result_with_trainers;
use super::tests::{make_entry, make_manifest};
use crate::community::index::CommunityProfileIndex;
use crate::community::{
    CommunityTapSubscription, CommunityTapSyncResult, CommunityTapSyncStatus, CommunityTapWorkspace,
};
use crate::discovery::models::TrainerSourcesManifest;
use crate::metadata::migrations;
use rusqlite::Connection;

fn sync_result(
    head_commit: &str,
    trainer_sources: Vec<(String, TrainerSourcesManifest)>,
) -> CommunityTapSyncResult {
    let entry = make_entry(String::new(), String::new(), String::new());
    CommunityTapSyncResult {
        workspace: CommunityTapWorkspace {
            subscription: CommunityTapSubscription {
                extra: toml::Table::new(),
                url: entry.tap_url.clone(),
                branch: None,
                pinned_commit: None,
            },
            local_path: entry.tap_path.clone(),
        },
        status: CommunityTapSyncStatus::Updated,
        head_commit: head_commit.to_string(),
        index: CommunityProfileIndex {
            entries: vec![entry],
            diagnostics: Vec::new(),
            trainer_sources,
        },
        from_cache: false,
        last_sync_at: None,
    }
}

fn elden_ring_sources() -> Vec<(String, TrainerSourcesManifest)> {
    vec![(
        "sources/elden-ring".to_string(),
        make_manifest("Elden Ring", "https://example.com/elden.exe"),
    )]
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn migrated_conn() -> Connection {
    let conn = db::open_in_memory().unwrap();
    migrations::run_migrations(&conn).unwrap();
    conn
}

#[test]
fn reindex_without_trainer_sources_clears_stale_rows_on_new_head() {
    let mut conn = migrated_conn();
    index_community_tap_result_with_trainers(
        &mut conn,
        &sync_result("aaa111", elden_ring_sources()),
    )
    .unwrap();
    assert_eq!(count(&conn, "trainer_sources"), 1);

    // The tap removed (or broke) trainer-sources.json at the new HEAD.
    index_community_tap_result_with_trainers(&mut conn, &sync_result("bbb222", Vec::new()))
        .unwrap();

    assert_eq!(
        count(&conn, "trainer_sources"),
        0,
        "a tap that stops shipping trainer sources must not keep the old rows"
    );
    assert_eq!(
        count(&conn, "community_profiles"),
        1,
        "profiles are still re-indexed for the new HEAD"
    );
}

#[test]
fn reindex_without_trainer_sources_clears_stale_rows_on_same_head() {
    let mut conn = migrated_conn();
    index_community_tap_result_with_trainers(
        &mut conn,
        &sync_result("aaa111", elden_ring_sources()),
    )
    .unwrap();

    index_community_tap_result_with_trainers(&mut conn, &sync_result("aaa111", Vec::new()))
        .unwrap();

    assert_eq!(count(&conn, "trainer_sources"), 0);
}

#[test]
fn reindex_with_trainer_sources_replaces_rows() {
    let mut conn = migrated_conn();
    index_community_tap_result_with_trainers(
        &mut conn,
        &sync_result("aaa111", elden_ring_sources()),
    )
    .unwrap();
    let cyberpunk = vec![(
        "sources/cyberpunk".to_string(),
        make_manifest("Cyberpunk 2077", "https://example.com/cp.exe"),
    )];

    index_community_tap_result_with_trainers(&mut conn, &sync_result("bbb222", cyberpunk)).unwrap();

    let game: String = conn
        .query_row("SELECT game_name FROM trainer_sources", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(game, "Cyberpunk 2077");
    assert_eq!(count(&conn, "trainer_sources"), 1);
}
