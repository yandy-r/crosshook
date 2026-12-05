//! Settings-load failure policy (see the `settings` module docs): checks and
//! the panel's load and preview fall back to `Auto`; every path that writes a
//! launcher file fails with the settings error and writes nothing.

use std::fs;

use crosshook_core::settings::UmuPreference;

use super::helpers::{Harness, Metadata};
use crate::AppErrorKind;

const SETTINGS_ERROR: AppErrorKind = AppErrorKind::Validation { field: "settings" };

/// Saves profile `Alpha`, exports its launcher the way the panel does and
/// corrupts the settings.
async fn exported_alpha_with_broken_settings(harness: &Harness) -> String {
    harness.save_profile("Alpha", "Alpha Launcher");
    let launcher = harness
        .service
        .profile_launcher_for_export("Alpha".to_string(), None, String::new(), harness.home_str())
        .await
        .unwrap()
        .expect("proton_run exports");
    let result = harness.service.export(launcher.request).await.unwrap();
    harness.corrupt_settings();
    result.launcher_slug
}

#[tokio::test]
async fn check_for_profile_falls_back_to_auto_on_settings_error() {
    let harness = Harness::new(Metadata::Enabled);
    let slug = exported_alpha_with_broken_settings(&harness).await;

    let info = harness
        .service
        .check_for_profile("Alpha".to_string())
        .await
        .expect("a read-only check survives a settings failure");
    assert_eq!(info.launcher_slug, slug);
}

#[tokio::test]
async fn list_stale_detection_falls_back_to_auto_on_settings_error() {
    let harness = Harness::new(Metadata::Enabled);
    let slug = exported_alpha_with_broken_settings(&harness).await;

    let launchers = harness
        .service
        .list(harness.home_str(), String::new())
        .await;
    let alpha = launchers
        .iter()
        .find(|launcher| launcher.launcher_slug == slug)
        .expect("listed");
    assert!(!alpha.is_stale, "an Auto export compared against Auto");
}

#[tokio::test]
async fn profile_launcher_load_falls_back_to_auto_on_settings_error() {
    let harness = Harness::new(Metadata::Enabled);
    harness.save_profile("Alpha", "Alpha Launcher");
    harness.corrupt_settings();

    let launcher = harness
        .service
        .profile_launcher("Alpha".to_string(), None, String::new(), harness.home_str())
        .await
        .unwrap()
        .expect("proton_run exports");
    assert_eq!(launcher.request.umu_preference, UmuPreference::Auto);
}

#[tokio::test]
async fn profile_launcher_for_export_fails_on_settings_error() {
    let harness = Harness::new(Metadata::Enabled);
    harness.save_profile("Alpha", "Alpha Launcher");
    harness.corrupt_settings();

    let error = harness
        .service
        .profile_launcher_for_export("Alpha".to_string(), None, String::new(), harness.home_str())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), SETTINGS_ERROR);
    assert!(!harness.launchers_dir().exists());
}

#[tokio::test]
async fn reexport_by_slug_fails_on_settings_error_and_keeps_the_launcher() {
    let harness = Harness::new(Metadata::Enabled);
    let slug = exported_alpha_with_broken_settings(&harness).await;
    let before = fs::read_to_string(harness.script_path(&slug)).unwrap();

    let error = harness
        .service
        .reexport_by_slug(slug.clone(), harness.home_str(), String::new())
        .await
        .unwrap_err();
    assert_eq!(
        error.kind(),
        SETTINGS_ERROR,
        "no slug match on a guessed default"
    );
    assert_eq!(
        fs::read_to_string(harness.script_path(&slug)).unwrap(),
        before
    );
}

#[tokio::test]
async fn reexport_by_slug_uses_the_saved_global_umu_preference() {
    let harness = Harness::new(Metadata::Enabled);
    harness.save_profile("Alpha", "Alpha Launcher");
    let mut settings = harness.settings.load().unwrap();
    settings.umu_preference = UmuPreference::Proton;
    harness.settings.save(&settings).unwrap();

    let result = harness
        .service
        .reexport_by_slug(
            "alpha-launcher".to_string(),
            harness.home_str(),
            String::new(),
        )
        .await
        .unwrap();
    let script = fs::read_to_string(result.script_path).unwrap();
    assert!(
        !script.contains("umu-run"),
        "global Proton preference honoured"
    );
}
