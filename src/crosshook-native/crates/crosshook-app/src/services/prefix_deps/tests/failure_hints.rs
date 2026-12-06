//! YAN-2846: a failed check or install names a fixed, path-free cause seen in
//! the tool's output, never the output itself.

use crosshook_core::prefix_deps::runner::MSG_HINT_WINE_CANNOT_START;
use crosshook_core::prefix_deps::DependencyState;

use super::helpers::{Harness, ToolScript, PROFILE};
use super::install::{drain, packages, raw_prefix};
use crate::jobs::JobRegistry;

const LOADER_ERROR: &str =
    "echo '/home/someone/GE-Proton11-16/files/bin/wine: cannot execute: required file not found' >&2";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_check_names_the_cause_without_its_output() {
    let h = Harness::new();
    let script = h.dir.path().join("broken-tricks");
    std::fs::write(&script, format!("#!/bin/sh\n{LOADER_ERROR}\nexit 1\n")).unwrap();
    super::helpers::set_mode(&script, 0o755);
    let service = h.service(JobRegistry::default(), &script.to_string_lossy());

    let error = service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .expect_err("the tool failed");

    assert_eq!(
        error.message(),
        format!("process failed (exit code 1): {MSG_HINT_WINE_CANNOT_START}")
    );
    assert!(!error.message().contains("/home/"));
    assert!(!error.message().contains("omitted"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_install_records_the_cause_as_its_error() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript {
        install_exit: 1,
        before_install: Some(LOADER_ERROR.to_string()),
        ..ToolScript::default()
    });
    let service = h.service(JobRegistry::default(), &tool);

    let mut run = service
        .start_install(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap();
    let (_, completion) = drain(&mut run).await;

    let expected = format!("dependency install failed: {MSG_HINT_WINE_CANNOT_START}");
    assert!(!completion.outcome.install_succeeded);
    assert_eq!(
        completion.outcome.install_error.as_deref(),
        Some(expected.as_str())
    );
    let cached = service
        .dependency_status(PROFILE.to_string(), raw_prefix(&h))
        .await
        .unwrap();
    assert_eq!(cached[0].state, DependencyState::InstallFailed);
    assert_eq!(cached[0].last_error.as_deref(), Some(expected.as_str()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_install_without_a_known_cause_has_no_error_text() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript {
        install_exit: 1,
        before_install: Some("echo 'some other failure at /home/someone/x' >&2".to_string()),
        ..ToolScript::default()
    });
    let service = h.service(JobRegistry::default(), &tool);

    let mut run = service
        .start_install(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap();
    let (_, completion) = drain(&mut run).await;

    assert!(!completion.outcome.install_succeeded);
    assert_eq!(completion.outcome.install_error, None);
}
