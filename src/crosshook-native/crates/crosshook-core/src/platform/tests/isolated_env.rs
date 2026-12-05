//! Isolated host-command environment for supervised jobs (YAN-1757).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::super::gateway::{
    host_command_with_env_and_directory_lifecycle_inner,
    host_command_with_isolated_env_lifecycle_with,
};
use super::super::host_env_policy::{
    is_native_session_passthrough_key, native_session_passthrough,
};

fn os_pairs(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs
        .iter()
        .map(|(key, value)| (OsString::from(key), OsString::from(value)))
        .collect()
}

fn string_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Test-visible view of the session allow-list rule.
pub(crate) fn is_session_passthrough_key(key: &str) -> bool {
    is_native_session_passthrough_key(key)
}

/// Runs `command` to completion and parses the `env -0` dump it prints.
///
/// `PWD`, `SHLVL` and `_` are dropped: the `sh` running a fake tool script
/// sets them on itself (which ones depends on the shell).
pub(crate) async fn spawned_env(mut command: tokio::process::Command) -> BTreeMap<String, String> {
    let output = command
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .expect("spawn env dump");
    assert!(output.status.success(), "env dump failed: {output:?}");
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            let (key, value) = entry.split_once('=')?;
            (!matches!(key, "PWD" | "SHLVL" | "_")).then(|| (key.to_string(), value.to_string()))
        })
        .collect()
}

/// Absolute path of the executable `env` on the test process's `PATH`.
pub(crate) fn env_binary() -> String {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|dir| dir.join("env"))
        .find(|candidate| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(candidate)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
        .expect("env on PATH")
        .to_string_lossy()
        .into_owned()
}

/// Writes an executable `sh` script that prints its environment (`env -0`).
pub(crate) fn write_env_dump_script(path: &Path) -> PathBuf {
    let quoted_env = format!("'{}'", env_binary().replace('\'', "'\\''"));
    std::fs::write(path, format!("#!/bin/sh\nexec {quoted_env} -0\n"))
        .expect("write env dump script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .expect("chmod env dump script");
    }
    path.to_path_buf()
}

/// Asserts the job child's environment holds only builder-set keys plus
/// allow-listed session keys, and nothing else inherited from the test
/// process (whose `CARGO_*` variables stand in for CrossHook's own).
/// `optional_keys` are builder keys that may be absent (for example
/// `DISPLAY` on a headless host).
pub(crate) fn assert_isolated_job_env(
    child_env: &BTreeMap<String, String>,
    builder_keys: &[&str],
    optional_keys: &[&str],
) {
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
        "cargo test should export CARGO_MANIFEST_DIR to the test process"
    );
    for key in child_env.keys() {
        assert!(
            builder_keys.contains(&key.as_str())
                || optional_keys.contains(&key.as_str())
                || is_native_session_passthrough_key(key),
            "unexpected inherited variable {key} in {child_env:?}"
        );
    }
    for key in builder_keys {
        assert!(
            child_env.contains_key(*key),
            "missing {key} in {child_env:?}"
        );
    }
}

/// Keys every job builder sets from `host_environment_map` (`DISPLAY` and
/// `XAUTHORITY` only when a display is known).
pub(crate) const HOST_ENV_KEYS: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];
pub(crate) const OPTIONAL_HOST_ENV_KEYS: &[&str] = &["DISPLAY", "XAUTHORITY"];

#[test]
fn passthrough_keeps_only_documented_session_variables() {
    let parent = os_pairs(&[
        ("LANG", "de_DE.UTF-8"),
        ("LANGUAGE", "de:en"),
        ("LC_ALL", "de_DE.UTF-8"),
        ("LC_TIME", "C"),
        ("TZ", "Europe/Berlin"),
        ("XAUTHORITY", "/run/user/1000/gdm/Xauthority"),
        ("XDG_DATA_DIRS", "/usr/share"),
        ("XDG_CONFIG_HOME", "/home/u/.config"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("TMPDIR", "/var/tmp/u"),
        ("http_proxy", "http://proxy:3128"),
        ("HTTPS_PROXY", "http://proxy:3128"),
        ("no_proxy", "localhost"),
        ("SSL_CERT_FILE", "/etc/ssl/cert.pem"),
        ("SSL_CERT_DIR", "/etc/ssl/certs"),
        ("DRI_PRIME", "1"),
        ("__NV_PRIME_RENDER_OFFLOAD", "1"),
        ("LD_PRELOAD", "/tmp/evil.so"),
        ("LD_LIBRARY_PATH", "/opt/crosshook/lib"),
        ("RUST_LOG", "debug"),
        ("CARGO_MANIFEST_DIR", "/src"),
        ("WINEDEBUG", "+all"),
        ("PROTON_LOG", "1"),
        ("GTK_THEME", "Adwaita:dark"),
        ("SSH_AUTH_SOCK", "/run/user/1000/ssh"),
        ("XDGX", "no-underscore"),
        ("lc_all", "lowercase"),
        ("LC", "no-suffix-underscore"),
    ]);

    let kept = native_session_passthrough(parent);

    let expected: BTreeMap<OsString, OsString> = os_pairs(&[
        ("LANG", "de_DE.UTF-8"),
        ("LANGUAGE", "de:en"),
        ("LC_ALL", "de_DE.UTF-8"),
        ("LC_TIME", "C"),
        ("TZ", "Europe/Berlin"),
        ("XAUTHORITY", "/run/user/1000/gdm/Xauthority"),
        ("XDG_DATA_DIRS", "/usr/share"),
        ("XDG_CONFIG_HOME", "/home/u/.config"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("TMPDIR", "/var/tmp/u"),
        ("http_proxy", "http://proxy:3128"),
        ("HTTPS_PROXY", "http://proxy:3128"),
        ("no_proxy", "localhost"),
        ("SSL_CERT_FILE", "/etc/ssl/cert.pem"),
        ("SSL_CERT_DIR", "/etc/ssl/certs"),
    ])
    .into_iter()
    .collect();
    assert_eq!(kept, expected);
}

#[tokio::test]
async fn native_isolated_command_gets_exactly_builder_env_plus_session_passthrough() {
    let parent = os_pairs(&[
        ("LANG", "en_US.UTF-8"),
        ("LC_MESSAGES", "C"),
        ("XDG_DATA_HOME", "/home/u/.local/share"),
        ("XAUTHORITY", "/home/u/.Xauthority"),
        ("LD_PRELOAD", "/tmp/evil.so"),
        ("CROSSHOOK_INTERNAL", "secret"),
        ("PATH", "/parent/bin"),
        ("XDG_RUNTIME_DIR", "/parent/runtime"),
    ]);
    let envs = string_map(&[
        ("PATH", "/usr/bin:/bin"),
        ("HOME", "/home/u"),
        ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ("WINEPREFIX", "/home/u/pfx"),
    ]);

    let mut command =
        host_command_with_isolated_env_lifecycle_with(&env_binary(), &envs, None, false, parent);
    command.arg("-0");
    let child_env = spawned_env(command).await;

    let expected = string_map(&[
        ("LANG", "en_US.UTF-8"),
        ("LC_MESSAGES", "C"),
        ("XDG_DATA_HOME", "/home/u/.local/share"),
        ("XAUTHORITY", "/home/u/.Xauthority"),
        // Builder values win over the parent's.
        ("PATH", "/usr/bin:/bin"),
        ("HOME", "/home/u"),
        ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ("WINEPREFIX", "/home/u/pfx"),
    ]);
    assert_eq!(child_env, expected);
}

#[tokio::test]
async fn native_isolated_command_with_empty_parent_gets_only_builder_env() {
    let envs = string_map(&[("PATH", "/usr/bin:/bin"), ("WINEPREFIX", "/pfx")]);
    let mut command =
        host_command_with_isolated_env_lifecycle_with(&env_binary(), &envs, None, false, []);
    command.arg("-0");

    assert_eq!(spawned_env(command).await, envs);
}

#[test]
fn native_isolated_command_sets_working_directory() {
    let command = host_command_with_isolated_env_lifecycle_with(
        &env_binary(),
        &BTreeMap::new(),
        Some("/tmp"),
        false,
        [],
    );
    assert_eq!(command.as_std().get_current_dir(), Some(Path::new("/tmp")));
}

#[test]
fn flatpak_isolated_command_matches_existing_lifecycle_argv_and_passes_no_session_vars() {
    let envs = string_map(&[("PATH", "/usr/bin:/bin"), ("WINEPREFIX", "/pfx")]);
    let parent = os_pairs(&[("LANG", "en_US.UTF-8"), ("XAUTHORITY", "/sandbox/xauth")]);

    let isolated = host_command_with_isolated_env_lifecycle_with(
        "/opt/proton/proton",
        &envs,
        Some("/games/x"),
        true,
        parent,
    );
    let lifecycle = host_command_with_env_and_directory_lifecycle_inner(
        "/opt/proton/proton",
        &envs,
        Some("/games/x"),
        true,
        &BTreeMap::new(),
    );

    let argv = |command: &tokio::process::Command| -> Vec<String> {
        std::iter::once(command.as_std().get_program())
            .chain(command.as_std().get_args())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(argv(&isolated), argv(&lifecycle));
    assert_eq!(isolated.as_std().get_envs().count(), 0);
}
