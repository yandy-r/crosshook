use std::fs;

use tempfile::tempdir;

use super::{fake_proton, make_fake_binary, winetricks_check};
use crate::prefix_deps::runner::check::build_check_command_with;
use crate::prefix_deps::runner::{check_installed, CHECK_SCOPE_ENV};
use crate::prefix_deps::{PrefixDepsError, PrefixDepsTool};

#[tokio::test]
async fn check_installed_parses_whitespace_output() {
    let tmp = tempdir().unwrap();
    let binary = make_fake_binary(
        tmp.path(),
        "winetricks",
        "#!/bin/sh\necho 'vcrun2019 dotnet48'\n",
    );
    // Create a fake prefix directory (resolve_wine_prefix_path will look for pfx/).
    let pfx = tmp.path().join("pfx");
    fs::create_dir_all(&pfx).unwrap();

    let result = check_installed(winetricks_check(
        &binary,
        tmp.path().to_str().unwrap(),
        Some(&fake_proton(tmp.path())),
    ))
    .await;
    assert!(result.is_ok(), "error: {:?}", result.err());
    let packages = result.unwrap();
    assert_eq!(packages, vec!["vcrun2019", "dotnet48"]);
}

/// Full argv (program first) of a built command.
fn argv(command: &tokio::process::Command) -> Vec<String> {
    let std = command.as_std();
    std::iter::once(std.get_program())
        .chain(std.get_args())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn check_command_flatpak_argv_has_watch_bus_after_host() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let binary = "/opt/tools/check-tool";

    let command = build_check_command_with(
        binary,
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        None,
        true,
    )
    .unwrap();

    let argv = argv(&command);
    assert_eq!(argv[0..3], ["flatpak-spawn", "--host", "--watch-bus"]);
    assert_eq!(argv[argv.len() - 2..], [binary, "list-installed"]);
    let expected_prefix = fs::canonicalize(tmp.path().join("pfx")).unwrap();
    assert!(
        argv.contains(&format!("--env=WINEPREFIX={}", expected_prefix.display())),
        "missing WINEPREFIX env arg: {argv:?}"
    );
}

#[test]
fn check_command_flatpak_protontricks_argv_has_app_id_before_list_installed() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let binary = "/opt/tools/check-tool";

    let command = build_check_command_with(
        binary,
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Protontricks,
        Some("12345"),
        None,
        None,
        true,
    )
    .unwrap();

    let argv = argv(&command);
    assert_eq!(argv[0..3], ["flatpak-spawn", "--host", "--watch-bus"]);
    assert_eq!(argv[argv.len() - 3..], [binary, "12345", "list-installed"]);
}

#[test]
fn check_command_native_runs_binary_directly() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();

    let command = build_check_command_with(
        "/opt/tools/check-tool",
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        None,
        false,
    )
    .unwrap();

    assert_eq!(argv(&command), ["/opt/tools/check-tool", "list-installed"]);
}

#[test]
fn check_command_protontricks_requires_app_id() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();

    let result = build_check_command_with(
        "/opt/tools/check-tool",
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Protontricks,
        None,
        None,
        None,
        true,
    );

    assert!(matches!(
        result,
        Err(crate::prefix_deps::PrefixDepsError::ValidationError(_))
    ));
}

/// Env a built (non-Flatpak) command sets.
fn env_of(command: &tokio::process::Command, key: &str) -> Option<String> {
    command
        .as_std()
        .get_envs()
        .find(|(name, _)| *name == key)
        .and_then(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()))
}

/// YAN-2832: the scope marker reaches the check's process (and, through the
/// environment, every process it starts).
#[test]
fn scoped_check_exports_the_scope_marker() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();

    let command = build_check_command_with(
        "/opt/tools/check-tool",
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        Some("scope-1"),
        false,
    )
    .unwrap();

    assert_eq!(
        env_of(&command, CHECK_SCOPE_ENV).as_deref(),
        Some("scope-1")
    );
}

/// YAN-2832: under Flatpak the marker is passed to the host child with
/// `--env`, before the program.
#[test]
fn flatpak_scoped_check_passes_the_scope_marker_to_the_host() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();

    let command = build_check_command_with(
        "/opt/tools/check-tool",
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        Some("scope-1"),
        true,
    )
    .unwrap();

    let argv = argv(&command);
    let env_arg = format!("--env={CHECK_SCOPE_ENV}=scope-1");
    let env_at = argv
        .iter()
        .position(|arg| *arg == env_arg)
        .expect("scope --env");
    let program_at = argv
        .iter()
        .position(|arg| arg == "/opt/tools/check-tool")
        .expect("program");
    assert!(env_at < program_at, "{argv:?}");
}

#[test]
fn unscoped_check_sets_no_scope_marker() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();

    let command = build_check_command_with(
        "/opt/tools/check-tool",
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        None,
        false,
    )
    .unwrap();

    assert_eq!(env_of(&command, CHECK_SCOPE_ENV), None);
}

#[tokio::test]
async fn malformed_scope_is_refused_before_anything_runs() {
    let tmp = tempdir().unwrap();
    let marker = tmp.path().join("ran");
    let binary = make_fake_binary(
        tmp.path(),
        "winetricks",
        &format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    );
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();

    for scope in ["", "a b", "x*", "$(id)", &"a".repeat(65)] {
        let mut request = winetricks_check(
            &binary,
            tmp.path().to_str().unwrap(),
            Some(&fake_proton(tmp.path())),
        );
        request.scope = Some(scope.to_string());
        let result = check_installed(request).await;
        assert!(
            matches!(result, Err(PrefixDepsError::ValidationError(_))),
            "{scope:?}: {result:?}"
        );
    }
    assert!(!marker.exists(), "the tool ran with a malformed scope");
}
