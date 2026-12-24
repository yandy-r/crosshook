//! Tests for the `host_scripts` module.

use std::fs;
use std::io::Read as _;
use std::os::unix::fs::{symlink, PermissionsExt as _};
use std::path::{Path, PathBuf};

use super::super::host_scripts::stage_host_scripts_in;
use super::super::{open_private_dir, CandidateRoot, LogDirCandidate, PrivateDir};
use crate::runtime_helpers::RuntimeHelper;

fn bundled_helpers() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime-helpers")
}

fn private_dir(root: &Path) -> PrivateDir {
    open_private_dir(&LogDirCandidate {
        root: root.to_path_buf(),
        relative: vec!["crosshook", "runtime-helpers"],
        kind: CandidateRoot::State,
    })
    .expect("private dir")
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn staged_helpers_are_private_complete_and_runnable() {
    let root = tempfile::tempdir().expect("root");
    let dir = private_dir(root.path());
    // Staging twice refreshes the same three files and leaves no temp file.
    for _ in 0..2 {
        stage_host_scripts_in(&dir, &bundled_helpers()).expect("stage");
    }

    let mut expected: Vec<&str> = RuntimeHelper::ALL
        .iter()
        .map(RuntimeHelper::file_name)
        .collect();
    expected.sort_unstable();
    assert_eq!(names(dir.path()), expected);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(dir.path()), 0o700);
    for name in expected {
        let staged = dir.path().join(name);
        assert_eq!(mode(&staged), 0o600, "{name}");
        assert_eq!(
            fs::read(&staged).unwrap(),
            fs::read(bundled_helpers().join(name)).unwrap(),
            "{name}"
        );
    }

    // The staged helper finds its library next to it and parses arguments.
    let output = std::process::Command::new("bash")
        .arg(
            dir.path()
                .join(RuntimeHelper::SteamLaunchHelper.file_name()),
        )
        .arg("--bogus")
        .env_remove("FLATPAK_ID")
        .output()
        .expect("run staged helper");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("[steam-helper] Unknown argument: --bogus"),
        "{stderr}"
    );
}

#[test]
fn restaging_keeps_a_running_helper_intact_and_never_follows_a_symlink() {
    let root = tempfile::tempdir().expect("root");
    let dir = private_dir(root.path());
    let running = RuntimeHelper::SteamLaunchHelper.file_name();
    let planted = RuntimeHelper::SteamHelperCommon.file_name();
    fs::write(dir.path().join(running), "old helper").unwrap();
    let mut open_helper = fs::File::open(dir.path().join(running)).unwrap();
    let victim = root.path().join("victim");
    fs::write(&victim, "untouched").unwrap();
    symlink(&victim, dir.path().join(planted)).unwrap();

    stage_host_scripts_in(&dir, &bundled_helpers()).expect("stage");

    let mut seen = String::new();
    open_helper.read_to_string(&mut seen).unwrap();
    assert_eq!(seen, "old helper");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
    assert!(fs::symlink_metadata(dir.path().join(planted))
        .unwrap()
        .is_file());
}

#[test]
fn a_missing_source_helper_fails_the_staging() {
    let root = tempfile::tempdir().expect("root");
    let source = tempfile::tempdir().expect("source");
    let dir = private_dir(root.path());
    assert!(stage_host_scripts_in(&dir, source.path()).is_err());
    assert!(names(dir.path()).is_empty());
}
