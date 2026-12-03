//! `CollectionsService::update_launch_defaults`: the inline editor's
//! read-modify-write keeps every field it does not edit.

use std::collections::BTreeMap;

use crosshook_core::profile::{CollectionDefaultsSection, GamescopeConfig};

use super::helpers::Harness;
use crate::services::collections::LaunchDefaultsEdit;
use crate::AppErrorKind;

fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[tokio::test]
async fn an_edit_replaces_its_fields_and_keeps_the_others() {
    let h = Harness::new();
    let mut seeded = CollectionDefaultsSection {
        method: Some("native".to_owned()),
        network_isolation: Some(true),
        custom_env_vars: env(&[("OLD", "1")]),
        gamescope: Some(GamescopeConfig {
            enabled: true,
            internal_width: Some(1280),
            ..GamescopeConfig::default()
        }),
        ..CollectionDefaultsSection::default()
    };
    seeded
        .extra
        .insert("future".to_owned(), toml::Value::String("keep".to_owned()));
    let id = h.collection_with_defaults("C", &seeded);

    let edit = LaunchDefaultsEdit {
        method: Some("  proton_run ".to_owned()),
        network_isolation: None,
        custom_env_vars: env(&[("DXVK_HUD", "fps")]),
    };
    h.service
        .update_launch_defaults(id.clone(), edit)
        .await
        .unwrap();

    let stored = h.metadata.get_collection_defaults(&id).unwrap().unwrap();
    assert_eq!(stored.method.as_deref(), Some("proton_run"), "trimmed");
    assert_eq!(stored.network_isolation, None, "cleared to inherit");
    assert_eq!(stored.custom_env_vars, env(&[("DXVK_HUD", "fps")]));
    assert_eq!(stored.gamescope, seeded.gamescope, "gamescope kept");
    assert_eq!(stored.extra, seeded.extra, "unknown keys kept");
}

#[tokio::test]
async fn an_empty_edit_clears_defaults_that_hold_nothing_else() {
    let h = Harness::new();
    let seeded = CollectionDefaultsSection {
        method: Some("native".to_owned()),
        ..CollectionDefaultsSection::default()
    };
    let id = h.collection_with_defaults("C", &seeded);

    let blank = LaunchDefaultsEdit {
        method: Some("   ".to_owned()),
        ..LaunchDefaultsEdit::default()
    };
    h.service
        .update_launch_defaults(id.clone(), blank)
        .await
        .unwrap();

    assert_eq!(h.metadata.get_collection_defaults(&id).unwrap(), None);
}

#[tokio::test]
async fn an_empty_edit_keeps_defaults_the_editor_does_not_show() {
    let h = Harness::new();
    let seeded = CollectionDefaultsSection {
        method: Some("native".to_owned()),
        gamescope: Some(GamescopeConfig::default()),
        ..CollectionDefaultsSection::default()
    };
    let id = h.collection_with_defaults("C", &seeded);

    h.service
        .update_launch_defaults(id.clone(), LaunchDefaultsEdit::default())
        .await
        .unwrap();

    let stored = h.metadata.get_collection_defaults(&id).unwrap().unwrap();
    assert_eq!(stored.method, None);
    assert_eq!(stored.gamescope, Some(GamescopeConfig::default()));
}

#[tokio::test]
async fn a_new_collection_gets_its_first_defaults() {
    let h = Harness::new();
    let id = h.metadata.create_collection("Fresh").unwrap();
    let edit = LaunchDefaultsEdit {
        network_isolation: Some(false),
        ..LaunchDefaultsEdit::default()
    };
    h.service
        .update_launch_defaults(id.clone(), edit)
        .await
        .unwrap();

    let stored = h.metadata.get_collection_defaults(&id).unwrap().unwrap();
    assert_eq!(stored.network_isolation, Some(false));
}

#[tokio::test]
async fn a_corrupt_row_fails_the_edit_and_stays() {
    let h = Harness::new();
    let id = h.metadata.create_collection("Broken").unwrap();
    h.corrupt_defaults(&id);

    let err = h
        .service
        .update_launch_defaults(id.clone(), LaunchDefaultsEdit::default())
        .await
        .unwrap_err();

    assert_ne!(err.kind(), AppErrorKind::Unavailable);
    assert!(
        h.metadata.get_collection_defaults(&id).is_err(),
        "row untouched"
    );
}

#[tokio::test]
async fn a_disabled_store_is_unavailable() {
    let h = Harness::disabled();
    let err = h
        .service
        .update_launch_defaults("any".to_owned(), LaunchDefaultsEdit::default())
        .await
        .unwrap_err();
    assert_eq!(err.kind(), AppErrorKind::Unavailable);
}
