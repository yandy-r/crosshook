//! YAN-2831: winetricks runs with the profile's Proton Wine, never the host's
//! system Wine, and the check keeps the wine-mono/gecko prompts away.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tempfile::tempdir;
use tokio::process::Command;

use super::{fake_proton, make_fake_binary, winetricks_check};
use crate::prefix_deps::runner::check::build_check_command_with;
use crate::prefix_deps::runner::command::{
    build_prefix_dep_command_with, CommandPurpose, ToolCommand,
};
use crate::prefix_deps::runner::proton_wine::ProtonWine;
use crate::prefix_deps::runner::{
    check_installed, prepare_install_packages, proton_build_is_usable, proton_build_name,
    proton_path_from_compat_data, resolve_prefix_proton, restore_prefix_windows_version,
};
use crate::prefix_deps::{
    PrefixDepsError, PrefixDepsTool, PrefixVersionRestorePlan, PrefixVersionRestoreState,
    MSG_PROTON_REQUIRED,
};

/// Environment a built command sets (native, not Flatpak).
fn envs(command: &Command) -> BTreeMap<String, String> {
    command
        .as_std()
        .get_envs()
        .filter_map(|(key, value)| {
            Some((
                key.to_string_lossy().into_owned(),
                value?.to_string_lossy().into_owned(),
            ))
        })
        .collect()
}

fn prefix(dir: &Path) -> String {
    fs::create_dir_all(dir.join("pfx")).unwrap();
    dir.to_string_lossy().into_owned()
}

fn spec<'a>(prefix: &'a str, tool: PrefixDepsTool, proton: Option<&'a str>) -> ToolCommand<'a> {
    ToolCommand {
        binary_path: "/opt/tools/winetricks",
        prefix_path: prefix,
        tool,
        proton_path: proton,
    }
}

/// A fake tool that records it ran (`$1.ran`) and exits 0.
fn recording_tool(dir: &Path) -> (String, std::path::PathBuf) {
    let marker = dir.join("tool.ran");
    let binary = make_fake_binary(
        dir,
        "winetricks",
        &format!("#!/bin/sh\ntouch '{}'\nexit 0\n", marker.display()),
    );
    (binary, marker)
}

#[test]
fn winetricks_command_points_wine_at_the_proton_build() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());
    let proton = fake_proton(tmp.path());
    let bin = tmp.path().join("Proton - Fake/files/bin");

    let (command, _) = build_prefix_dep_command_with(
        spec(&prefix, PrefixDepsTool::Winetricks, Some(&proton)),
        CommandPurpose::Mutation,
        false,
    )
    .unwrap();

    let envs = envs(&command);
    let wine = bin.join("wine").to_string_lossy().into_owned();
    assert_eq!(envs.get("WINE"), Some(&wine));
    assert_eq!(envs.get("WINELOADER"), Some(&wine));
    assert_eq!(
        envs.get("WINESERVER").map(String::as_str),
        Some(bin.join("wineserver").to_str().unwrap())
    );
    let path = envs.get("PATH").expect("PATH");
    assert!(
        path.starts_with(&format!("{}:", bin.display())),
        "Proton bin must lead PATH: {path}"
    );
    assert!(
        !envs.contains_key("WINEDLLOVERRIDES"),
        "installs keep Wine's DLL defaults"
    );
}

#[test]
fn check_command_disables_the_mono_and_gecko_prompts() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());
    let proton = fake_proton(tmp.path());

    let command = build_check_command_with(
        "/opt/tools/winetricks",
        &prefix,
        PrefixDepsTool::Winetricks,
        None,
        Some(&proton),
        None,
        false,
    )
    .unwrap();

    assert_eq!(
        envs(&command).get("WINEDLLOVERRIDES").map(String::as_str),
        Some("mscoree,mshtml=")
    );
}

#[test]
fn flatpak_check_passes_the_proton_wine_to_the_host() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());
    let proton = fake_proton(tmp.path());
    let bin = tmp.path().join("Proton - Fake/files/bin");

    let command = build_check_command_with(
        "/opt/tools/winetricks",
        &prefix,
        PrefixDepsTool::Winetricks,
        None,
        Some(&proton),
        None,
        true,
    )
    .unwrap();

    let argv: Vec<String> = command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for expected in [
        format!("--env=WINE={}", bin.join("wine").display()),
        format!("--env=WINESERVER={}", bin.join("wineserver").display()),
        "--env=WINEDLLOVERRIDES=mscoree,mshtml=".to_string(),
    ] {
        assert!(argv.contains(&expected), "missing {expected}: {argv:?}");
    }
}

#[test]
fn winetricks_without_a_proton_build_is_refused() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());

    for purpose in [
        CommandPurpose::Check { scope: None },
        CommandPurpose::Mutation,
    ] {
        let result = build_prefix_dep_command_with(
            spec(&prefix, PrefixDepsTool::Winetricks, None),
            purpose,
            false,
        );
        assert!(matches!(result, Err(PrefixDepsError::ProtonRequired)));
    }
}

#[test]
fn protontricks_does_not_need_or_get_a_proton_wine() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());

    let (command, _) = build_prefix_dep_command_with(
        spec(&prefix, PrefixDepsTool::Protontricks, None),
        CommandPurpose::Mutation,
        false,
    )
    .unwrap();

    let envs = envs(&command);
    assert!(!envs.contains_key("WINE"));
    assert!(!envs.contains_key("WINESERVER"));
}

// protontricks resolves its own Proton and Wine; the winetricks-only DLL
// overrides are not forced on it.
#[test]
fn protontricks_check_gets_no_winetricks_dll_overrides() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());

    let (command, _) = build_prefix_dep_command_with(
        spec(&prefix, PrefixDepsTool::Protontricks, None),
        CommandPurpose::Check { scope: None },
        false,
    )
    .unwrap();

    assert!(!envs(&command).contains_key("WINEDLLOVERRIDES"));
}

#[test]
fn proton_wine_accepts_the_build_dir_and_the_legacy_dist_layout() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("Proton 4.11");
    let bin = root.join("dist/bin");
    fs::create_dir_all(&bin).unwrap();
    make_fake_binary(&bin, "wine", "#!/bin/sh\n");
    make_fake_binary(&bin, "wineserver", "#!/bin/sh\n");

    let mut from_dir = BTreeMap::new();
    ProtonWine::resolve(root.to_str().unwrap())
        .unwrap()
        .apply(&mut from_dir);
    assert_eq!(
        from_dir.get("WINE").map(String::as_str),
        Some(bin.join("wine").to_str().unwrap())
    );
    assert_eq!(
        from_dir.get("PATH").map(String::as_str),
        Some(bin.to_str().unwrap())
    );
}

#[test]
fn proton_wine_rejects_builds_without_both_binaries_and_relative_paths() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("Broken Proton");
    let bin = root.join("files/bin");
    fs::create_dir_all(&bin).unwrap();
    make_fake_binary(&bin, "wine", "#!/bin/sh\n");
    let launcher = make_fake_binary(&root, "proton", "#!/bin/sh\n");

    for path in [launcher.as_str(), "relative/proton"] {
        assert!(matches!(
            ProtonWine::resolve(path),
            Err(PrefixDepsError::ProtonWineNotFound)
        ));
    }
    assert!(matches!(
        ProtonWine::resolve("  "),
        Err(PrefixDepsError::ProtonRequired)
    ));
}

#[test]
fn proton_errors_name_no_path() {
    for error in [
        PrefixDepsError::ProtonRequired,
        PrefixDepsError::ProtonWineNotFound,
    ] {
        let text = error.to_string();
        assert!(!text.contains('/') || text.contains("files/bin or dist/bin"));
        assert!(!text.contains("/home"), "{text}");
    }
}

#[tokio::test]
async fn check_child_runs_with_the_proton_wine_environment() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());
    let proton = fake_proton(tmp.path());
    let captured = tmp.path().join("env.txt");
    let binary = make_fake_binary(
        tmp.path(),
        "winetricks",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"WINE=$WINE\" \"WINESERVER=$WINESERVER\" \"WINEDLLOVERRIDES=$WINEDLLOVERRIDES\" \"wine=$(command -v wine)\" > '{}'\necho vcrun2019\n",
            captured.display()
        ),
    );

    let packages = check_installed(winetricks_check(&binary, &prefix, Some(&proton)))
        .await
        .unwrap();

    assert_eq!(packages, ["vcrun2019"]);
    let bin = tmp.path().join("Proton - Fake/files/bin");
    let seen = fs::read_to_string(&captured).unwrap();
    for expected in [
        format!("WINE={}", bin.join("wine").display()),
        format!("WINESERVER={}", bin.join("wineserver").display()),
        "WINEDLLOVERRIDES=mscoree,mshtml=".to_string(),
        format!("wine={}", bin.join("wine").display()),
    ] {
        assert!(
            seen.lines().any(|line| line == expected),
            "missing {expected}: {seen}"
        );
    }
}

#[tokio::test]
async fn check_install_and_restore_never_spawn_winetricks_without_proton() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());
    let (binary, marker) = recording_tool(tmp.path());

    let check = check_installed(winetricks_check(&binary, &prefix, None)).await;
    assert!(matches!(check, Err(PrefixDepsError::ProtonRequired)));

    let install = prepare_install_packages(
        &binary,
        &prefix,
        &["dotnet48".to_string()],
        PrefixDepsTool::Winetricks,
        None,
        None,
    );
    assert!(matches!(install, Err(PrefixDepsError::ProtonRequired)));

    let restore = restore_prefix_windows_version(&PrefixVersionRestorePlan {
        binary_path: binary,
        prefix_path: tmp.path().join("pfx").to_string_lossy().into_owned(),
        tool_type: PrefixDepsTool::Winetricks,
        steam_app_id: None,
        restore_verb: "win10".to_string(),
        proton_path: None,
    })
    .await;
    assert_eq!(restore.state, PrefixVersionRestoreState::Failed);
    assert_eq!(restore.error.as_deref(), Some(MSG_PROTON_REQUIRED));

    assert!(
        !marker.exists(),
        "winetricks ran without the profile's Proton"
    );
}

#[test]
fn install_restore_plan_carries_the_proton_build() {
    let tmp = tempdir().unwrap();
    let prefix = prefix(tmp.path());
    super::write_registry_fixture(
        &tmp.path().join("pfx"),
        "\"CurrentBuild\"=\"19045\"\n\"CurrentVersion\"=\"6.3\"\n\"ProductName\"=\"Microsoft Windows 10\"",
    );
    let proton = fake_proton(tmp.path());

    let prepared = prepare_install_packages(
        "/opt/tools/winetricks",
        &prefix,
        &["dotnet48".to_string()],
        PrefixDepsTool::Winetricks,
        None,
        Some(&proton),
    )
    .unwrap();

    assert_eq!(
        prepared
            .restore_plan()
            .and_then(|plan| plan.proton_path.as_deref()),
        Some(proton.as_str())
    );
}

#[test]
fn compat_data_config_info_names_the_build_that_set_up_the_prefix() {
    let tmp = tempdir().unwrap();
    let build = tmp.path().join("Proton - Experimental");
    let compat = tmp.path().join("compatdata/287700");
    fs::create_dir_all(compat.join("pfx")).unwrap();
    fs::write(
        compat.join("config_info"),
        format!(
            "11.0-100\n{0}/files/share/fonts/\n{0}/files/lib/\n",
            build.display()
        ),
    )
    .unwrap();

    let expected = Some(build.to_string_lossy().into_owned());
    assert_eq!(proton_path_from_compat_data(&compat), expected);
    assert_eq!(proton_path_from_compat_data(&compat.join("pfx")), expected);

    fs::write(
        compat.join("config_info"),
        format!("4.11-13\n{}/dist/share/fonts/\n", build.display()),
    )
    .unwrap();
    assert_eq!(
        proton_path_from_compat_data(&compat),
        expected,
        "legacy dist layout"
    );
}

#[test]
fn malformed_or_missing_config_info_names_no_build() {
    let tmp = tempdir().unwrap();
    let compat = tmp.path().join("compat");
    fs::create_dir_all(compat.join("pfx")).unwrap();
    assert_eq!(
        proton_path_from_compat_data(&compat),
        None,
        "no config_info"
    );
    for body in [
        "",
        "11.0-100\n",
        "11.0-100\nrelative/files/share/fonts/\n",
        "11.0-100\n/opt/proton/share/fonts/\n",
        "11.0-100\n/files/share\n",
    ] {
        fs::write(compat.join("config_info"), body).unwrap();
        assert_eq!(proton_path_from_compat_data(&compat), None, "{body:?}");
    }
}

fn write_config_info(compat: &Path, build: &Path) {
    fs::create_dir_all(compat.join("pfx")).unwrap();
    fs::write(
        compat.join("config_info"),
        format!("11.0-100\n{}/files/share/fonts/\n", build.display()),
    )
    .unwrap();
}

// A profile switched to another Proton build must not run that build's Wine
// on a prefix the old build set up: it would "update" the prefix.
#[test]
fn prefix_proton_prefers_the_build_that_set_up_the_prefix() {
    let tmp = tempdir().unwrap();
    let owner = fake_proton(tmp.path());
    let owner_dir = Path::new(&owner).parent().unwrap().to_path_buf();
    let compat = tmp.path().join("compatdata/287700");
    write_config_info(&compat, &owner_dir);

    let resolved = resolve_prefix_proton(&compat.join("pfx"), || {
        Some("/profile/Proton/proton".to_string())
    });

    assert_eq!(resolved, Some(owner_dir.to_string_lossy().into_owned()));
}

#[test]
fn prefix_proton_falls_back_to_the_profile_when_the_owner_build_has_no_wine() {
    let tmp = tempdir().unwrap();
    let incomplete = tmp.path().join("Proton - Incomplete");
    fs::create_dir_all(incomplete.join("files/bin")).unwrap();
    let compat = tmp.path().join("compatdata/287700");
    write_config_info(&compat, &incomplete);
    let profile = || Some("/profile/Proton/proton".to_string());

    assert_eq!(
        resolve_prefix_proton(&compat, profile),
        Some("/profile/Proton/proton".to_string())
    );
    assert_eq!(
        resolve_prefix_proton(&tmp.path().join("no-config"), profile),
        Some("/profile/Proton/proton".to_string())
    );
    assert_eq!(resolve_prefix_proton(&compat, || None), None);
}

// YAN-2843: an explicit repair names the build it runs with, and only a
// build with both Wine binaries counts as usable.
#[test]
fn proton_build_name_is_the_build_directory_never_a_path() {
    let tmp = tempdir().unwrap();
    let launcher = fake_proton(tmp.path());
    let root = Path::new(&launcher).parent().unwrap();

    assert_eq!(
        proton_build_name(&launcher).as_deref(),
        Some("Proton - Fake")
    );
    assert_eq!(
        proton_build_name(root.to_str().unwrap()).as_deref(),
        Some("Proton - Fake")
    );
    assert_eq!(proton_build_name("relative/proton"), None);
    let hostile = tmp.path().join("Evil\u{202E}\nName");
    assert_eq!(
        proton_build_name(&format!("{}/proton", hostile.display())).as_deref(),
        Some("EvilName")
    );
    let long = tmp.path().join("P".repeat(100));
    fs::create_dir_all(&long).unwrap();
    assert_eq!(
        proton_build_name(long.to_str().unwrap()).map(|name| name.chars().count()),
        Some(64)
    );
    assert_eq!(proton_build_name("  "), None);
}

#[test]
fn proton_build_is_usable_only_with_both_wine_binaries() {
    let tmp = tempdir().unwrap();
    let launcher = fake_proton(tmp.path());
    let incomplete = tmp.path().join("Incomplete");
    fs::create_dir_all(incomplete.join("files/bin")).unwrap();
    make_fake_binary(&incomplete.join("files/bin"), "wine", "#!/bin/sh\n");

    assert!(proton_build_is_usable(&launcher));
    assert!(!proton_build_is_usable(incomplete.to_str().unwrap()));
    assert!(!proton_build_is_usable("/nonexistent/Proton/proton"));
    assert!(!proton_build_is_usable(""));
}
