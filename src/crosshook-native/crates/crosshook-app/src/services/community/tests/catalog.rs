use crosshook_core::community::{
    CommunityTapSubscription, CommunityTapSyncResult, CommunityTapSyncStatus,
};
use crosshook_core::discovery::CatalogQuery;
use crosshook_core::metadata::MetadataStore;

use super::helpers::{tap, write_manifest, Harness};

fn index(harness: &Harness, tap: &CommunityTapSubscription, name: &str, head: &str) {
    let workspace = harness.taps.resolve_workspace(tap).unwrap();
    write_manifest(
        &workspace
            .local_path
            .join("profiles/game/community-profile.json"),
        name,
    );
    let index = harness
        .taps
        .index_workspaces(std::slice::from_ref(&workspace))
        .unwrap();
    harness
        .metadata
        .index_community_tap_result(&CommunityTapSyncResult {
            workspace,
            status: CommunityTapSyncStatus::Updated,
            head_commit: head.into(),
            index,
            from_cache: false,
            last_sync_at: None,
        })
        .unwrap();
}

#[tokio::test]
async fn removed_branches_and_outdated_pins_do_not_count_in_results_or_facets() {
    let harness = Harness::new();
    let main = tap("https://example.invalid/catalog.git");
    let mut branch = CommunityTapSubscription {
        branch: Some("stable".into()),
        ..main.clone()
    };
    index(&harness, &main, "Excluded main", "111111111111");
    branch.pinned_commit = Some("AAAAAAAA".into());
    index(&harness, &branch, "Stable game", "aaaaaaaabbbb");
    branch.pinned_commit = Some("bbbbbbbb".into());
    harness.set_taps(vec![branch.clone()]);
    let query = CatalogQuery {
        limit: Some(1),
        ..CatalogQuery::default()
    };
    let no_match = harness.service.browse_catalog(query.clone()).await.unwrap();
    assert_eq!(no_match.page.total_count, 0);
    assert!(no_match.page.facets.game_titles.is_empty());

    branch.pinned_commit = Some("AAAAAAAA".into());
    harness.set_taps(vec![branch]);
    harness
        .settings
        .update(|settings| {
            settings.offline_mode = true;
            Ok::<_, ()>(())
        })
        .unwrap()
        .unwrap();
    let browse = harness.service.browse_catalog(query).await.unwrap();
    assert!(browse.offline);
    assert!(!browse.page.degraded);
    assert_eq!(browse.page.total_count, 1);
    assert_eq!(
        browse.page.entries[0].game_name.as_deref(),
        Some("Stable game")
    );
    assert_eq!(browse.page.facets.game_titles.len(), 1);
    assert_eq!(browse.page.facets.game_titles[0].value, "Stable game");
}

#[tokio::test]
async fn unavailable_metadata_falls_back_to_subscribed_checkouts() {
    let harness = Harness::with_metadata(MetadataStore::disabled());
    let workspace = harness.subscribe_workspace("https://example.invalid/catalog.git");
    write_manifest(
        &workspace.join("profiles/game/community-profile.json"),
        "Cached game",
    );
    let browse = harness
        .service
        .browse_catalog(CatalogQuery::default())
        .await
        .unwrap();
    assert!(browse.page.degraded);
    assert_eq!(
        browse.page.entries[0].game_name.as_deref(),
        Some("Cached game")
    );
}
