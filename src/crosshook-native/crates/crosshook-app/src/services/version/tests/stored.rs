//! `stored_statuses`: the latest stored status per named profile.

use super::helpers::Harness;
use crate::error::AppErrorKind;

#[tokio::test]
async fn stored_statuses_map_the_latest_snapshot_by_name() {
    let harness = Harness::new();
    let id = harness.registered_profile("game");
    for status in ["matched", "game_updated"] {
        harness
            .metadata
            .upsert_version_snapshot(&id, "12345", Some("1"), None, None, None, status)
            .unwrap();
    }
    let statuses = harness
        .service
        .stored_statuses(vec!["game".into(), "ghost".into()])
        .await
        .unwrap();
    assert_eq!(statuses.len(), 1, "no snapshot, no entry");
    assert_eq!(statuses["game"].as_str(), "game_updated");

    let none = harness.service.stored_statuses(Vec::new()).await.unwrap();
    assert!(none.is_empty());
}

#[tokio::test]
async fn stored_statuses_are_unavailable_without_metadata() {
    let harness = Harness::disabled();
    let error = harness
        .service
        .stored_statuses(vec!["game".into()])
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Unavailable);
}
