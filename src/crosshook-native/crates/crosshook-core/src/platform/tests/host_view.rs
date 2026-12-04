//! Sandbox-or-host path view (YAN-1877).

use std::path::Path;

use crate::platform::host_view::host_mkdir_command;
use crate::platform::{
    ensure_directory_visible_or_host_with, path_exists_visible_or_host_with,
    path_is_dir_visible_or_host_with, path_is_executable_visible_or_host_with,
    path_is_file_visible_or_host_with, EnsureDirectoryError, FakeHostPathProbe,
    HOST_DIRECTORY_CREATION_FAILED,
};

const HOST_ONLY: &str = "/crosshook-yan1877-host-only";

#[test]
fn host_only_paths_pass_only_through_the_probe() {
    let file = format!("{HOST_ONLY}/file");
    let dir = format!("{HOST_ONLY}/dir");
    let exe = format!("{HOST_ONLY}/exe");
    assert!(!Path::new(HOST_ONLY).exists());

    let empty = FakeHostPathProbe::default();
    for path in [&file, &dir, &exe] {
        assert!(!path_exists_visible_or_host_with(&empty, path));
    }

    let probe = FakeHostPathProbe::default()
        .with_file(&file)
        .with_dir(&dir)
        .with_executable(&exe);
    assert!(path_exists_visible_or_host_with(&probe, &file));
    assert!(path_exists_visible_or_host_with(&probe, &dir));
    assert!(path_is_file_visible_or_host_with(&probe, &file));
    assert!(!path_is_file_visible_or_host_with(&probe, &dir));
    assert!(path_is_dir_visible_or_host_with(&probe, &dir));
    assert!(!path_is_dir_visible_or_host_with(&probe, &file));
    assert!(path_is_executable_visible_or_host_with(&probe, &exe));
    assert!(!path_is_executable_visible_or_host_with(&probe, &file));
}

#[test]
fn sandbox_visible_paths_pass_without_the_probe() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let file = temp_dir.path().join("file");
    std::fs::write(&file, b"x").expect("file");
    let empty = FakeHostPathProbe::default();
    assert!(path_is_file_visible_or_host_with(
        &empty,
        &file.to_string_lossy()
    ));
    assert!(path_is_dir_visible_or_host_with(
        &empty,
        &temp_dir.path().to_string_lossy()
    ));
    assert!(!path_exists_visible_or_host_with(&empty, ""));
}

#[test]
fn ensure_directory_accepts_a_host_only_directory_under_flatpak() {
    let dir = format!("{HOST_ONLY}/prefix");
    let probe = FakeHostPathProbe::default().with_dir(&dir);
    assert_eq!(
        ensure_directory_visible_or_host_with(Path::new(&dir), &probe, true),
        Ok(())
    );
    assert!(!Path::new(HOST_ONLY).exists());
}

#[test]
fn ensure_directory_rejects_a_host_only_file_under_flatpak() {
    let file = format!("{HOST_ONLY}/prefix");
    let probe = FakeHostPathProbe::default().with_file(&file);
    assert_eq!(
        ensure_directory_visible_or_host_with(Path::new(&file), &probe, true),
        Err(EnsureDirectoryError::ExistsAsFile)
    );
}

#[test]
fn ensure_directory_handles_sandbox_visible_paths_locally() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let file = temp_dir.path().join("file");
    std::fs::write(&file, b"x").expect("file");
    let empty = FakeHostPathProbe::default();
    assert_eq!(
        ensure_directory_visible_or_host_with(&file, &empty, true),
        Err(EnsureDirectoryError::ExistsAsFile)
    );
    let created = temp_dir.path().join("a/b");
    assert_eq!(
        ensure_directory_visible_or_host_with(&created, &empty, false),
        Ok(())
    );
    assert!(created.is_dir());
}

#[test]
fn ensure_directory_runs_the_host_mkdir_when_nothing_sees_the_path_under_flatpak() {
    // Outside a sandbox the `flatpak-spawn` run fails; the fixed host text
    // proves the host branch ran and nothing was created locally.
    let dir = format!("{HOST_ONLY}/new-prefix");
    assert_eq!(
        ensure_directory_visible_or_host_with(Path::new(&dir), &FakeHostPathProbe::default(), true),
        Err(EnsureDirectoryError::CreationFailed(
            HOST_DIRECTORY_CREATION_FAILED.to_string()
        ))
    );
    assert!(!Path::new(HOST_ONLY).exists());
}

#[test]
fn host_mkdir_command_is_mkdir_p_through_the_gateway() {
    let flatpak = host_mkdir_command(Path::new("/srv/games/prefix"), true).expect("command");
    let argv: Vec<String> = std::iter::once(flatpak.get_program())
        .chain(flatpak.get_args())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(argv.first().map(String::as_str), Some("flatpak-spawn"));
    assert!(argv.contains(&"--host".to_string()));
    assert!(argv.contains(&"--watch-bus".to_string()));
    assert!(argv.ends_with(&[
        "mkdir".to_string(),
        "-p".to_string(),
        "--".to_string(),
        "/srv/games/prefix".to_string()
    ]));

    let error = host_mkdir_command(Path::new("relative"), true).expect_err("relative");
    assert_eq!(error.to_string(), HOST_DIRECTORY_CREATION_FAILED);
}
