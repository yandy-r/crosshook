//! YAN-2843: a winetricks restore row whose prefix build was uninstalled and
//! whose installing profile was deleted can be repaired again with the Proton
//! of the profile that asks for the repair, only when that profile uses the
//! prefix, and the status names that build beforehand.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crosshook_core::launch::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::prefix_deps::runner::{ProtonBuild, ProtonBuildSource};
use crosshook_core::prefix_deps::MSG_PROTON_REQUIRED;
use crosshook_core::profile::GameProfile;

use super::super::seams::{MetadataJournalStore, ProtonBuildLocator, ProtonLocator};
use super::super::{PrefixDepsService, RepairProton, RepairProtonSource};
use super::fakes::{FakeInUse, FakeProbe};
use super::helpers::{fake_proton, pending_row, read_calls, Harness, ToolScript, PROFILE};
use super::install::raw_prefix;
use crate::jobs::JobRegistry;

/// The profile asking for the repair.
const REQUESTER: &str = "other-game";
/// Metadata id of the deleted profile that installed the dependency.
const DELETED_PROFILE_ID: &str = "deleted-profile-id";

pub(super) fn locator(h: &Harness) -> ProtonBuildLocator {
    ProtonBuildLocator {
        profiles: h.profiles.clone(),
        metadata: h.metadata.clone(),
    }
}

/// Saves a `proton_run` profile `name` on `prefix` with Proton `proton`.
pub(super) fn save_profile(h: &Harness, name: &str, prefix: &Path, proton: &str) {
    let mut profile = GameProfile::default();
    profile.launch.method = METHOD_PROTON_RUN.to_string();
    profile.runtime.prefix_path = prefix.to_string_lossy().into_owned();
    profile.runtime.proton_path = proton.to_string();
    h.profiles.save(name, &profile).unwrap();
}

/// Proton's `config_info` for the harness prefix, naming an uninstalled build.
pub(super) fn uninstall_prefix_build(h: &Harness) {
    let gone = h.dir.path().join("Uninstalled Proton");
    fs::write(
        h.prefix_root.join("config_info"),
        format!("11.0-100\n{}/files/share/fonts/\n", gone.display()),
    )
    .unwrap();
}

/// A complete Proton build under `<harness>/<name>/Proton - Fake`.
fn build(h: &Harness, name: &str) -> String {
    fake_proton(&h.dir.path().join(name))
}

fn requested(source: ProtonBuildSource, path: &str) -> Option<ProtonBuild> {
    Some(ProtonBuild {
        path: path.to_string(),
        source,
        usable: true,
    })
}

#[test]
fn requester_on_the_prefix_is_used_when_prefix_build_and_installing_profile_are_gone() {
    let h = Harness::new();
    uninstall_prefix_build(&h);
    save_profile(&h, REQUESTER, &h.prefix_root, &h.proton);
    let locator = locator(&h);

    assert_eq!(
        locator.proton_for(h.pfx(), Some(DELETED_PROFILE_ID), Some(REQUESTER)),
        requested(ProtonBuildSource::RequestingProfile, &h.proton)
    );
    assert_eq!(
        locator.proton_for(h.pfx(), Some(DELETED_PROFILE_ID), None),
        None,
        "without an explicit request no other profile's build is picked"
    );
}

#[test]
fn requester_on_another_prefix_or_without_a_profile_is_no_candidate() {
    let h = Harness::new();
    uninstall_prefix_build(&h);
    let elsewhere = h.dir.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("pfx")).unwrap();
    save_profile(&h, REQUESTER, &elsewhere, &h.proton);
    let locator = locator(&h);

    for requester in [REQUESTER, "missing-profile"] {
        assert_eq!(
            locator.proton_for(h.pfx(), Some(DELETED_PROFILE_ID), Some(requester)),
            None,
            "{requester}"
        );
    }
}

// YAN-2857: an uninstalled last candidate is kept, unusable, so the restore
// fails with "no wine and wineserver"; the status still shows no build.
#[test]
fn an_uninstalled_requester_build_is_the_unusable_last_candidate() {
    let h = Harness::new();
    uninstall_prefix_build(&h);
    save_profile(&h, "broken", &h.prefix_root, "/nonexistent/Proton/proton");

    let build = locator(&h).proton_for(h.pfx(), Some(DELETED_PROFILE_ID), Some("broken"));

    assert_eq!(
        build,
        Some(ProtonBuild {
            path: "/nonexistent/Proton/proton".to_string(),
            source: ProtonBuildSource::RequestingProfile,
            usable: false,
        })
    );
    assert_eq!(
        RepairProton::for_build(build.as_ref(), true),
        RepairProton {
            source: RepairProtonSource::Missing,
            build_name: None,
            sets_up_prefix: false,
        }
    );
}

#[test]
fn steam_requester_matches_on_its_compat_data_root_only() {
    let h = Harness::new();
    uninstall_prefix_build(&h);
    let mut steam = GameProfile::default();
    steam.launch.method = METHOD_STEAM_APPLAUNCH.to_string();
    steam.steam.compatdata_path = h.prefix_root.to_string_lossy().into_owned();
    steam.steam.proton_path = h.proton.clone();
    h.profiles.save(REQUESTER, &steam).unwrap();
    // A Steam launch runs in its compat data: a stale runtime prefix on this
    // prefix does not make the profile one that uses it.
    let mut stale = steam.clone();
    stale.steam.compatdata_path = h
        .dir
        .path()
        .join("elsewhere")
        .to_string_lossy()
        .into_owned();
    stale.runtime.prefix_path = h.prefix_root.to_string_lossy().into_owned();
    h.profiles.save("stale", &stale).unwrap();
    let locator = locator(&h);

    assert_eq!(
        locator.proton_for(h.pfx(), None, Some(REQUESTER)),
        requested(ProtonBuildSource::RequestingProfile, &h.proton)
    );
    assert_eq!(locator.proton_for(h.pfx(), None, Some("stale")), None);
}

#[test]
fn prefix_build_then_installing_profile_win_over_the_requester() {
    let h = Harness::new();
    let requester_build = build(&h, "requester");
    save_profile(&h, REQUESTER, &h.prefix_root, &requester_build);
    let locator = locator(&h);

    assert_eq!(
        locator.proton_for(h.pfx(), Some(&h.profile_id), Some(REQUESTER)),
        requested(ProtonBuildSource::Profile, &h.proton)
    );

    let own = build(&h, "owner");
    let own_dir = Path::new(&own).parent().unwrap();
    fs::write(
        h.prefix_root.join("config_info"),
        format!("11.0-100\n{}/files/share/fonts/\n", own_dir.display()),
    )
    .unwrap();
    assert_eq!(
        locator.proton_for(h.pfx(), Some(&h.profile_id), Some(REQUESTER)),
        requested(ProtonBuildSource::PrefixBuild, &own_dir.to_string_lossy())
    );
}

#[test]
fn an_uninstalled_installing_profile_build_falls_through_to_the_requester() {
    let h = Harness::with_profile(|_| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_PROTON_RUN.to_string();
        profile.runtime.proton_path = "/nonexistent/Proton/proton".to_string();
        profile
    });
    save_profile(&h, REQUESTER, &h.prefix_root, &h.proton);

    assert_eq!(
        locator(&h).proton_for(h.pfx(), Some(&h.profile_id), Some(REQUESTER)),
        requested(ProtonBuildSource::RequestingProfile, &h.proton)
    );
}

/// Service over the real journal, restorer and Proton locator.
pub(super) fn service(h: &Harness, tool: &str) -> PrefixDepsService {
    PrefixDepsService::with_seams(
        h.settings.clone(),
        h.profiles.clone(),
        h.metadata.clone(),
        JobRegistry::default(),
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        h.restorer(),
        Arc::new(FakeInUse::new(false, &h.prefix)),
        Arc::new(FakeProbe::winetricks(tool)),
        Arc::new(locator(h)),
        crate::jobs::test_log_dir(h.dir.path()),
    )
}

/// A failed winetricks row on a prefix whose own build was uninstalled; the
/// installing profile was deleted (the metadata store nulls `profile_id`).
pub(super) fn stuck_row(h: &Harness, tool: &str) {
    uninstall_prefix_build(h);
    h.seed_row(&pending_row(&h.prefix, tool));
    h.fail_row(MSG_PROTON_REQUIRED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repair_from_a_profile_on_the_prefix_clears_a_row_stuck_without_proton() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    stuck_row(&h, &tool);
    save_profile(&h, REQUESTER, &h.prefix_root, &h.proton);
    let service = service(&h, &tool);

    // Before: a repair with no requesting profile fails the same way, and
    // winetricks never runs with system Wine.
    let status = service.repair(raw_prefix(&h)).await.unwrap();
    assert!(status.required);
    assert_eq!(status.last_error.as_deref(), Some(MSG_PROTON_REQUIRED));
    assert!(read_calls(&h.calls).is_empty(), "winetricks ran");

    // The status names the build the requesting profile's repair will use.
    let preview = service
        .repair_status_for(raw_prefix(&h), Some(REQUESTER.to_string()))
        .await
        .unwrap();
    assert_eq!(
        preview.repair_proton,
        Some(RepairProton {
            source: RepairProtonSource::RequestingProfile,
            build_name: Some("Proton - Fake".to_string()),
            sets_up_prefix: true,
        })
    );

    let status = service
        .repair_for(raw_prefix(&h), Some(REQUESTER.to_string()))
        .await
        .unwrap();

    assert!(!status.required, "{status:?}");
    assert_eq!(status.repair_proton, None);
    assert_eq!(read_calls(&h.calls), vec!["-q win10"]);
    assert!(h.row().is_none(), "a verified restore deletes the row");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repair_from_a_profile_on_another_prefix_stays_failed() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    stuck_row(&h, &tool);
    let elsewhere = h.dir.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("pfx")).unwrap();
    save_profile(&h, REQUESTER, &elsewhere, &h.proton);
    let service = service(&h, &tool);

    let status = service
        .repair_for(raw_prefix(&h), Some(REQUESTER.to_string()))
        .await
        .unwrap();

    assert!(status.required);
    assert_eq!(
        status.repair_proton,
        Some(RepairProton {
            source: RepairProtonSource::Missing,
            build_name: None,
            sets_up_prefix: false,
        })
    );
    assert!(read_calls(&h.calls).is_empty(), "winetricks ran");
    assert_eq!(h.row().unwrap().state, "failed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_names_no_build_for_a_protontricks_row_or_a_clean_prefix() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    let service = service(&h, &tool);
    let clean = service
        .repair_status_for(raw_prefix(&h), Some(PROFILE.to_string()))
        .await
        .unwrap();
    assert_eq!(clean.repair_proton, None);

    let mut row = pending_row(&h.prefix, &tool);
    row.tool_type = "protontricks".to_string();
    row.steam_app_id = Some("570".to_string());
    h.seed_row(&row);
    let status = service
        .repair_status_for(raw_prefix(&h), Some(PROFILE.to_string()))
        .await
        .unwrap();

    assert!(status.required);
    assert_eq!(status.repair_proton, None);
}

#[test]
fn a_held_prefix_status_resolves_no_build() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    h.seed_row(&pending_row(&h.prefix, &tool));
    let (journal, _) = h.journal(false);

    assert_eq!(
        journal
            .status_for(&h.prefix, None, false)
            .unwrap()
            .repair_proton,
        None
    );
    assert!(journal
        .status_for(&h.prefix, None, true)
        .unwrap()
        .repair_proton
        .is_some());
}
