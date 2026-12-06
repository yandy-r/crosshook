//! Preview vs. import authorization over real tempdir tap workspaces.

use std::fs;

use super::helpers::{write_manifest, Harness};
use crate::{AppErrorKind, AppEvent, ProfileChangeReason};

const URL: &str = "https://example.invalid/tap.git";

fn path_validation() -> AppErrorKind {
    AppErrorKind::Validation { field: "path" }
}

fn imported(names: &[&str]) -> Option<AppEvent> {
    Some(AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::Imported,
        names: names.iter().map(ToString::to_string).collect(),
        origin: None,
    })
}

#[tokio::test]
async fn classic_catalog_preview_is_read_only_and_import_matches_the_preview() {
    let mut harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let file = workspace.join("example.json");
    write_manifest(&file, "Example Game");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["profile"]["launch"]["custom_env_vars"] =
        serde_json::json!({"EXAMPLE_SETTING": "proposed value"});
    fs::write(&file, manifest.to_string()).unwrap();

    let preview = harness
        .service
        .prepare_catalog_import(file.clone())
        .await
        .unwrap();
    assert_eq!(
        preview.profile.launch.custom_env_vars["EXAMPLE_SETTING"],
        "proposed value"
    );
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);

    manifest["profile"]["launch"]["custom_env_vars"]["EXAMPLE_SETTING"] =
        serde_json::json!("updated value");
    fs::write(&file, manifest.to_string()).unwrap();
    let error = harness
        .service
        .import_profile_at_revision(file.clone(), preview.revision)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);

    let preview = harness
        .service
        .prepare_catalog_import(file.clone())
        .await
        .unwrap();
    let result = harness
        .service
        .import_profile_at_revision(file, preview.revision)
        .await
        .unwrap();
    let saved = harness.profiles.load(&result.profile_name).unwrap();
    assert_eq!(
        saved.launch.custom_env_vars,
        preview.profile.launch.custom_env_vars
    );
    assert_eq!(
        harness.next_event().await,
        imported(&[&result.profile_name])
    );
}

#[tokio::test]
async fn prepare_import_accepts_json_outside_any_tap() {
    let mut harness = Harness::new();
    harness.subscribe_workspace(URL);
    let outside = harness.root.path().join("downloads/shared.json");
    write_manifest(&outside, "Outside Game");

    let preview = harness
        .service
        .prepare_import(outside.clone())
        .await
        .unwrap();

    assert_eq!(preview.profile_name, "outside-game");
    assert_eq!(preview.source_path, outside.canonicalize().unwrap());
    assert_eq!(preview.manifest.metadata.game_name, "Outside Game");
    assert!(
        harness.profiles.list().unwrap().is_empty(),
        "preview must not write"
    );
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn prepare_import_accepts_json_without_any_subscribed_tap() {
    let harness = Harness::new();
    let file = harness.root.path().join("loose.JSON");
    write_manifest(&file, "Loose Game");

    let preview = harness.service.prepare_import(file).await.unwrap();

    assert_eq!(preview.profile_name, "loose-game");
}

#[tokio::test]
async fn prepare_import_rejects_non_regular_and_non_json_paths() {
    let harness = Harness::new();
    let directory = harness.root.path().join("dir.json");
    fs::create_dir_all(&directory).unwrap();
    let text = harness.root.path().join("manifest.txt");
    write_manifest(&text, "Text Game");
    let missing = harness.root.path().join("missing.json");

    let error = harness.service.prepare_import(directory).await.unwrap_err();
    assert_eq!(error.kind(), path_validation());
    let error = harness.service.prepare_import(text).await.unwrap_err();
    assert_eq!(error.kind(), path_validation());
    let error = harness.service.prepare_import(missing).await.unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::NotFound);
}

#[tokio::test]
async fn import_profile_rejects_json_outside_every_tap() {
    let mut harness = Harness::new();
    harness.subscribe_workspace(URL);
    let outside = harness.root.path().join("downloads/shared.json");
    write_manifest(&outside, "Outside Game");

    let error = harness.service.import_profile(outside).await.unwrap_err();

    assert_eq!(error.kind(), path_validation());
    assert_eq!(
        error.message(),
        "community profile path is not inside a known tap workspace"
    );
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_profile_rejects_json_when_no_tap_is_subscribed() {
    let mut harness = Harness::new();
    let file = harness.root.path().join("loose.json");
    write_manifest(&file, "Loose Game");

    let error = harness.service.import_profile(file).await.unwrap_err();

    assert_eq!(error.kind(), path_validation());
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_profile_rejects_traversal_even_when_it_ends_inside_a_tap() {
    let mut harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    write_manifest(
        &workspace.join("profiles/game/community-profile.json"),
        "Nested Game",
    );
    let outside = harness.root.path().join("outside/escape.json");
    write_manifest(&outside, "Escaped Game");

    let ends_outside = workspace.join("..").join("..").join("outside/escape.json");
    let ends_inside = workspace.join("profiles/../profiles/game/community-profile.json");

    for candidate in [ends_outside, ends_inside] {
        let error = harness.service.import_profile(candidate).await.unwrap_err();
        assert_eq!(error.kind(), path_validation());
    }
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_profile_imports_nested_tap_json_through_the_writer() {
    let mut harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let manifest_path = workspace.join("profiles/deep/game/community-profile.json");
    write_manifest(&manifest_path, "Nested Game");

    let result = harness
        .service
        .import_profile(manifest_path.clone())
        .await
        .unwrap();

    assert_eq!(result.profile_name, "nested-game");
    assert_eq!(result.source_path, manifest_path.canonicalize().unwrap());
    assert_eq!(result.manifest.metadata.game_name, "Nested Game");
    assert_eq!(harness.profiles.list().unwrap(), ["nested-game"]);
    assert!(harness.profiles.load("nested-game").is_ok());
    assert_eq!(harness.next_event().await, imported(&["nested-game"]));
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_profile_rejects_non_regular_and_non_json_paths_inside_a_tap() {
    let mut harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let directory = workspace.join("profiles/dir.json");
    fs::create_dir_all(&directory).unwrap();
    let text = workspace.join("profiles/manifest.txt");
    write_manifest(&text, "Text Game");
    let missing = workspace.join("profiles/missing.json");

    for candidate in [directory, text] {
        let error = harness.service.import_profile(candidate).await.unwrap_err();
        assert_eq!(error.kind(), path_validation());
    }
    let error = harness.service.import_profile(missing).await.unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::NotFound);
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[cfg(unix)]
#[tokio::test]
async fn import_profile_rejects_a_tap_symlink_that_leads_outside() {
    let mut harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let outside = harness.root.path().join("outside/secret.json");
    write_manifest(&outside, "Secret Game");
    let link = workspace.join("profiles/link.json");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, &link).unwrap();

    let error = harness.service.import_profile(link).await.unwrap_err();

    assert_eq!(error.kind(), path_validation());
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_accepts_a_relative_file_in_the_second_subscribed_workspace() {
    let mut harness = Harness::new();
    let first = super::helpers::tap(URL);
    let second = super::helpers::tap("https://example.invalid/second.git");
    harness.set_taps(vec![first.clone(), second.clone()]);
    fs::create_dir_all(harness.workspace_path(&first)).unwrap();
    let candidate = std::path::PathBuf::from("profiles/nested.json");
    write_manifest(
        &harness.workspace_path(&second).join(&candidate),
        "Second Game",
    );
    let result = harness.service.import_profile(candidate).await.unwrap();
    assert_eq!(result.profile_name, "second-game");
    assert_eq!(harness.next_event().await, imported(&["second-game"]));
}

#[tokio::test]
async fn export_uses_the_selected_destination_without_a_tap_restriction() {
    let harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let source = workspace.join("profile.json");
    write_manifest(&source, "Export Game");
    harness.service.import_profile(source).await.unwrap();
    let destination = harness.root.path().join("chosen/export.json");
    let result = harness
        .service
        .export_profile(" export-game ".into(), destination.to_str().unwrap().into())
        .await
        .unwrap();
    assert_eq!(result.profile_name, "export-game");
    assert_eq!(result.output_path, destination);
    assert!(result.output_path.is_file());
}

#[tokio::test]
async fn prepare_import_ignores_invalid_settings_and_subscriptions() {
    let harness = Harness::new();
    let file = harness.root.path().join("selected.json");
    write_manifest(&file, "Selected Game");
    harness.set_taps(vec![super::helpers::tap("file:///invalid-tap")]);
    assert_eq!(
        harness
            .service
            .prepare_import(file.clone())
            .await
            .unwrap()
            .profile_name,
        "selected-game"
    );

    fs::write(harness.settings.settings_path(), "invalid = [").unwrap();
    assert_eq!(
        harness
            .service
            .prepare_import(file.clone())
            .await
            .unwrap()
            .profile_name,
        "selected-game"
    );

    fs::remove_file(harness.settings.settings_path()).unwrap();
    fs::create_dir(harness.settings.settings_path()).unwrap();
    assert_eq!(
        harness
            .service
            .prepare_import(file)
            .await
            .unwrap()
            .profile_name,
        "selected-game"
    );
    assert!(harness.profiles.list().unwrap().is_empty());
}

#[tokio::test]
async fn invalid_stored_url_or_branch_fails_closed_for_listing_and_import() {
    let mut harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let file = workspace.join("profile.json");
    write_manifest(&file, "Valid Tap Game");
    let mut invalid_branch = super::helpers::tap(URL);
    invalid_branch.branch = Some("-flag".into());
    for invalid in [super::helpers::tap("file:///invalid-tap"), invalid_branch] {
        harness.set_taps(vec![super::helpers::tap(URL), invalid]);
        let before = harness.settings_bytes();
        let listing = harness.service.list_profiles().await.unwrap_err();
        let importing = harness
            .service
            .import_profile(file.clone())
            .await
            .unwrap_err();
        assert_eq!(listing.kind(), AppErrorKind::Validation { field: "tap" });
        assert_eq!(importing.kind(), listing.kind());
        assert_eq!(importing.message(), listing.message());
        assert_eq!(harness.settings_bytes(), before);
        assert!(harness.profiles.list().unwrap().is_empty());
        assert_eq!(harness.next_event().await, None);
    }
}

/// YAN-861: a community export carries the shareable profile only — never the
/// machine-local paths, the per-profile mods registry (`profile_mods`) or any
/// other metadata.
#[tokio::test]
async fn export_never_includes_machine_local_data() {
    use crosshook_core::mods::{ModCategory, ModProvenance, ProfileModInput};
    use crosshook_core::profile::GameProfile;

    let harness = Harness::new();
    let writer = crate::services::profiles::ProfileWriter::new(
        harness.profiles.clone(),
        harness.metadata.clone(),
        harness.settings.clone(),
        crate::EventBus::default(),
    );
    let mut profile = GameProfile::default();
    profile.game.name = "Local Game".into();
    profile.game.executable_path = "/home/deck/Games/LocalGame/game.exe".into();
    profile.trainer.path = "/home/deck/Trainers/secret-trainer.exe".into();
    profile.steam.app_id = "424242".into();
    profile.steam.compatdata_path =
        "/home/deck/.local/share/Steam/steamapps/compatdata/424242".into();
    profile.runtime.prefix_path = "/home/deck/Prefixes/local".into();
    writer.save("local-game".into(), profile).await.unwrap();
    let profile_id = harness
        .metadata
        .lookup_profile_id("local-game")
        .unwrap()
        .unwrap();
    harness
        .metadata
        .add_profile_mod(
            &profile_id,
            &ProfileModInput {
                name: "LocalOnlyModMarker".into(),
                category: ModCategory::Other,
                paths: vec!["/home/deck/Mods/LocalOnlyModMarker".into()],
                enabled: true,
                source_url: None,
                provenance: ModProvenance::Manual,
            },
        )
        .unwrap();
    let destination = harness.root.path().join("export/local-game.json");

    harness
        .service
        .export_profile("local-game".into(), destination.to_str().unwrap().into())
        .await
        .unwrap();

    let text = fs::read_to_string(&destination).unwrap();
    // The trainer display name (file stem) is shareable by design; its path is not.
    for local in ["/home/deck", "LocalOnlyModMarker", &profile_id] {
        assert!(!text.contains(local), "export leaks {local:?}:\n{text}");
    }
    assert!(text.contains("Local Game"));
}

/// YAN-861: the native export writes the same JSON atomically, and only to a
/// `.json` target outside CrossHook's folders (never over settings or a
/// profile, never into a FIFO).
#[tokio::test]
async fn export_file_matches_the_export_and_refuses_unsafe_targets() {
    let harness = Harness::new();
    let workspace = harness.subscribe_workspace(URL);
    let source = workspace.join("profile.json");
    write_manifest(&source, "File Game");
    harness.service.import_profile(source).await.unwrap();
    let out = harness.root.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let classic = out.join("classic.json");
    harness
        .service
        .export_profile("file-game".into(), classic.to_str().unwrap().into())
        .await
        .unwrap();

    let native = out.join("native.json");
    let written = harness
        .service
        .export_profile_file("file-game".into(), native.clone(), false)
        .await
        .unwrap();
    assert_eq!(written, native);
    assert_eq!(fs::read(&native).unwrap(), fs::read(&classic).unwrap());

    let settings = harness.settings.settings_path();
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "x = 1\n").unwrap();
    let fifo = out.join("pipe.json");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
    let in_settings_dir = settings.with_file_name("planted.json");
    for target in [
        in_settings_dir.clone(),
        harness.profiles.base_path.join("file-game.json"),
        fifo,
        out.join("wrong.toml"),
        std::path::PathBuf::from("relative.json"),
    ] {
        let error = harness
            .service
            .export_profile_file("file-game".into(), target.clone(), false)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), path_validation(), "{}", target.display());
    }
    assert!(!in_settings_dir.exists());
    assert_eq!(fs::read_to_string(&settings).unwrap(), "x = 1\n");
    let missing = harness
        .service
        .export_profile_file("file-game".into(), out.join("no/such/dir.json"), false)
        .await
        .unwrap_err();
    assert_eq!(missing.kind(), AppErrorKind::NotFound);
}
