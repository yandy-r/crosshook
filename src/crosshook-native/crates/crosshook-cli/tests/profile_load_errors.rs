//! Exit codes for profile load errors (YAN-1505): only a missing profile
//! exits 3; a corrupt profile exits 1. `launch` and `profile export` agree.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crosshook"))
        .env_clear()
        .current_dir(root)
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("home/.config"))
        .env("XDG_DATA_HOME", root.join("home/.local/share"))
        .env("XDG_STATE_HOME", root.join("home/.local/state"))
        .env("PATH", "/usr/bin:/bin")
        .args(args)
        .output()
        .expect("run CLI")
}

fn setup() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let profiles = root.path().join("home/.config/crosshook/profiles");
    fs::create_dir_all(&profiles).unwrap();
    fs::write(profiles.join("bad.toml"), "[game").unwrap();
    root
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn launch_exits_3_only_for_a_missing_profile() {
    if Path::new("/.flatpak-info").exists() {
        return;
    }
    let root = setup();

    let missing = run(root.path(), &["launch", "--profile", "doesnotexist"]);
    assert_eq!(missing.status.code(), Some(3), "{missing:?}");
    assert!(stderr(&missing).contains("profile \"doesnotexist\" not found"));

    let corrupt = run(root.path(), &["launch", "--profile", "bad"]);
    assert_eq!(corrupt.status.code(), Some(1), "{corrupt:?}");
    let text = stderr(&corrupt);
    assert!(text.contains("failed to load profile \"bad\""), "{text}");
    assert!(!text.contains("not found"), "{text}");
}

#[test]
fn profile_export_exits_3_for_a_missing_profile() {
    if Path::new("/.flatpak-info").exists() {
        return;
    }
    let root = setup();
    let out = root.path().join("out.json");
    let out = out.to_str().unwrap();

    let missing = run(
        root.path(),
        &[
            "profile",
            "export",
            "--profile",
            "doesnotexist",
            "--output",
            out,
        ],
    );
    assert_eq!(missing.status.code(), Some(3), "{missing:?}");

    let corrupt = run(
        root.path(),
        &["profile", "export", "--profile", "bad", "--output", out],
    );
    assert_eq!(corrupt.status.code(), Some(1), "{corrupt:?}");
    assert!(!Path::new(out).exists());
}
