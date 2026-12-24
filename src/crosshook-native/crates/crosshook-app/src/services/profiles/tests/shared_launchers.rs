//! Regression (YAN-1526, YAN-1582): a duplicate, or a profile whose launcher
//! name maps to the same slug, resolves to its source's exported
//! launcher files, so deleting or renaming either profile while the other
//! remains must keep them, and the delete preview must not list them.

use std::collections::HashSet;

use crosshook_core::export::LauncherInfo;

use super::helpers::{
    export_launcher, home, launcher_kept, launcher_removed, steam_profile, Harness, Metadata,
};
use crate::services::launcher_export::shared::{hide_shared_launcher, profile_launcher_paths};
use crate::services::profiles::launcher_cleanup::{
    cleanup_launchers_for_profile_delete, shared_launcher_paths, SHARED_LAUNCHER_REASON,
};
use crate::services::trace_capture::TraceCapture;

/// Saves "Alpha" with an exported launcher and duplicates it.
async fn alpha_and_copy(harness: &Harness) -> (LauncherInfo, String) {
    let profile = steam_profile(&home(harness));
    harness.profiles.save("Alpha", &profile).unwrap();
    let info = export_launcher(&home(harness), &profile);
    let copy = harness
        .writer
        .duplicate("Alpha".to_string())
        .await
        .unwrap()
        .into_output()
        .name;
    (info, copy)
}

#[tokio::test]
async fn deleting_a_duplicate_keeps_the_source_launcher() {
    let harness = Harness::new(Metadata::Enabled);
    let (info, copy) = alpha_and_copy(&harness).await;

    harness.writer.delete(copy).await.unwrap();

    assert!(launcher_kept(&info), "source launcher {info:?} was removed");

    // With the copy gone the launcher is Alpha's alone again.
    harness.writer.delete("Alpha".to_string()).await.unwrap();
    assert!(launcher_removed(&info));
}

#[tokio::test]
async fn deleting_the_source_keeps_the_launcher_its_duplicate_resolves_to() {
    let harness = Harness::new(Metadata::Enabled);
    let (info, _copy) = alpha_and_copy(&harness).await;

    harness.writer.delete("Alpha".to_string()).await.unwrap();

    assert!(launcher_kept(&info));
}

#[tokio::test]
async fn renaming_a_duplicate_keeps_the_source_launcher() {
    let harness = Harness::new(Metadata::Enabled);
    let (info, copy) = alpha_and_copy(&harness).await;

    let had_launcher = harness
        .writer
        .rename(copy, "Beta".to_string())
        .await
        .unwrap()
        .into_output();

    assert!(!had_launcher, "the copy had no launcher of its own");
    assert!(launcher_kept(&info), "source launcher {info:?} was removed");
    assert_eq!(
        harness
            .profiles
            .load("Beta")
            .unwrap()
            .steam
            .launcher
            .display_name,
        "Beta"
    );
}

#[tokio::test]
async fn an_unrelated_profile_does_not_keep_a_launcher() {
    let harness = Harness::new(Metadata::Enabled);
    let profile = steam_profile(&home(&harness));
    harness.profiles.save("Alpha", &profile).unwrap();
    let mut other = profile.clone();
    other.steam.launcher.display_name = "Other Game".to_string();
    other.game.name = "Other Game".to_string();
    harness.profiles.save("Other", &other).unwrap();
    let info = export_launcher(&home(&harness), &profile);

    harness.writer.delete("Alpha".to_string()).await.unwrap();

    assert!(launcher_removed(&info));
}

#[test]
fn cleanup_reports_a_shared_launcher_as_skipped() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().to_string_lossy().into_owned();
    let profile = steam_profile(&home);
    let info = export_launcher(&home, &profile);
    let shared: HashSet<String> = profile_launcher_paths(&profile)
        .into_iter()
        .flat_map(|paths| [paths.script_path, paths.desktop_entry_path])
        .collect();

    let result = cleanup_launchers_for_profile_delete("Alpha (Copy)", &profile, &shared)
        .unwrap()
        .unwrap();

    assert!(!result.script_deleted && !result.desktop_entry_deleted);
    assert_eq!(
        result.script_skipped_reason.as_deref(),
        Some(SHARED_LAUNCHER_REASON)
    );
    assert!(launcher_kept(&info));
}

#[tokio::test]
async fn delete_preview_hides_a_launcher_another_profile_resolves_to() {
    let harness = Harness::new(Metadata::Enabled);
    let (exported, copy) = alpha_and_copy(&harness).await;
    let profile = harness.profiles.load(&copy).unwrap();
    let mut info = exported.clone();
    info.script_exists = true;
    info.desktop_entry_exists = true;
    info.is_stale = true;

    hide_shared_launcher(&harness.profiles, &copy, &profile, &mut info);

    assert!(!info.script_exists && !info.desktop_entry_exists && !info.is_stale);

    // A profile that alone resolves to its launcher keeps the flags.
    harness.writer.delete(copy).await.unwrap();
    let alpha = harness.profiles.load("Alpha").unwrap();
    let mut info = exported;
    info.script_exists = true;
    info.desktop_entry_exists = true;
    hide_shared_launcher(&harness.profiles, "Alpha", &alpha, &mut info);
    assert!(info.script_exists && info.desktop_entry_exists);
}

/// Saves a profile per launcher name, with a launcher exported for the last.
fn save_named(harness: &Harness, launcher_names: [&str; 2]) -> LauncherInfo {
    let profiles = launcher_names.map(|launcher_name| {
        let mut profile = steam_profile(&home(harness));
        profile.steam.launcher.display_name = launcher_name.to_string();
        profile.game.name = launcher_name.to_string();
        harness.profiles.save(launcher_name, &profile).unwrap();
        profile
    });
    export_launcher(&home(harness), &profiles[1])
}

#[tokio::test]
async fn deleting_a_profile_keeps_a_launcher_with_a_colliding_slug() {
    for (deleted, sibling) in [("Test 1", "Test-1"), ("Test-1", "Test_1")] {
        let harness = Harness::new(Metadata::Enabled);
        let info = save_named(&harness, [deleted, sibling]);
        assert_eq!(info.launcher_slug, "test-1");

        harness.writer.delete(deleted.to_string()).await.unwrap();
        assert!(launcher_kept(&info), "{sibling}'s launcher was removed");

        harness.writer.delete(sibling.to_string()).await.unwrap();
        assert!(launcher_removed(&info));
    }
}

#[tokio::test]
async fn renaming_a_profile_keeps_a_launcher_with_a_colliding_slug() {
    for (renamed, sibling) in [("Test 1", "Test-1"), ("Test-1", "Test_1")] {
        let harness = Harness::new(Metadata::Enabled);
        let info = save_named(&harness, [renamed, sibling]);

        let had_launcher = harness
            .writer
            .rename(renamed.to_string(), "Beta".to_string())
            .await
            .unwrap()
            .into_output();

        assert!(!had_launcher);
        assert!(launcher_kept(&info), "{sibling}'s launcher was removed");
    }
}

#[test]
fn keeping_a_shared_launcher_logs_one_warning() {
    let harness = Harness::new(Metadata::Enabled);
    save_named(&harness, ["Test 1", "Test-1"]);
    let profile = harness.profiles.load("Test 1").unwrap();
    let shared = shared_launcher_paths(&harness.profiles, &["Test 1"]).unwrap();

    let cleanup = || cleanup_launchers_for_profile_delete("Test 1", &profile, &shared).unwrap();

    // Registers the callsite first: a parallel test registering it without a
    // subscriber during the capture would cache it as disabled.
    cleanup();
    let capture = TraceCapture::default();
    tracing::subscriber::with_default(capture.clone(), cleanup);

    let log = capture.0.lock().unwrap();
    let warnings: Vec<_> = log.lines().filter(|l| l.starts_with("WARN ")).collect();
    assert_eq!(warnings.len(), 1, "{log}");
    assert!(warnings[0].contains("keeping launcher shared with another profile"));
}
