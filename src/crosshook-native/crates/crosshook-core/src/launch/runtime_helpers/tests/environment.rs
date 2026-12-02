//! YAN-2833: host children never get an empty `DISPLAY`; under Flatpak they
//! get the host session's value, not the sandbox's.

use std::collections::BTreeMap;

use crate::launch::runtime_helpers::environment::{
    host_environment_map_with, resolve_host_display_with,
};
use crate::platform::host_command_with_env_and_directory_inner;
use crate::platform::host_command_with_env_and_directory_lifecycle_inner;

fn no_host_lookup() -> Option<String> {
    panic!("host lookup must not run outside Flatpak")
}

fn args(cmd: &tokio::process::Command) -> Vec<String> {
    cmd.as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn flatpak_wayland_sandbox_uses_host_display() {
    assert_eq!(
        resolve_host_display_with(true, None, || Some(":0".to_string())).as_deref(),
        Some(":0")
    );
}

#[test]
fn flatpak_x11_sandbox_display_is_replaced_by_host_display() {
    // Flatpak remaps the host X socket to `:99` inside the sandbox.
    assert_eq!(
        resolve_host_display_with(true, Some(":99.0"), || Some(":0".to_string())).as_deref(),
        Some(":0")
    );
}

#[test]
fn flatpak_without_host_display_omits_display() {
    assert_eq!(resolve_host_display_with(true, None, || None), None);
    assert_eq!(
        resolve_host_display_with(true, Some(":99.0"), || None),
        None
    );
    assert_eq!(
        resolve_host_display_with(true, None, || Some("  ".to_string())),
        None
    );
}

#[test]
fn native_uses_process_display_without_host_lookup() {
    assert_eq!(
        resolve_host_display_with(false, Some(":1"), no_host_lookup).as_deref(),
        Some(":1")
    );
    assert_eq!(
        resolve_host_display_with(false, Some(""), no_host_lookup),
        None
    );
    assert_eq!(resolve_host_display_with(false, None, no_host_lookup), None);
}

#[test]
fn host_environment_map_omits_unknown_display() {
    let map = host_environment_map_with(None);
    assert!(!map.contains_key("DISPLAY"));
    assert!(map.contains_key("WAYLAND_DISPLAY"));
    assert!(map.contains_key("XDG_RUNTIME_DIR"));
}

#[test]
fn host_environment_map_carries_resolved_display() {
    let map = host_environment_map_with(Some(":0".to_string()));
    assert_eq!(map.get("DISPLAY").map(String::as_str), Some(":0"));
}

#[test]
fn flatpak_spawn_argv_never_carries_empty_display() {
    let no_custom = BTreeMap::new();
    let env = host_environment_map_with(None);
    for cmd in [
        host_command_with_env_and_directory_inner("proton", &env, None, true, &no_custom),
        host_command_with_env_and_directory_lifecycle_inner(
            "winetricks",
            &env,
            None,
            true,
            &no_custom,
        ),
    ] {
        let argv = args(&cmd);
        assert!(
            !argv.iter().any(|arg| arg.starts_with("--env=DISPLAY=")),
            "unexpected DISPLAY in {argv:?}"
        );
    }
}

#[test]
fn flatpak_spawn_argv_passes_host_display() {
    let no_custom = BTreeMap::new();
    let env = host_environment_map_with(Some(":0".to_string()));
    let cmd =
        host_command_with_env_and_directory_lifecycle_inner("proton", &env, None, true, &no_custom);
    let argv = args(&cmd);
    assert!(argv.contains(&"--env=DISPLAY=:0".to_string()), "{argv:?}");
    assert!(!argv.contains(&"--env=DISPLAY=".to_string()), "{argv:?}");
}

#[test]
fn native_command_gets_display_through_envs() {
    let no_custom = BTreeMap::new();
    let env = host_environment_map_with(Some(":1".to_string()));
    let cmd = host_command_with_env_and_directory_inner("proton", &env, None, false, &no_custom);
    let display = cmd
        .as_std()
        .get_envs()
        .find(|(key, _)| *key == "DISPLAY")
        .and_then(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()));
    assert_eq!(display.as_deref(), Some(":1"));
}
