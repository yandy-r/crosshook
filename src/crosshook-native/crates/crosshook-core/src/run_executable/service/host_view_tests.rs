//! Validation and prefix provisioning for picks visible only on the host
//! (YAN-1877).

use super::adhoc_prefix::provision_prefix_with;
use super::runner::prepare_run_executable_with;
use super::validation::validate_run_executable_request_with;
use crate::platform::FakeHostPathProbe;
use crate::run_executable::{
    RunExecutableError, RunExecutableRequest, RunExecutableValidationError,
};
use std::path::Path;
use tempfile::tempdir;

const HOST_ONLY: &str = "/crosshook-yan1877-host-only";

fn host_only(name: &str) -> String {
    format!("{HOST_ONLY}/{name}")
}

fn host_only_request() -> RunExecutableRequest {
    RunExecutableRequest {
        executable_path: host_only("tool.exe"),
        proton_path: host_only("proton/proton"),
        prefix_path: host_only("prefix"),
        working_directory: String::new(),
        steam_client_install_path: String::new(),
    }
}

fn host_view() -> FakeHostPathProbe {
    FakeHostPathProbe::default()
        .with_file(&host_only("tool.exe"))
        .with_executable(&host_only("proton/proton"))
        .with_dir(&host_only("prefix"))
}

#[test]
fn validate_run_executable_request_accepts_paths_visible_only_on_the_host() {
    assert!(!Path::new(HOST_ONLY).exists());
    assert_eq!(
        validate_run_executable_request_with(&host_only_request(), &host_view()),
        Ok(())
    );
}

#[test]
fn validate_run_executable_request_reports_kinds_through_the_host_view() {
    let probe = host_view()
        .with_dir(&host_only("dir.exe"))
        .with_file(&host_only("plain-file"));

    let mut request = host_only_request();
    request.executable_path = host_only("gone.exe");
    assert_eq!(
        validate_run_executable_request_with(&request, &probe),
        Err(RunExecutableValidationError::ExecutablePathMissing)
    );

    let mut request = host_only_request();
    request.executable_path = host_only("dir.exe");
    assert_eq!(
        validate_run_executable_request_with(&request, &probe),
        Err(RunExecutableValidationError::ExecutablePathNotFile)
    );

    let mut request = host_only_request();
    request.proton_path = host_only("plain-file");
    assert_eq!(
        validate_run_executable_request_with(&request, &probe),
        Err(RunExecutableValidationError::ProtonPathNotExecutable)
    );

    let mut request = host_only_request();
    request.prefix_path = host_only("plain-file");
    assert_eq!(
        validate_run_executable_request_with(&request, &probe),
        Err(RunExecutableValidationError::PrefixPathNotDirectory)
    );

    let mut request = host_only_request();
    request.prefix_path = host_only("gone");
    assert_eq!(
        validate_run_executable_request_with(&request, &probe),
        Err(RunExecutableValidationError::PrefixPathMissing)
    );
}

#[test]
fn prepare_run_executable_accepts_a_host_only_prefix_under_flatpak() {
    let adhoc_root = tempdir().expect("adhoc root");
    let prepared = prepare_run_executable_with(
        &host_only_request(),
        adhoc_root.path(),
        "run1",
        &host_view(),
        true,
    )
    .expect("prepare");
    assert_eq!(prepared.prefix_path, Path::new(&host_only("prefix")));
    assert!(!prepared.is_throwaway);
    assert!(!Path::new(HOST_ONLY).exists());
}

#[test]
fn prepare_run_executable_rejects_a_host_only_prefix_file_in_validation() {
    let adhoc_root = tempdir().expect("adhoc root");
    let probe = host_view().with_file(&host_only("prefix-file"));
    let mut request = host_only_request();
    request.prefix_path = host_only("prefix-file");
    // Validation already rejects a non-directory prefix.
    assert!(matches!(
        prepare_run_executable_with(&request, adhoc_root.path(), "run1", &probe, true),
        Err(RunExecutableError::Validation(
            RunExecutableValidationError::PrefixPathNotDirectory
        ))
    ));
}

#[test]
fn prepare_run_executable_still_creates_the_throwaway_prefix_in_the_adhoc_root() {
    let adhoc_root = tempdir().expect("adhoc root");
    let mut request = host_only_request();
    request.prefix_path = String::new();
    let prepared =
        prepare_run_executable_with(&request, adhoc_root.path(), "run1", &host_view(), true)
            .expect("prepare");
    assert!(prepared.is_throwaway);
    assert!(prepared.prefix_path.starts_with(adhoc_root.path()));
    assert!(prepared.prefix_path.is_dir());
}

#[test]
fn provision_prefix_maps_a_host_only_file_to_the_existing_error_text() {
    let probe = host_view().with_file(&host_only("prefix-file"));
    let prefix = host_only("prefix-file");
    assert_eq!(
        provision_prefix_with(Path::new(&prefix), &probe, true),
        Err(RunExecutableError::PrefixCreationFailed {
            path: prefix.clone().into(),
            message: "Path exists but is not a directory.".to_string(),
        })
    );
}

#[test]
fn provision_prefix_creates_a_missing_host_only_prefix_on_the_host() {
    // Nothing is visible anywhere, so the host `mkdir -p` runs through
    // `flatpak-spawn`; outside a sandbox it fails with the fixed host text,
    // which proves the host branch ran and nothing was created locally.
    let prefix = host_only("new-prefix");
    assert_eq!(
        provision_prefix_with(Path::new(&prefix), &FakeHostPathProbe::default(), true),
        Err(RunExecutableError::PrefixCreationFailed {
            path: prefix.clone().into(),
            message: crate::platform::HOST_DIRECTORY_CREATION_FAILED.to_string(),
        })
    );
    assert!(!Path::new(HOST_ONLY).exists());
}
