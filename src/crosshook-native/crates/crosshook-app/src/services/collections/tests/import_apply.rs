//! `CollectionsService::apply_import`: the reviewed preset becomes a collection,
//! answers are checked against the preview, and a failed write rolls back.

use std::path::PathBuf;

use crosshook_core::profile::{
    CollectionDefaultsSection, CollectionImportPreview, CollectionPresetAmbiguousEntry,
    CollectionPresetManifest, CollectionPresetMatchCandidate, CollectionPresetMatchedEntry,
    CollectionPresetProfileDescriptor,
};

use super::helpers::Harness;
use crate::services::collections::ImportApply;
use crate::AppErrorKind;

fn descriptor(game: &str) -> CollectionPresetProfileDescriptor {
    CollectionPresetProfileDescriptor {
        steam_app_id: "1".into(),
        game_name: game.into(),
        trainer_community_trainer_sha256: String::new(),
    }
}

fn candidate(name: &str) -> CollectionPresetMatchCandidate {
    CollectionPresetMatchCandidate {
        profile_name: name.into(),
        game_name: name.into(),
        steam_app_id: "1".into(),
    }
}

/// A preview with `alpha` matched, one ambiguous entry between `beta` and
/// `gamma`, and defaults that set a method and an env var.
fn preview() -> CollectionImportPreview {
    let mut defaults = CollectionDefaultsSection {
        method: Some("proton_run".into()),
        ..CollectionDefaultsSection::default()
    };
    defaults
        .custom_env_vars
        .insert("DXVK_HUD".into(), "fps".into());
    defaults
        .extra
        .insert("future".into(), toml::Value::String("x".into()));
    CollectionImportPreview {
        source_path: PathBuf::from("/import/preset.toml"),
        manifest: CollectionPresetManifest {
            schema_version: "1".into(),
            name: "Imported".into(),
            description: Some("from a file".into()),
            defaults: Some(defaults),
            profiles: Vec::new(),
        },
        matched: vec![CollectionPresetMatchedEntry {
            descriptor: descriptor("Alpha"),
            local_profile_name: "alpha".into(),
        }],
        ambiguous: vec![CollectionPresetAmbiguousEntry {
            descriptor: descriptor("Twin"),
            candidates: vec![candidate("beta"), candidate("gamma")],
        }],
        unmatched: vec![descriptor("Missing")],
    }
}

fn harness() -> Harness {
    let h = Harness::new();
    for name in ["alpha", "beta", "gamma"] {
        h.register_named(name);
    }
    h
}

fn answers(name: &str, pick: Option<&str>) -> ImportApply {
    ImportApply {
        name: name.into(),
        description: Some("  edited  ".into()),
        resolutions: vec![pick.map(str::to_owned)],
    }
}

#[tokio::test]
async fn a_reviewed_preset_becomes_a_collection() {
    let h = harness();
    let id = h
        .service
        .apply_import(preview(), answers(" Imported ", Some("gamma")))
        .await
        .unwrap();

    let row = h
        .service
        .list()
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.collection_id == id)
        .expect("the new collection");
    assert_eq!(row.name, "Imported");
    assert_eq!(row.description.as_deref(), Some("edited"));
    let mut members = h.service.list_profiles(id.clone()).await.unwrap();
    members.sort();
    assert_eq!(members, ["alpha", "gamma"]);
    let stored = h.metadata.get_collection_defaults(&id).unwrap().unwrap();
    assert_eq!(stored.method.as_deref(), Some("proton_run"));
    assert_eq!(
        stored.custom_env_vars.get("DXVK_HUD").map(String::as_str),
        Some("fps")
    );
    assert!(
        stored.extra.is_empty(),
        "unknown keys from a file are not stored"
    );
}

#[tokio::test]
async fn a_skipped_entry_adds_nobody() {
    let h = harness();
    let id = h
        .service
        .apply_import(preview(), answers("Imported", None))
        .await
        .unwrap();
    assert_eq!(h.service.list_profiles(id).await.unwrap(), ["alpha"]);
}

#[tokio::test]
async fn bad_answers_write_nothing() {
    let h = harness();
    let cases = [
        (
            answers("Imported", Some("delta")),
            AppErrorKind::Validation {
                field: "resolutions",
            },
        ),
        (
            ImportApply {
                resolutions: Vec::new(),
                ..answers("Imported", None)
            },
            AppErrorKind::Validation {
                field: "resolutions",
            },
        ),
        (
            answers("   ", None),
            AppErrorKind::Validation { field: "name" },
        ),
    ];
    for (apply, kind) in cases {
        let err = h.service.apply_import(preview(), apply).await.unwrap_err();
        assert_eq!(err.kind(), kind);
    }
    assert!(h.service.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_taken_name_conflicts_ignoring_case() {
    let h = harness();
    h.service.create("IMPORTED".into()).await.unwrap();
    let err = h
        .service
        .apply_import(preview(), answers("imported", None))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), AppErrorKind::Conflict);
    assert_eq!(h.service.list().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_member_write_rolls_the_collection_back() {
    let h = Harness::new();
    // `alpha` is matched but has no metadata row, so adding it fails.
    h.register_named("beta");
    let err = h
        .service
        .apply_import(preview(), answers("Imported", Some("beta")))
        .await
        .unwrap_err();
    assert!(
        !err.message().contains("rollback also failed"),
        "{}",
        err.message()
    );
    assert!(h.service.list().await.unwrap().is_empty(), "rolled back");
}

#[tokio::test]
async fn a_disabled_store_is_unavailable() {
    let h = Harness::disabled();
    let err = h
        .service
        .apply_import(preview(), answers("Imported", None))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), AppErrorKind::Unavailable);
}
