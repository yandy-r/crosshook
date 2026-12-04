//! Validation of picks visible only on the host (YAN-1877): each check must
//! consult the host view, not only the sandbox view.

use super::*;
use crate::platform::FakeHostPathProbe;
use std::path::Path;
use tempfile::tempdir;

const HOST_ONLY: &str = "/crosshook-yan1877-host-only";

fn host_only(name: &str) -> String {
    format!("{HOST_ONLY}/{name}")
}

fn host_only_request() -> InstallGameRequest {
    InstallGameRequest {
        profile_name: "example-game".to_string(),
        display_name: "Example Game".to_string(),
        installer_path: host_only("setup.exe"),
        trainer_path: host_only("trainer.exe"),
        proton_path: host_only("proton/proton"),
        prefix_path: host_only("prefix"),
        installed_game_executable_path: host_only("game/Game.exe"),
        launcher_icon_path: String::new(),
        custom_cover_art_path: host_only("cover.png"),
        runner_method: String::new(),
        steam_app_id: String::new(),
        custom_portrait_art_path: host_only("portrait.png"),
        custom_background_art_path: host_only("background.png"),
        working_directory: String::new(),
    }
}

fn host_view() -> FakeHostPathProbe {
    FakeHostPathProbe::default()
        .with_file(&host_only("setup.exe"))
        .with_file(&host_only("trainer.exe"))
        .with_executable(&host_only("proton/proton"))
        .with_dir(&host_only("prefix"))
        .with_file(&host_only("game/Game.exe"))
        .with_file(&host_only("cover.png"))
        .with_file(&host_only("portrait.png"))
        .with_file(&host_only("background.png"))
}

#[test]
fn host_only_paths_are_not_visible_in_the_test_process() {
    assert!(!Path::new(HOST_ONLY).exists());
}

#[test]
fn validate_install_request_accepts_paths_visible_only_on_the_host() {
    assert_eq!(
        validate_install_request_with(&host_only_request(), &host_view()),
        Ok(())
    );
}

#[test]
fn validate_install_request_reports_missing_when_the_host_has_no_installer() {
    let probe = FakeHostPathProbe {
        files: host_view()
            .files
            .into_iter()
            .filter(|path| !path.ends_with("setup.exe"))
            .collect(),
        ..host_view()
    };
    assert_eq!(
        validate_install_request_with(&host_only_request(), &probe),
        Err(InstallGameValidationError::InstallerPathMissing)
    );
}

#[test]
fn validate_install_request_reports_not_file_for_a_host_only_directory() {
    let probe = host_view().with_dir(&host_only("setup-dir.exe"));
    let mut request = host_only_request();
    request.installer_path = host_only("setup-dir.exe");
    assert_eq!(
        validate_install_request_with(&request, &probe),
        Err(InstallGameValidationError::InstallerPathNotFile)
    );
}

#[test]
fn validate_install_request_reports_not_file_for_host_only_art_and_trainer_directories() {
    let probe = host_view().with_dir(&host_only("dir"));
    let cases: [(fn(&mut InstallGameRequest), InstallGameValidationError); 5] = [
        (
            |r| r.trainer_path = host_only("dir"),
            InstallGameValidationError::TrainerPathNotFile,
        ),
        (
            |r| r.custom_cover_art_path = host_only("dir"),
            InstallGameValidationError::CustomCoverArtPathNotFile,
        ),
        (
            |r| r.custom_portrait_art_path = host_only("dir"),
            InstallGameValidationError::CustomPortraitArtPathNotFile,
        ),
        (
            |r| r.custom_background_art_path = host_only("dir"),
            InstallGameValidationError::CustomBackgroundArtPathNotFile,
        ),
        (
            |r| r.installed_game_executable_path = host_only("dir"),
            InstallGameValidationError::InstalledGameExecutablePathNotFile,
        ),
    ];
    for (edit, expected) in cases {
        let mut request = host_only_request();
        edit(&mut request);
        assert_eq!(
            validate_install_request_with(&request, &probe),
            Err(expected)
        );
    }
}

#[test]
fn validate_install_request_rejects_a_host_only_prefix_that_is_a_file() {
    let probe = host_view().with_file(&host_only("prefix-file"));
    let mut request = host_only_request();
    request.prefix_path = host_only("prefix-file");
    assert_eq!(
        validate_install_request_with(&request, &probe),
        Err(InstallGameValidationError::PrefixPathNotDirectory)
    );
}

#[test]
fn validate_install_request_keeps_not_absolute_errors_before_any_probe() {
    let mut request = host_only_request();
    request.installer_path = "relative/setup.exe".to_string();
    assert_eq!(
        validate_install_request_with(&request, &host_view()),
        Err(InstallGameValidationError::InstallerPathNotAbsolute)
    );
    let mut request = host_only_request();
    request.prefix_path = "relative/prefix".to_string();
    assert_eq!(
        validate_install_request_with(&request, &host_view()),
        Err(InstallGameValidationError::PrefixPathNotAbsolute)
    );
}

#[test]
fn provision_prefix_accepts_a_host_only_directory_under_flatpak_without_creating_it() {
    let prefix = host_only("prefix");
    assert!(provision_prefix_with(Path::new(&prefix), &host_view(), true).is_ok());
    assert!(!Path::new(HOST_ONLY).exists());
}

#[test]
fn provision_prefix_rejects_a_host_only_file_under_flatpak() {
    let probe = host_view().with_file(&host_only("prefix-file"));
    let prefix = host_only("prefix-file");
    assert!(matches!(
        provision_prefix_with(Path::new(&prefix), &probe, true),
        Err(InstallGameError::PrefixPathExistsAsFile { .. })
    ));
}

#[test]
fn provision_prefix_outside_flatpak_still_creates_the_directory_locally() {
    let temp_dir = tempdir().expect("temp dir");
    let prefix = temp_dir.path().join("new-prefix");
    provision_prefix_with(&prefix, &FakeHostPathProbe::default(), false).expect("provision");
    assert!(prefix.is_dir());
}
