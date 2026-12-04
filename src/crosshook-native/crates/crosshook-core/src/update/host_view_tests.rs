//! Validation of picks visible only on the host (YAN-1877).

use super::*;
use crate::platform::FakeHostPathProbe;
use crate::update::models::UpdateGameRequest;

const HOST_ONLY: &str = "/crosshook-yan1877-host-only";

fn host_only(name: &str) -> String {
    format!("{HOST_ONLY}/{name}")
}

fn host_only_request() -> UpdateGameRequest {
    UpdateGameRequest {
        profile_name: "example-game".to_string(),
        updater_path: host_only("updater.exe"),
        proton_path: host_only("proton/proton"),
        prefix_path: host_only("prefix"),
        steam_client_install_path: String::new(),
    }
}

fn host_view() -> FakeHostPathProbe {
    FakeHostPathProbe::default()
        .with_file(&host_only("updater.exe"))
        .with_executable(&host_only("proton/proton"))
        .with_dir(&host_only("prefix"))
}

#[test]
fn validate_update_request_accepts_paths_visible_only_on_the_host() {
    assert!(!std::path::Path::new(HOST_ONLY).exists());
    assert_eq!(
        validate_update_request_with(&host_only_request(), &host_view()),
        Ok(())
    );
}

#[test]
fn validate_update_request_reports_missing_and_wrong_kinds_through_the_host_view() {
    let probe = host_view()
        .with_dir(&host_only("dir.exe"))
        .with_file(&host_only("plain-file"));

    let mut request = host_only_request();
    request.updater_path = host_only("gone.exe");
    assert_eq!(
        validate_update_request_with(&request, &probe),
        Err(UpdateGameValidationError::UpdaterPathMissing)
    );

    let mut request = host_only_request();
    request.updater_path = host_only("dir.exe");
    assert_eq!(
        validate_update_request_with(&request, &probe),
        Err(UpdateGameValidationError::UpdaterPathNotFile)
    );

    let mut request = host_only_request();
    request.proton_path = host_only("plain-file");
    assert_eq!(
        validate_update_request_with(&request, &probe),
        Err(UpdateGameValidationError::ProtonPathNotExecutable)
    );

    let mut request = host_only_request();
    request.prefix_path = host_only("plain-file");
    assert_eq!(
        validate_update_request_with(&request, &probe),
        Err(UpdateGameValidationError::PrefixPathNotDirectory)
    );

    let mut request = host_only_request();
    request.prefix_path = host_only("gone");
    assert_eq!(
        validate_update_request_with(&request, &probe),
        Err(UpdateGameValidationError::PrefixPathMissing)
    );
}

#[test]
fn validate_update_request_keeps_not_absolute_errors() {
    let mut request = host_only_request();
    request.prefix_path = "relative/prefix".to_string();
    assert_eq!(
        validate_update_request_with(&request, &host_view()),
        Err(UpdateGameValidationError::PrefixPathNotAbsolute)
    );
}
