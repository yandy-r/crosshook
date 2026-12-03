//! YAN-2857: one ordered Proton build choice for the check, the install, the
//! replayed restore (startup and pre-install recovery) and an explicit repair.

use std::fs;
use std::path::Path;

use tempfile::tempdir;

use super::fake_proton;
use super::proton_wine::write_config_info;
use crate::prefix_deps::runner::proton_select::select_proton_build;
use crate::prefix_deps::runner::{
    resolve_proton_build, restore_prefix_windows_version, ProtonBuild, ProtonBuildSource,
};
use crate::prefix_deps::{
    PrefixDepsTool, PrefixVersionRestorePlan, PrefixVersionRestoreState, MSG_PROTON_WINE_NOT_FOUND,
};

const PREFIX: &str = "/builds/prefix";
const PROFILE: &str = "/builds/profile";
const REQUESTER: &str = "/builds/requester";
const BROKEN_PREFIX: &str = "/broken/prefix";
const BROKEN_PROFILE: &str = "/broken/profile";
const BROKEN_REQUESTER: &str = "/broken/requester";

/// A row of the selection table: the candidates (`None` = names no build;
/// `requester` = `None` when the operation offers no requester) and the
/// expected `(path, source, usable)`.
struct Case {
    name: &'static str,
    prefix: Option<&'static str>,
    profile: Option<&'static str>,
    requester: Option<Option<&'static str>>,
    expected: Option<(&'static str, ProtonBuildSource, bool)>,
}

fn select(case: &Case) -> Option<ProtonBuild> {
    let prefix = || case.prefix.map(str::to_owned);
    let profile = || case.profile.map(str::to_owned);
    let requester = case.requester.map(|path| move || path.map(str::to_owned));
    let requester = requester.as_ref().map(|r| r as &dyn Fn() -> Option<String>);
    select_proton_build(&prefix, &profile, requester, &|path: &str| {
        !path.starts_with("/broken")
    })
}

#[test]
fn every_path_picks_the_build_from_one_ordered_table() {
    use ProtonBuildSource::{PrefixBuild, Profile, RequestingProfile};
    // Check and install offer no requester; startup and pre-install recovery
    // offer none either; an explicit repair offers one only when the
    // requesting profile launches in the prefix.
    let cases = [
        // Check / install / startup / pre-install (no requester).
        Case {
            name: "the prefix's own build wins",
            prefix: Some(PREFIX),
            profile: Some(PROFILE),
            requester: None,
            expected: Some((PREFIX, PrefixBuild, true)),
        },
        Case {
            name: "an uninstalled prefix build falls through to the profile's",
            prefix: Some(BROKEN_PREFIX),
            profile: Some(PROFILE),
            requester: None,
            expected: Some((PROFILE, Profile, true)),
        },
        Case {
            name: "no config_info uses the profile's build",
            prefix: None,
            profile: Some(PROFILE),
            requester: None,
            expected: Some((PROFILE, Profile, true)),
        },
        Case {
            name: "an uninstalled profile build is kept as the last candidate",
            prefix: Some(BROKEN_PREFIX),
            profile: Some(BROKEN_PROFILE),
            requester: None,
            expected: Some((BROKEN_PROFILE, Profile, false)),
        },
        Case {
            name: "the prefix's broken build is never the fallback",
            prefix: Some(BROKEN_PREFIX),
            profile: None,
            requester: None,
            expected: None,
        },
        Case {
            name: "no build at all",
            prefix: None,
            profile: None,
            requester: None,
            expected: None,
        },
        // Explicit repair with a requester on the prefix.
        Case {
            name: "repair: the prefix's own build still wins",
            prefix: Some(PREFIX),
            profile: Some(PROFILE),
            requester: Some(Some(REQUESTER)),
            expected: Some((PREFIX, PrefixBuild, true)),
        },
        Case {
            name: "repair: the installing profile's build before the requester's",
            prefix: None,
            profile: Some(PROFILE),
            requester: Some(Some(REQUESTER)),
            expected: Some((PROFILE, Profile, true)),
        },
        Case {
            name: "repair: the requester's build when both are gone",
            prefix: Some(BROKEN_PREFIX),
            profile: Some(BROKEN_PROFILE),
            requester: Some(Some(REQUESTER)),
            expected: Some((REQUESTER, RequestingProfile, true)),
        },
        Case {
            name: "repair: a deleted installing profile falls to the requester",
            prefix: None,
            profile: None,
            requester: Some(Some(REQUESTER)),
            expected: Some((REQUESTER, RequestingProfile, true)),
        },
        Case {
            name: "repair: an uninstalled requester build is the last candidate",
            prefix: None,
            profile: Some(BROKEN_PROFILE),
            requester: Some(Some(BROKEN_REQUESTER)),
            expected: Some((BROKEN_REQUESTER, RequestingProfile, false)),
        },
        Case {
            name: "repair: a requester without a Proton path names no build",
            prefix: None,
            profile: Some(BROKEN_PROFILE),
            requester: Some(None),
            expected: None,
        },
    ];
    for case in &cases {
        let expected = case.expected.map(|(path, source, usable)| ProtonBuild {
            path: path.to_owned(),
            source,
            usable,
        });
        assert_eq!(select(case), expected, "{}", case.name);
    }
}

#[test]
fn later_candidates_are_not_read_once_a_usable_build_is_found() {
    let prefix = || Some(PREFIX.to_owned());
    let profile = || -> Option<String> { panic!("the profile was read") };
    let requester = || -> Option<String> { panic!("the requester was read") };
    let picked = select_proton_build(&prefix, &profile, Some(&requester), &|_| true);
    assert_eq!(
        picked.map(|b| b.source),
        Some(ProtonBuildSource::PrefixBuild)
    );
}

// A profile switched to another Proton build must not run that build's Wine
// on a prefix the old build set up: it would "update" the prefix.
#[test]
fn resolve_prefers_the_build_that_set_up_the_prefix() {
    let tmp = tempdir().unwrap();
    let owner = fake_proton(tmp.path());
    let owner_dir = Path::new(&owner).parent().unwrap().to_path_buf();
    let compat = tmp.path().join("compatdata/287700");
    write_config_info(&compat, &owner_dir);

    let resolved = resolve_proton_build(
        &compat.join("pfx"),
        &|| Some("/profile/Proton/proton".to_string()),
        None,
    );

    assert_eq!(
        resolved,
        Some(ProtonBuild {
            path: owner_dir.to_string_lossy().into_owned(),
            source: ProtonBuildSource::PrefixBuild,
            usable: true,
        })
    );
}

#[test]
fn resolve_keeps_an_uninstalled_profile_build_after_an_incomplete_prefix_build() {
    let tmp = tempdir().unwrap();
    let incomplete = tmp.path().join("Proton - Incomplete");
    fs::create_dir_all(incomplete.join("files/bin")).unwrap();
    let compat = tmp.path().join("compatdata/287700");
    write_config_info(&compat, &incomplete);
    let profile = || Some("/profile/Proton/proton".to_string());
    let broken_profile = Some(ProtonBuild {
        path: "/profile/Proton/proton".to_string(),
        source: ProtonBuildSource::Profile,
        usable: false,
    });

    assert_eq!(
        resolve_proton_build(&compat, &profile, None),
        broken_profile
    );
    assert_eq!(
        resolve_proton_build(&tmp.path().join("no-config"), &profile, None),
        broken_profile
    );
    assert_eq!(resolve_proton_build(&compat, &|| None, None), None);
}

// The kept last candidate makes a replayed restore fail with the specific
// text, before winetricks spawns.
#[tokio::test]
async fn a_restore_with_the_uninstalled_last_candidate_reports_no_wine() {
    let tmp = tempdir().unwrap();
    let marker = tmp.path().join("ran");
    let binary = super::make_fake_binary(
        tmp.path(),
        "winetricks",
        &format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    );
    super::write_registry_fixture(
        &tmp.path().join("pfx"),
        "\"CurrentBuild\"=\"19045\"\n\"CurrentVersion\"=\"6.3\"\n\"ProductName\"=\"Microsoft Windows 10\"",
    );
    let uninstalled = tmp.path().join("Proton - Gone");
    fs::create_dir_all(&uninstalled).unwrap();
    let build = resolve_proton_build(
        &tmp.path().join("pfx"),
        &|| Some(uninstalled.to_string_lossy().into_owned()),
        None,
    )
    .expect("the last candidate is kept");
    assert!(!build.usable);

    let restore = restore_prefix_windows_version(&PrefixVersionRestorePlan {
        binary_path: binary,
        prefix_path: tmp.path().join("pfx").to_string_lossy().into_owned(),
        tool_type: PrefixDepsTool::Winetricks,
        steam_app_id: None,
        restore_verb: "win10".to_string(),
        proton_path: Some(build.path),
    })
    .await;

    assert_eq!(restore.state, PrefixVersionRestoreState::Failed);
    assert_eq!(restore.error.as_deref(), Some(MSG_PROTON_WINE_NOT_FOUND));
    assert!(!marker.exists(), "winetricks ran without a usable Proton");
}
