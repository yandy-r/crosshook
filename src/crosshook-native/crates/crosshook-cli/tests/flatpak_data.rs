//! The CLI's Flatpak data step, run as a real process with `FLATPAK_ID` set
//! (how `flatpak run` marks the sandbox) and the per-app XDG layout.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// Runs the CLI as if inside the Flatpak: host home at `<root>/home`, the
/// per-app XDG directories under `<root>/home/.var/app/<id>`.
fn run_in_flatpak(root: &Path, extra_env: &[(&str, &str)], args: &[&str]) -> Output {
    let app = root.join("home/.var/app/dev.crosshook.CrossHook");
    let mut command = Command::new(env!("CARGO_BIN_EXE_crosshook"));
    command
        .env_clear()
        .current_dir(root)
        .env("FLATPAK_ID", "dev.crosshook.CrossHook")
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", app.join("config"))
        .env("XDG_DATA_HOME", app.join("data"))
        .env("XDG_CACHE_HOME", app.join("cache"))
        .env("XDG_STATE_HOME", app.join(".local/state"))
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("PATH", "/usr/bin:/bin")
        .args(args);
    for (key, value) in extra_env {
        command.env(key, value);
    }
    command.output().expect("run CLI")
}

/// A host config tree with one profile, as an existing install leaves it.
fn host_profile(root: &Path, name: &str) {
    let profiles = root.join("home/.config/crosshook/profiles");
    fs::create_dir_all(&profiles).expect("host profiles dir");
    fs::write(
        profiles.join(format!("{name}.toml")),
        "[game]\nname = \"Host Game\"\nexecutable_path = \"/bin/true\"\n\n[launch]\nmethod = \"native\"\n",
    )
    .expect("host profile");
    fs::create_dir_all(root.join("run")).expect("runtime dir");
}

fn sandbox_config(root: &Path) -> std::path::PathBuf {
    root.join("home/.var/app/dev.crosshook.CrossHook/config/crosshook")
}

#[test]
fn help_version_and_completions_leave_the_sandbox_untouched() {
    let root = tempfile::tempdir().expect("tempdir");
    host_profile(root.path(), "host-game");

    for args in [&["--version"][..], &["--help"], &["completions", "bash"]] {
        let output = run_in_flatpak(root.path(), &[], args);
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    assert!(
        !root.path().join("home/.var").exists(),
        "a command that uses no data must not import into the sandbox"
    );
}

#[test]
fn first_data_command_imports_host_data_in_isolation_mode() {
    let root = tempfile::tempdir().expect("tempdir");
    host_profile(root.path(), "host-game");

    let output = run_in_flatpak(root.path(), &[], &["profile", "list"]);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    assert!(stdout.contains("host-game"), "{stdout}");
    assert!(sandbox_config(root.path())
        .join("profiles/host-game.toml")
        .is_file());
    assert!(root
        .path()
        .join("home/.config/crosshook/profiles/host-game.toml")
        .is_file());
}

#[test]
fn host_xdg_opt_in_reads_the_host_tree_without_importing() {
    let root = tempfile::tempdir().expect("tempdir");
    host_profile(root.path(), "host-game");

    let output = run_in_flatpak(
        root.path(),
        &[("CROSSHOOK_FLATPAK_HOST_XDG", "1")],
        &["profile", "list"],
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    assert!(stdout.contains("host-game"), "{stdout}");
    assert!(
        stdout.contains(
            &*root
                .path()
                .join("home/.config/crosshook/profiles")
                .to_string_lossy()
        ),
        "{stdout}"
    );
    assert!(!sandbox_config(root.path()).exists());
}
