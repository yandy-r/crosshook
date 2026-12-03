//! `CollectionsService::export_to_file`: the native export through the
//! checked writer publishes the same bytes as the Classic export.

use std::fs;

use crosshook_core::profile::{CollectionDefaultsSection, GameProfile};

use super::helpers::Harness;
use crate::AppErrorKind;

fn action_collection(h: &Harness) -> String {
    let mut profile = GameProfile::default();
    profile.game.name = "Elden Ring".to_string();
    profile.steam.app_id = "1245620".to_string();
    h.register_profile("elden-ring", &profile);
    let defaults = CollectionDefaultsSection {
        method: Some("proton_run".to_string()),
        ..CollectionDefaultsSection::default()
    };
    let id = h.collection_with_defaults("Action", &defaults);
    h.metadata
        .add_profile_to_collection(&id, "elden-ring")
        .unwrap();
    id
}

#[tokio::test]
async fn the_file_matches_the_classic_export_byte_for_byte() {
    let h = Harness::new();
    let id = action_collection(&h);
    fs::create_dir_all(h.path("out")).unwrap();

    let classic = h.path("out/classic.crosshook-collection.toml");
    h.service
        .export_to_toml(id.clone(), classic.to_string_lossy().into_owned())
        .await
        .unwrap();
    let native = h.path("out/native.crosshook-collection.toml");
    let written = h
        .service
        .export_to_file(id, native.clone(), false)
        .await
        .unwrap();

    assert_eq!(written, native);
    assert_eq!(fs::read(&native).unwrap(), fs::read(&classic).unwrap());
}

#[tokio::test]
async fn an_existing_file_needs_the_choosers_permission() {
    let h = Harness::new();
    let id = action_collection(&h);
    fs::create_dir_all(h.path("out")).unwrap();
    let target = h.path("out/taken.toml");
    fs::write(&target, "keep").unwrap();

    let err = h
        .service
        .export_to_file(id.clone(), target.clone(), false)
        .await
        .unwrap_err();
    assert_eq!(err.kind(), AppErrorKind::Conflict);
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");

    h.service
        .export_to_file(id, target.clone(), true)
        .await
        .unwrap();
    assert!(fs::read_to_string(&target)
        .unwrap()
        .starts_with("# CrossHook collection preset"));
}

#[tokio::test]
async fn unsafe_targets_are_refused_before_anything_is_written() {
    let h = Harness::new();
    let id = action_collection(&h);
    fs::create_dir_all(h.path("out")).unwrap();
    for target in [
        h.path("profiles/planted.toml"),
        h.path("out/preset.json"),
        "relative.toml".into(),
    ] {
        let err = h
            .service
            .export_to_file(id.clone(), target.clone(), true)
            .await
            .unwrap_err();
        assert_eq!(
            err.kind(),
            AppErrorKind::Validation { field: "path" },
            "{}",
            target.display()
        );
        assert!(!target.exists() || target.is_relative());
    }
}

#[tokio::test]
async fn no_folder_is_created_and_unknown_ids_fail() {
    let h = Harness::new();
    let id = action_collection(&h);
    let missing = h.path("nowhere/preset.toml");
    assert!(h
        .service
        .export_to_file(id, missing.clone(), false)
        .await
        .is_err());
    assert!(!h.path("nowhere").exists());

    fs::create_dir_all(h.path("out")).unwrap();
    let err = h
        .service
        .export_to_file("   ".into(), h.path("out/x.toml"), false)
        .await
        .unwrap_err();
    assert_eq!(
        err.kind(),
        AppErrorKind::Validation {
            field: "collection_id"
        }
    );
}

#[tokio::test]
async fn a_disabled_store_is_unavailable() {
    let h = Harness::disabled();
    let err = h
        .service
        .export_to_file("id".into(), h.path("x.toml"), false)
        .await
        .unwrap_err();
    assert_eq!(err.kind(), AppErrorKind::Unavailable);
}
