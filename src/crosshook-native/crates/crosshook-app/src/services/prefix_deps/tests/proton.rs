//! YAN-2831: checks, installs and restores run winetricks with the profile's
//! Proton Wine (never the host's system Wine), protontricks for a Steam app's
//! own prefix, and fail closed without a Proton build.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crosshook_core::launch::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::prefix_deps::{DependencyState, MSG_PROTON_REQUIRED};
use crosshook_core::profile::GameProfile;
use tokio_util::sync::CancellationToken;

use super::super::journal::{PrefixVersionJournal, RecoveryResult};
use super::super::seams::{
    MetadataJournalStore, NoProtonLocator, ProtonBuildLocator, ProtonLocator,
};
use super::fakes::{FakeInUse, FakeProbe};
use super::helpers::{
    fake_proton, pending_row, read_calls, set_mode, Harness, ToolScript, PROFILE,
};
use super::install::{drain, packages, raw_prefix, PACKAGE};
use crate::jobs::JobRegistry;
use crate::AppErrorKind;

/// A tool that appends `WINE=<$WINE> <args>` to `<dir>/env.txt`, then runs
/// `inner` (or prints `dotnet48` when there is none).
fn env_recording_tool(dir: &Path, name: &str, inner: Option<&str>) -> String {
    let env = dir.join("env.txt");
    let tail = inner.map_or_else(
        || "echo dotnet48".to_string(),
        |inner| format!("exec '{inner}' \"$@\""),
    );
    let path = dir.join(name);
    fs::write(
        &path,
        format!(
            "#!/bin/sh\nprintf 'WINE=%s %s\\n' \"$WINE\" \"$*\" >> '{}'\n{tail}\n",
            env.display()
        ),
    )
    .unwrap();
    set_mode(&path, 0o755);
    path.to_string_lossy().into_owned()
}

fn recorded(dir: &Path) -> Vec<String> {
    read_calls(&dir.join("env.txt"))
}

fn proton_wine(h: &Harness) -> String {
    h.dir
        .path()
        .join("Proton - Fake/files/bin/wine")
        .to_string_lossy()
        .into_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn check_runs_winetricks_with_the_profiles_proton_wine() {
    let h = Harness::new();
    let tool = env_recording_tool(h.dir.path(), "winetricks", None);
    let service = h.service(JobRegistry::default(), &tool);

    let statuses = service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap();

    assert_eq!(statuses[0].state, DependencyState::Installed);
    assert_eq!(
        recorded(h.dir.path()),
        vec![format!("WINE={} list-installed", proton_wine(&h))]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn check_without_a_proton_build_fails_with_an_error_and_never_runs_winetricks() {
    let h = Harness::with_profile(|_| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_PROTON_RUN.to_string();
        profile
    });
    let tool = env_recording_tool(h.dir.path(), "winetricks", None);
    let service = h.service(JobRegistry::default(), &tool);

    let error = service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .expect_err("winetricks must not run without the profile's Proton");

    assert_eq!(
        error.kind(),
        AppErrorKind::Validation {
            field: "proton_path"
        }
    );
    assert_eq!(error.message(), MSG_PROTON_REQUIRED);
    assert!(recorded(h.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn check_with_a_broken_proton_build_fails_with_an_error() {
    let h = Harness::with_profile(|_| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_PROTON_RUN.to_string();
        profile.runtime.proton_path = "/nonexistent/Proton/proton".to_string();
        profile
    });
    let tool = env_recording_tool(h.dir.path(), "winetricks", None);
    let service = h.service(JobRegistry::default(), &tool);

    let error = service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .expect_err("a Proton build without Wine must be refused");

    assert_eq!(
        error.kind(),
        AppErrorKind::Validation {
            field: "proton_path"
        }
    );
    assert!(!error.message().contains("/nonexistent"), "{error}");
    assert!(recorded(h.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn steam_app_prefix_is_checked_with_protontricks() {
    let h = Harness::with_profile(|_| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_STEAM_APPLAUNCH.to_string();
        profile.steam.app_id = "287700".to_string();
        profile
    });
    let compatdata = h.dir.path().join("steamapps/compatdata/287700");
    fs::create_dir_all(compatdata.join("pfx")).unwrap();
    let winetricks = env_recording_tool(h.dir.path(), "winetricks", None);
    let protontricks = env_recording_tool(h.dir.path(), "protontricks", None);
    let mut probe = FakeProbe::winetricks(&winetricks);
    probe.detection.source = "path".to_string();
    probe.protontricks = Some(protontricks);
    let service = h.service_with(
        JobRegistry::default(),
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        h.restorer(),
        Arc::new(FakeInUse::new(false, &h.prefix)),
        Arc::new(probe),
    );

    service
        .check(
            PROFILE.to_string(),
            compatdata.to_string_lossy().into_owned(),
            packages(),
        )
        .await
        .unwrap();

    assert_eq!(recorded(h.dir.path()), vec!["WINE= 287700 list-installed"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_and_its_restore_run_with_the_profiles_proton_wine() {
    let h = Harness::new();
    let inner = h.tool(&ToolScript::default());
    let tool = env_recording_tool(h.dir.path(), "winetricks", Some(&inner));
    let service = h.service(JobRegistry::default(), &tool);

    let mut run = service
        .start_install(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap();
    let (_, completion) = drain(&mut run).await;

    assert!(completion.outcome.install_succeeded);
    let wine = proton_wine(&h);
    assert_eq!(
        recorded(h.dir.path()),
        vec![
            format!("WINE={wine} -q {PACKAGE}"),
            format!("WINE={wine} -q win7")
        ]
    );
}

#[tokio::test]
async fn replayed_restore_without_a_proton_build_fails_closed() {
    let h = Harness::new();
    let tool = env_recording_tool(h.dir.path(), "winetricks", None);
    h.seed_row(&pending_row(&h.prefix, &tool));
    let journal = PrefixVersionJournal::new(
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        h.restorer(),
        Arc::new(FakeInUse::new(false, &h.prefix)),
    )
    .with_proton_locator(Arc::new(NoProtonLocator));

    let result = journal
        .recover(&h.prefix, true, false, &CancellationToken::new())
        .await;

    assert_eq!(
        result,
        RecoveryResult::RestoreFailed {
            error: MSG_PROTON_REQUIRED.to_string()
        }
    );
    assert!(recorded(h.dir.path()).is_empty(), "winetricks ran");
    let row = h.row().expect("the row stays for repair");
    assert_eq!(row.state, "failed");
}

/// The path the locator picks without a requesting profile.
fn path_for(locator: &ProtonBuildLocator, pfx: &Path, profile_id: Option<&str>) -> Option<String> {
    locator
        .proton_for(pfx, profile_id, None)
        .map(|located| located.path)
}

fn locator(h: &Harness) -> ProtonBuildLocator {
    ProtonBuildLocator {
        profiles: h.profiles.clone(),
        metadata: h.metadata.clone(),
    }
}

/// Writes Proton's `config_info` for the harness prefix, naming `build`.
fn write_config_info(h: &Harness, build: &Path) {
    fs::write(
        h.prefix_root.join("config_info"),
        format!("11.0-100\n{}/files/share/fonts/\n", build.display()),
    )
    .unwrap();
}

#[test]
fn locator_falls_back_to_the_profile_by_metadata_id_or_name() {
    let h = Harness::new();
    let locator = locator(&h);

    assert_eq!(
        path_for(&locator, h.pfx(), Some(&h.profile_id)),
        Some(h.proton.clone())
    );
    assert_eq!(
        path_for(&locator, h.pfx(), Some(PROFILE)),
        Some(h.proton.clone())
    );
    assert_eq!(path_for(&locator, h.pfx(), Some("unknown")), None);
    assert_eq!(path_for(&locator, h.pfx(), None), None);
}

// A row from before this change (or of a deleted profile) still replays with
// the build that set up the prefix, which never "updates" it.
/// A complete Proton build (wine, wineserver) under `<harness>/<name>/`.
fn owner_build(h: &Harness, name: &str) -> std::path::PathBuf {
    let parent = h.dir.path().join(name);
    let proton = fake_proton(&parent);
    Path::new(&proton).parent().unwrap().to_path_buf()
}

#[test]
fn locator_prefers_the_prefixs_own_proton_build() {
    let h = Harness::new();
    let own = owner_build(&h, "owner");
    write_config_info(&h, &own);
    let locator = locator(&h);

    let expected = Some(own.to_string_lossy().into_owned());
    assert_eq!(path_for(&locator, h.pfx(), Some(&h.profile_id)), expected);
    assert_eq!(path_for(&locator, h.pfx(), None), expected);
}

#[test]
fn locator_skips_a_build_that_is_gone_or_has_no_wine() {
    let h = Harness::new();
    let incomplete = h.dir.path().join("Incomplete Proton");
    fs::create_dir_all(incomplete.join("files/bin")).unwrap();
    for build in [h.dir.path().join("Uninstalled Proton"), incomplete] {
        write_config_info(&h, &build);
        let locator = locator(&h);

        assert_eq!(
            path_for(&locator, h.pfx(), Some(&h.profile_id)),
            Some(h.proton.clone())
        );
        assert_eq!(path_for(&locator, h.pfx(), None), None);
    }
}

// A profile switched to another Proton build still checks a prefix with the
// build that set it up: the other build's Wine would "update" the prefix.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn check_uses_the_prefixs_own_build_over_the_profiles() {
    let h = Harness::new();
    let own = owner_build(&h, "owner");
    write_config_info(&h, &own);
    let tool = env_recording_tool(h.dir.path(), "winetricks", None);
    let service = h.service(JobRegistry::default(), &tool);

    service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap();

    assert_eq!(
        recorded(h.dir.path()),
        vec![format!(
            "WINE={} list-installed",
            own.join("files/bin/wine").display()
        )]
    );
}

#[tokio::test]
async fn replayed_protontricks_restore_needs_no_proton_build() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    let mut row = pending_row(&h.prefix, &tool);
    row.tool_type = "protontricks".to_string();
    row.steam_app_id = Some("570".to_string());
    h.seed_row(&row);
    let journal = PrefixVersionJournal::new(
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        h.restorer(),
        Arc::new(FakeInUse::new(false, &h.prefix)),
    )
    .with_proton_locator(Arc::new(NoProtonLocator));

    let result = journal
        .recover(&h.prefix, true, false, &CancellationToken::new())
        .await;

    assert_eq!(result, RecoveryResult::Restored);
    assert_eq!(read_calls(&h.calls), vec!["570 -q win10"]);
}
