use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use tempfile::tempdir;

use super::store::CommunityTapStore;
use super::tests::{commit_file, init_repo, rev_parse_head, runner};
use super::types::CommunityTapSubscription;

#[test]
fn tap_workspace_identity_distinguishes_legacy_slug_collisions_and_pins() {
    let root = tempdir().unwrap();
    let store = CommunityTapStore::with_base_path(root.path().to_owned());
    let first = CommunityTapSubscription {
        url: "https://example.invalid/my-tap.git".to_owned(),
        ..Default::default()
    };
    let colliding = CommunityTapSubscription {
        url: "https://example.invalid/my_tap.git".to_owned(),
        ..first.clone()
    };
    let first_pin = CommunityTapSubscription {
        pinned_commit: Some("0123456".to_owned()),
        ..first.clone()
    };
    let second_pin = CommunityTapSubscription {
        pinned_commit: Some("1234567".to_owned()),
        ..first.clone()
    };
    let paths: std::collections::HashSet<_> = [first, colliding, first_pin, second_pin]
        .iter()
        .map(|tap| store.resolve_workspace(tap).unwrap().local_path)
        .collect();
    assert_eq!(paths.len(), 4);
}

#[tokio::test]
async fn only_the_matching_pin_reuses_a_legacy_clone_and_hooks_stay_disabled() {
    let temp = tempdir().unwrap();
    let remote = temp.path().join("source-a");
    init_repo(&remote);
    commit_file(&remote, "revision.txt", "first", "First");
    let first = rev_parse_head(&remote);
    commit_file(&remote, "revision.txt", "second", "Second");
    let second = rev_parse_head(&remote);

    let root = temp.path().join("taps");
    fs::create_dir(&root).unwrap();
    let older = CommunityTapSubscription {
        url: remote.to_str().unwrap().into(),
        branch: Some("main".into()),
        pinned_commit: Some(first[..10].to_ascii_uppercase()),
        ..Default::default()
    };
    let newer = CommunityTapSubscription {
        pinned_commit: Some(second.clone()),
        ..older.clone()
    };
    let legacy = root.join(older.legacy_directory_name());
    assert!(Command::new("git")
        .args(["clone", "--branch", "main", "--single-branch", "--"])
        .arg(&remote)
        .arg(&legacy)
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git")
        .current_dir(&legacy)
        .args(["checkout", "--detach", &first])
        .status()
        .unwrap()
        .success());

    let hook = legacy.join(".git/hooks/post-checkout");
    fs::write(&hook, "#!/bin/sh\ntouch .git/hook-ran\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let store = CommunityTapStore::with_base_path(root);
    let matching_other_spelling = CommunityTapSubscription {
        pinned_commit: Some(first.to_owned()),
        ..older.clone()
    };
    assert_ne!(
        store.resolve_workspace(&older).unwrap().local_path,
        store
            .resolve_workspace(&matching_other_spelling)
            .unwrap()
            .local_path,
    );
    let colliding_remote = CommunityTapSubscription {
        url: remote.with_file_name("source_a").to_str().unwrap().into(),
        ..older.clone()
    };
    let resolved: Vec<_> = store
        .resolve_workspaces(&[
            colliding_remote,
            newer.clone(),
            older.clone(),
            matching_other_spelling,
            older.clone(),
        ])
        .into_iter()
        .map(Result::unwrap)
        .collect();
    assert_eq!(resolved[2].local_path, legacy);
    assert_ne!(resolved[0].local_path, legacy);
    assert_ne!(resolved[1].local_path, legacy);
    assert_ne!(resolved[3].local_path, legacy);
    assert_eq!(resolved[4].local_path, legacy);

    let results = store
        .sync_many_with_runner(&[newer, older], runner())
        .await
        .unwrap();
    assert_eq!(results[0].head_commit, second);
    assert_eq!(results[1].head_commit, first);
    assert_eq!(results[1].workspace.local_path, legacy);
    assert_eq!(
        fs::read_to_string(results[0].workspace.local_path.join("revision.txt")).unwrap(),
        "second"
    );
    assert_eq!(
        fs::read_to_string(legacy.join("revision.txt")).unwrap(),
        "first"
    );
    // A marker under .git survives the sync's worktree cleanup.
    assert!(!legacy.join(".git/hook-ran").exists());
}
