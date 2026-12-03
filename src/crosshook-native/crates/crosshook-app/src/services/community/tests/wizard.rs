use std::fs;
use std::os::unix::fs::symlink;

use super::helpers::{write_manifest, Harness};
use crate::AppErrorKind;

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
    let native = Harness::new();
    let classic = Harness::new();
    let workspace = native.subscribe_workspace("https://example.invalid/catalog.git");
    let path = workspace.join("game.json");
    write_manifest(&path, "Fixture Game");
    let review = native
        .service
        .prepare_catalog_review(path.clone())
        .await
        .unwrap();
    let classic_preview = classic.service.prepare_import(path).await.unwrap();
    let name = "fixture-game";

    let mut edited = review.preview().profile.clone();
    edited.game.executable_path = "/games/fixture.exe".into();
    native
        .service
        .save_reviewed_import(review, name.into(), edited)
        .await
        .unwrap();

    let mut classic_profile = classic_preview.profile;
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
