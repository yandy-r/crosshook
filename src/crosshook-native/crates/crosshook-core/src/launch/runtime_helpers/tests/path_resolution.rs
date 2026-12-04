use std::fs;
use std::path::{Path, PathBuf};

use crate::launch::runtime_helpers::path_resolution::{
    attach_log_stdio, resolve_proton_paths_with, resolve_wine_prefix_path_with, ResolvedProtonPaths,
};
use crate::platform::FakeHostPathProbe;

#[test]
fn attach_log_stdio_appends_to_existing_log() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let log_path = temp_dir.path().join("game.log");
    fs::write(&log_path, "").expect("pre-create log");

    let mut command = tokio::process::Command::new("true");
    attach_log_stdio(&mut command, &log_path).expect("attach existing log");
}

#[test]
fn attach_log_stdio_fails_when_log_is_missing_and_does_not_create_it() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let log_path = temp_dir.path().join("missing.log");
    let nested_log_path = temp_dir.path().join("missing-dir").join("game.log");

    let mut command = tokio::process::Command::new("true");
    assert!(attach_log_stdio(&mut command, &log_path).is_err());
    assert!(!log_path.exists());

    assert!(attach_log_stdio(&mut command, &nested_log_path).is_err());
    assert!(!nested_log_path.parent().expect("parent").exists());
}

#[test]
fn attach_log_stdio_refuses_symlink_and_leaves_target_untouched() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let target_path = temp_dir.path().join("victim.txt");
    fs::write(&target_path, "original").expect("write target");
    let log_path = temp_dir.path().join("game.log");
    std::os::unix::fs::symlink(&target_path, &log_path).expect("plant symlink");

    let mut command = tokio::process::Command::new("true");
    assert!(attach_log_stdio(&mut command, &log_path).is_err());
    assert_eq!(fs::read_to_string(&target_path).unwrap(), "original");
}

const HOST_ONLY_PREFIX: &str = "/crosshook-yan3095-host-only/compatdata/12345";

#[test]
fn a_host_only_compat_data_root_resolves_its_host_pfx_child_under_flatpak() {
    let pfx = format!("{HOST_ONLY_PREFIX}/pfx");
    let probe = FakeHostPathProbe::default()
        .with_dir(HOST_ONLY_PREFIX)
        .with_dir(&pfx);

    assert_eq!(
        resolve_wine_prefix_path_with(Path::new(HOST_ONLY_PREFIX), &probe, true),
        PathBuf::from(&pfx)
    );
    assert_eq!(
        resolve_proton_paths_with(Path::new(HOST_ONLY_PREFIX), &probe, true),
        ResolvedProtonPaths {
            wine_prefix_path: PathBuf::from(&pfx),
            compat_data_path: PathBuf::from(HOST_ONLY_PREFIX),
        }
    );
}

#[test]
fn a_host_only_prefix_without_a_pfx_child_resolves_to_itself() {
    let probe = FakeHostPathProbe::default().with_dir(HOST_ONLY_PREFIX);

    assert_eq!(
        resolve_proton_paths_with(Path::new(HOST_ONLY_PREFIX), &probe, true),
        ResolvedProtonPaths {
            wine_prefix_path: PathBuf::from(HOST_ONLY_PREFIX),
            compat_data_path: PathBuf::from(HOST_ONLY_PREFIX),
        }
    );
}

#[test]
fn the_host_view_is_not_consulted_outside_flatpak() {
    let pfx = format!("{HOST_ONLY_PREFIX}/pfx");
    let probe = FakeHostPathProbe::default()
        .with_dir(HOST_ONLY_PREFIX)
        .with_dir(&pfx);

    assert_eq!(
        resolve_wine_prefix_path_with(Path::new(HOST_ONLY_PREFIX), &probe, false),
        PathBuf::from(HOST_ONLY_PREFIX)
    );
}

#[test]
fn a_sandbox_visible_prefix_ignores_the_host_view() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let pfx = temp_dir.path().join("pfx");
    // The probe claims a host `pfx`; the sandbox view of a visible prefix wins.
    let probe = FakeHostPathProbe::default().with_dir(&pfx.to_string_lossy());

    assert_eq!(
        resolve_wine_prefix_path_with(temp_dir.path(), &probe, true),
        temp_dir.path()
    );
    fs::create_dir_all(&pfx).expect("pfx");
    assert_eq!(
        resolve_wine_prefix_path_with(temp_dir.path(), &probe, true),
        pfx
    );
}

#[test]
fn a_pfx_path_resolves_to_itself_without_the_host_view() {
    let pfx = format!("{HOST_ONLY_PREFIX}/pfx");
    let probe = FakeHostPathProbe::default();

    assert_eq!(
        resolve_proton_paths_with(Path::new(&pfx), &probe, true),
        ResolvedProtonPaths {
            wine_prefix_path: PathBuf::from(&pfx),
            compat_data_path: PathBuf::from(HOST_ONLY_PREFIX),
        }
    );
}

#[test]
fn a_relative_prefix_never_consults_the_host_view() {
    let probe = FakeHostPathProbe::default().with_dir("relative/prefix/pfx");

    assert_eq!(
        resolve_wine_prefix_path_with(Path::new("relative/prefix"), &probe, true),
        PathBuf::from("relative/prefix")
    );
}
