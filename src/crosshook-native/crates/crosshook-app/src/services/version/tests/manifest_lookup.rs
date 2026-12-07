//! Characterization tests for how `check_status` picks the Steam app manifest
//! across several libraries (YAN-1680): libraries are searched in discovery
//! order, the first regular `appmanifest_<App ID>.acf` wins, and a manifest
//! that fails to parse is not skipped in favour of a later library.

use std::fs;

use super::helpers::{manifest_body, Harness};

#[tokio::test]
async fn check_status_reads_the_manifest_from_a_later_library() {
    let harness = Harness::new();
    harness.registered_profile("game");
    let library = harness.add_library("library2");
    harness.write_manifest_in(&library, &manifest_body("200", 4));

    let result = harness.service.check_status("game".into()).await.unwrap();
    assert_eq!(result.current_build_id.as_deref(), Some("200"));
    assert!(!result.update_in_progress);
}

#[tokio::test]
async fn check_status_prefers_the_first_library_with_the_manifest() {
    let harness = Harness::new();
    harness.registered_profile("game");
    harness.write_manifest("100", 4);
    let library = harness.add_library("library2");
    harness.write_manifest_in(&library, &manifest_body("200", 2));

    let result = harness.service.check_status("game".into()).await.unwrap();
    assert_eq!(result.current_build_id.as_deref(), Some("100"));
    assert!(!result.update_in_progress);
}

#[tokio::test]
async fn check_status_does_not_fall_through_past_a_malformed_manifest() {
    let harness = Harness::new();
    harness.registered_profile("game");
    // Non-numeric build ids are rejected by `parse_manifest_full`.
    harness.write_manifest_in(&harness.steam_root, &manifest_body("abc", 4));
    let library = harness.add_library("library2");
    harness.write_manifest_in(&library, &manifest_body("200", 4));

    let result = harness.service.check_status("game".into()).await.unwrap();
    assert_eq!(result.current_build_id, None);
    assert!(!result.update_in_progress);
}

#[tokio::test]
async fn check_status_skips_a_directory_named_like_the_manifest() {
    let harness = Harness::new();
    harness.registered_profile("game");
    fs::create_dir_all(harness.steam_root.join("steamapps/appmanifest_12345.acf")).unwrap();
    let library = harness.add_library("library2");
    harness.write_manifest_in(&library, &manifest_body("200", 4));

    let result = harness.service.check_status("game".into()).await.unwrap();
    assert_eq!(result.current_build_id.as_deref(), Some("200"));
}

#[tokio::test]
async fn check_status_trims_the_profile_app_id() {
    let harness = Harness::new();
    let mut profile = harness.save_profile("game");
    profile.steam.app_id = "  12345  ".to_string();
    harness.profiles.save("game", &profile).unwrap();
    harness.write_manifest("100", 4);

    let result = harness.service.check_status("game".into()).await.unwrap();
    assert_eq!(result.current_build_id.as_deref(), Some("100"));
}
