use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use crosshook_core::profile::import_community_profile;

use super::helpers::{write_manifest, Harness};
use crate::AppErrorKind;

const TRAINER_HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn write_metadata_hash(path: &Path) {
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    json["metadata"]["trainer_sha256"] = format!(" {TRAINER_HASH} ").into();
    fs::write(path, serde_json::to_vec(&json).unwrap()).unwrap();
}

#[tokio::test]
async fn catalog_review_rejects_non_direct_paths_and_rechecks_the_subscription_before_save() {
    let app = Harness::new();
    let workspace = app.subscribe_workspace("https://example.invalid/catalog.git");
    let manifest = workspace.join("game.json");
    write_manifest(&manifest, "Review Game");
    fs::create_dir_all(workspace.join("child")).unwrap();
    let alias = workspace.join("alias.json");
    symlink(&manifest, &alias).unwrap();

    for path in [workspace.join("child/../game.json"), alias] {
        match app.service.prepare_catalog_review(path).await {
            Ok(_) => panic!("the catalog accepted an indirect path"),
            Err(error) => {
                assert_eq!(error.kind(), AppErrorKind::Validation { field: "path" });
            }
        }
    }

    let review = app.service.prepare_catalog_review(manifest).await.unwrap();
    let profile = review.preview().profile.clone();
    app.set_taps(vec![]);
    let error = app
        .service
        .save_reviewed_import(review, "Review Game".into(), profile)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Validation { field: "path" });
    assert!(!app.profiles.profile_exists("Review Game"));
}

#[tokio::test]
async fn reviewed_import_writes_the_same_toml_as_classic_save() {
    assert_classic_twin(false).await;
    assert_classic_twin(true).await;
}

#[tokio::test]
async fn reviewed_import_saves_a_trainer_hash_from_manifest_metadata() {
    let app = Harness::new();
    let path = app.root.path().join("trainer.json");
    write_manifest(&path, "Review Game");
    write_metadata_hash(&path);
    let review = app.service.prepare_file_review(path).await.unwrap();
    let profile = review.preview().profile.clone();
    assert!(profile.trainer.community_trainer_sha256.is_empty());

    app.service
        .save_reviewed_import(review, "review-game".into(), profile)
        .await
        .unwrap();
    let imported = app.profiles.load("review-game").unwrap();
    assert_eq!(imported.trainer.community_trainer_sha256, TRAINER_HASH);
}

#[tokio::test]
async fn reviewed_import_discards_custom_launch_environment_for_both_sources() {
    for from_catalog in [false, true] {
        let app = Harness::new();
        let folder = if from_catalog {
            app.subscribe_workspace("https://example.invalid/catalog.git")
        } else {
            app.root.path().to_path_buf()
        };
        let path = folder.join("profile.json");
        write_manifest(&path, "Review Game");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        json["profile"]["launch"]["custom_env_vars"] =
            serde_json::json!({"COMMUNITY_FIXTURE": "source"});
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();

        let review = if from_catalog {
            app.service.prepare_catalog_review(path).await.unwrap()
        } else {
            app.service.prepare_file_review(path).await.unwrap()
        };
        let mut profile = review.preview().profile.clone();
        assert!(review.removed_launch_environment());
        assert!(profile.launch.custom_env_vars.is_empty());
        assert_eq!(
            review.preview().manifest.profile.launch.custom_env_vars["COMMUNITY_FIXTURE"],
            "source"
        );
        profile
            .launch
            .custom_env_vars
            .insert("REVIEW_FIXTURE".into(), "draft".into());
        app.service
            .save_reviewed_import(review, "review-game".into(), profile)
            .await
            .unwrap();
        let saved = app.profiles.load("review-game").unwrap();
        assert!(saved.launch.custom_env_vars.is_empty());
    }
}

async fn assert_classic_twin(metadata_hash: bool) {
    let native = Harness::new();
    let classic = Harness::new();
    let workspace = native.subscribe_workspace("https://example.invalid/catalog.git");
    let path = workspace.join("game.json");
    write_manifest(&path, "Fixture Game");
    if metadata_hash {
        write_metadata_hash(&path);
    }
    let review = native
        .service
        .prepare_catalog_review(path.clone())
        .await
        .unwrap();
    let mut classic_profile = if metadata_hash {
        // Start from the profile produced by the legacy importer, then send
        // the same edit through Classic's managed save.
        let staging = classic.root.path().join("legacy-import");
        import_community_profile(&path, &staging).unwrap().profile
    } else {
        classic.service.prepare_import(path).await.unwrap().profile
    };
    let name = "fixture-game";

    let mut edited = review.preview().profile.clone();
    edited.game.executable_path = "/games/fixture.exe".into();
    native
        .service
        .save_reviewed_import(review, name.into(), edited)
        .await
        .unwrap();

    classic_profile.game.executable_path = "/games/fixture.exe".into();
    classic
        .service
        .writer
        .save(name.into(), classic_profile)
        .await
        .unwrap();
    let bytes =
        |app: &Harness| fs::read(app.profiles.base_path.join(format!("{name}.toml"))).unwrap();
    assert_eq!(bytes(&native), bytes(&classic));
}
