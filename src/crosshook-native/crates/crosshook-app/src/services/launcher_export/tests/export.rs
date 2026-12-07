//! `LauncherExportService` tests: export slice.

use std::fs;
use std::os::unix::fs::symlink;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use crosshook_core::settings::UmuPreference;

use super::helpers::{mode_of, Harness, Metadata};
use crate::services::profiles::ProfileWriter;
use crate::{AppErrorKind, EventBus};

#[tokio::test]
async fn validate_accepts_a_valid_request_and_rejects_an_invalid_one() {
    let harness = Harness::new(Metadata::Enabled);
    harness
        .service
        .validate(harness.request("Valid"))
        .await
        .expect("valid request");

    let mut bad = harness.request("Bad");
    bad.method = "native".to_string();
    let error = harness.service.validate(bad).await.unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Validation { field: "request" });
    assert!(error
        .message()
        .contains("only supports steam_applaunch and proton_run"));
}

#[tokio::test]
async fn export_writes_files_with_modes_and_observes_metadata() {
    let harness = Harness::new(Metadata::Enabled);
    let result = harness
        .service
        .export(harness.request("Mode Check"))
        .await
        .unwrap();

    assert_eq!(result.launcher_slug, "mode-check");
    assert_eq!(mode_of(&harness.script_path("mode-check")), 0o700);
    assert_eq!(mode_of(&harness.desktop_path("mode-check")), 0o644);
    assert_eq!(harness.launcher_rows("mode-check", "aligned"), 1);
}

#[test]
fn export_yields_while_blocking_pool_is_gated() {
    let harness = Harness::new(Metadata::Enabled);
    let service = harness.service.clone();
    let request = harness.request("Gated Export");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let gate = runtime.spawn_blocking(move || {
        entered_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    entered_rx.recv().unwrap();
    let release = Arc::new(Mutex::new(Some(release_tx)));
    let unblock = release.clone();
    let (done_tx, done_rx) = mpsc::channel();
    // Watchdog only releases the gate if the executor stops making progress;
    // no sleeps or runtime timers are needed to detect a synchronous regression.
    let watchdog = std::thread::spawn(move || {
        if done_rx.recv_timeout(Duration::from_secs(5)).is_err() {
            if let Some(sender) = unblock.lock().unwrap().take() {
                let _ = sender.send(());
            }
        }
    });
    runtime.block_on(async {
        let export = tokio::spawn(async move { service.export(request).await });
        tokio::task::yield_now().await;
        let queued_on_blocking_pool = !export.is_finished();
        if let Some(sender) = release.lock().unwrap().take() {
            sender.send(()).unwrap();
        }
        done_tx.send(()).unwrap();
        gate.await.unwrap();
        let result = export.await.unwrap().unwrap();
        assert!(
            queued_on_blocking_pool,
            "export ran synchronously on the caller thread"
        );
        assert_eq!(result.launcher_slug, "gated-export");
    });
    watchdog.join().unwrap();
    assert!(harness.script_path("gated-export").is_file());
    assert!(harness.desktop_path("gated-export").is_file());
}

#[tokio::test]
async fn export_succeeds_when_metadata_is_disabled() {
    let harness = Harness::new(Metadata::Disabled);
    let result = harness
        .service
        .export(harness.request("No Db"))
        .await
        .unwrap();
    assert!(harness.script_path(&result.launcher_slug).is_file());
    assert!(harness.desktop_path(&result.launcher_slug).is_file());
}

#[tokio::test]
async fn export_rejects_invalid_requests_without_writing() {
    let harness = Harness::new(Metadata::Enabled);
    let mut request = harness.request("Invalid");
    request.prefix_path = String::new();

    let error = harness.service.export(request).await.unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Validation { field: "request" });
    assert_eq!(
        error.message(),
        "External launcher export requires a prefix path."
    );
    assert!(!harness.launchers_dir().exists());
}

#[tokio::test]
async fn check_exists_reports_files_and_staleness() {
    let harness = Harness::new(Metadata::Enabled);
    let request = harness.request("Check Me");

    let before = harness.service.check_exists(request.clone()).await.unwrap();
    assert!(!before.script_exists && !before.desktop_entry_exists && !before.is_stale);

    harness.service.export(request.clone()).await.unwrap();
    let after = harness.service.check_exists(request.clone()).await.unwrap();
    assert!(after.script_exists && after.desktop_entry_exists);
    assert!(!after.is_stale);
    assert_eq!(after.launcher_slug, "check-me");

    let mut changed = request;
    changed.network_isolation = true;
    let stale = harness.service.check_exists(changed).await.unwrap();
    assert!(stale.is_stale, "regenerated script differs");
}

#[tokio::test]
async fn check_for_profile_reports_missing_profile_and_native_default() {
    let harness = Harness::new(Metadata::Enabled);
    let missing = harness
        .service
        .check_for_profile("Nope".to_string())
        .await
        .unwrap_err();
    assert_eq!(missing.kind(), AppErrorKind::NotFound);

    let mut native = harness.save_profile("Native", "Native Launcher");
    native.launch.method = "native".to_string();
    harness.profiles.save("Native", &native).unwrap();
    let info = harness
        .service
        .check_for_profile("Native".to_string())
        .await
        .unwrap();
    assert_eq!(info, Default::default());
}

#[tokio::test]
async fn launcher_named_after_the_game_can_be_detected_as_stale_and_reexported() {
    let harness = Harness::new(Metadata::Enabled);
    let mut profile = harness.save_profile("Game Name", "Different Trainer");
    profile.steam.launcher.display_name.clear();
    profile.launch.trainer_gamescope.enabled = true;
    profile.launch.trainer_gamescope.output_width = Some(1280);
    harness.profiles.save("Game Name", &profile).unwrap();

    let launcher = harness
        .service
        .profile_launcher_for_export("Game Name".into(), None, String::new(), harness.home_str())
        .await
        .unwrap()
        .unwrap();
    let exported = harness.service.export(launcher.request).await.unwrap();
    assert_eq!(exported.launcher_slug, "game-name");

    let listed = harness
        .service
        .list(harness.home_str(), String::new())
        .await;
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].is_stale);

    profile.launch.trainer_gamescope.output_width = Some(1920);
    harness.profiles.save("Game Name", &profile).unwrap();
    let listed = harness
        .service
        .list(harness.home_str(), String::new())
        .await;
    assert_eq!(listed[0].launcher_slug, "game-name");
    assert!(listed[0].is_stale);

    let reexported = harness
        .service
        .reexport_by_slug(
            exported.launcher_slug.clone(),
            harness.home_str(),
            String::new(),
        )
        .await
        .unwrap();
    assert_eq!(reexported.launcher_slug, exported.launcher_slug);
    let listed = harness
        .service
        .list(harness.home_str(), String::new())
        .await;
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].is_stale);
}

#[tokio::test]
async fn launcher_reexport_by_slug_matches_panel_for_padded_profile_fields() {
    let harness = Harness::new(Metadata::Enabled);
    for method in ["steam_applaunch", "proton_run"] {
        let mut profile = harness.save_profile(method, method);
        profile.launch.method = method.to_owned();
        profile.trainer.path = format!(" {} ", profile.trainer.path);
        profile.steam.compatdata_path = " /fake/steam-prefix ".to_owned();
        profile.steam.proton_path = " /fake/steam-proton/proton ".to_owned();
        profile.runtime.prefix_path = " /fake/runtime-prefix ".to_owned();
        profile.runtime.proton_path = " /fake/runtime-proton/proton ".to_owned();
        harness.profiles.save(method, &profile).unwrap();

        let panel = harness
            .service
            .profile_launcher_for_export(method.into(), None, String::new(), harness.home_str())
            .await
            .unwrap()
            .unwrap();
        let exported = harness.service.export(panel.request).await.unwrap();
        let script = fs::read(&exported.script_path).unwrap();
        let desktop_entry = fs::read(&exported.desktop_entry_path).unwrap();
        let listed = harness
            .service
            .list(harness.home_str(), String::new())
            .await
            .into_iter()
            .find(|launcher| launcher.launcher_slug == exported.launcher_slug)
            .unwrap();

        let reexported = harness
            .service
            .reexport_by_slug(exported.launcher_slug, harness.home_str(), String::new())
            .await
            .unwrap();
        assert_eq!(reexported.script_path, exported.script_path);
        assert_eq!(reexported.desktop_entry_path, exported.desktop_entry_path);
        assert!(
            fs::read(&reexported.script_path).unwrap() == script,
            "{method}: re-export changed the script bytes"
        );
        assert_eq!(
            fs::read(&reexported.desktop_entry_path).unwrap(),
            desktop_entry
        );
        assert!(!listed.is_stale, "{method}: panel export was marked stale");
    }
}

#[tokio::test]
async fn delete_removes_watermarked_files_and_tombstones_metadata() {
    let harness = Harness::new(Metadata::Enabled);
    let request = harness.request("Delete Me");
    harness.service.export(request.clone()).await.unwrap();

    let result = harness
        .service
        .delete(
            request.launcher_name.clone(),
            request.steam_app_id.clone(),
            request.trainer_path.clone(),
            harness.home_str(),
            String::new(),
        )
        .await
        .unwrap();

    assert!(result.script_deleted && result.desktop_entry_deleted);
    assert!(!harness.script_path("delete-me").exists());
    assert_eq!(harness.launcher_rows("delete-me", "missing"), 1);
}

#[tokio::test]
async fn delete_by_slug_skips_unwatermarked_and_symlinked_files() {
    let harness = Harness::new(Metadata::Enabled);
    fs::create_dir_all(harness.launchers_dir()).unwrap();
    fs::create_dir_all(harness.applications_dir()).unwrap();
    fs::write(harness.script_path("foreign"), "#!/bin/sh\necho mine\n").unwrap();
    let target = harness.home.join("precious.desktop");
    fs::write(&target, "[Desktop Entry]\n").unwrap();
    symlink(&target, harness.desktop_path("foreign")).unwrap();

    let result = harness
        .service
        .delete_by_slug("foreign".to_string(), harness.home_str(), String::new())
        .await
        .unwrap();

    assert!(!result.script_deleted && !result.desktop_entry_deleted);
    assert!(result.script_skipped_reason.is_some());
    assert!(result.desktop_entry_skipped_reason.is_some());
    assert!(harness.script_path("foreign").exists());
    assert!(target.exists());
}

#[tokio::test]
async fn delete_by_slug_observes_with_the_raw_slug() {
    let harness = Harness::new(Metadata::Enabled);
    let result = harness
        .service
        .export(harness.request("Raw Slug"))
        .await
        .unwrap();
    assert_eq!(harness.launcher_rows(&result.launcher_slug, "aligned"), 1);

    harness
        .service
        .delete_by_slug(
            result.launcher_slug.clone(),
            harness.home_str(),
            String::new(),
        )
        .await
        .unwrap();
    assert_eq!(harness.launcher_rows(&result.launcher_slug, "missing"), 1);
}

/// Saves `Alpha` with umu and runtime fields of its own, exports its launcher
/// and renames it to `Beta` through `ProfileWriter`, which makes the launcher
/// name follow the profile (its launcher cleanup is covered by the profiles
/// lifecycle tests).
async fn renamed_profile_with_umu_fields(harness: &Harness) -> String {
    let mut profile = harness.save_profile("Alpha", "Alpha");
    profile.steam.app_id = String::new();
    profile.runtime.steam_app_id = "777".to_string();
    profile.runtime.umu_game_id = "umu-424242".to_string();
    profile.runtime.umu_preference = Some(UmuPreference::Umu);
    harness.profiles.save("Alpha", &profile).unwrap();
    let launcher = harness
        .service
        .profile_launcher_for_export("Alpha".to_string(), None, String::new(), harness.home_str())
        .await
        .unwrap()
        .expect("proton_run exports");
    harness.service.export(launcher.request).await.unwrap();

    let writer = ProfileWriter::new(
        harness.profiles.clone(),
        harness.metadata.clone(),
        harness.settings.clone(),
        EventBus::default(),
    );
    writer
        .rename("Alpha".to_string(), "Beta".to_string())
        .await
        .unwrap();
    "beta".to_string()
}

/// The umu and runtime fields of `Alpha` in the launcher written for `slug`.
fn assert_keeps_umu_and_runtime_fields(harness: &Harness, slug: &str) {
    let script = fs::read_to_string(harness.script_path(slug)).unwrap();
    assert!(script.contains("export GAMEID='umu-424242'"), "{script}");
    assert!(script.contains("umu preference requested"), "{script}");
    assert!(script.contains("export SteamAppId='777'"), "{script}");
    let desktop = fs::read_to_string(harness.desktop_path(slug)).unwrap();
    assert!(desktop.contains("Name=Beta - Trainer"), "{desktop}");
}

/// YAN-1678: re-exporting a renamed profile from the export panel keeps its
/// umu preference and runtime fields (umu GAMEID, runtime Steam App ID).
#[tokio::test]
async fn renamed_profile_panel_export_keeps_umu_and_runtime_fields() {
    let harness = Harness::new(Metadata::Enabled);
    let slug = renamed_profile_with_umu_fields(&harness).await;

    let launcher = harness
        .service
        .profile_launcher_for_export("Beta".to_string(), None, String::new(), harness.home_str())
        .await
        .unwrap()
        .expect("proton_run exports");
    let exported = harness.service.export(launcher.request).await.unwrap();

    assert_eq!(exported.launcher_slug, slug);
    assert_keeps_umu_and_runtime_fields(&harness, &slug);
}

/// YAN-1678: re-export by slug of a renamed profile's launcher keeps them too.
#[tokio::test]
async fn renamed_profile_reexport_by_slug_keeps_umu_and_runtime_fields() {
    let harness = Harness::new(Metadata::Enabled);
    let slug = renamed_profile_with_umu_fields(&harness).await;

    let reexported = harness
        .service
        .reexport_by_slug(slug.clone(), harness.home_str(), String::new())
        .await
        .unwrap();

    assert_eq!(reexported.launcher_slug, slug);
    assert_keeps_umu_and_runtime_fields(&harness, &slug);
}
