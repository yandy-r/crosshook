//! How a gamescope teardown changes the finalizer's report (YAN-1532).
//!
//! A teardown after the game or the parent session ended is a clean exit, with
//! a matching severity and no signal. A user reset is never a success: it has
//! its own summary and takes no version snapshot or known-good tag.

use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::diagnostics::{DiagnosticReport, FailureMode};
use crosshook_core::launch::{
    analyze, LaunchSessionRegistry, SessionKind, TeardownReason, ValidationSeverity,
    METHOD_PROTON_RUN,
};

use super::super::diagnostics::apply_teardown_override;
use super::super::finalizer::SessionGuard;
use super::super::types::{EventPublisher, InjectionLevel, InjectionSource};
use super::finalizer::{
    assert_exited, assert_injections, finish, has_snapshot, is_known_good, only_row, surfaced,
};
use super::helpers::{
    collect_until_exited, exit_code, seeded, session_context, LaunchCase, GUARD_PROFILE,
};

const FATAL_LOG: &str = "err:module:import_dll Library ntdll.dll not found";
const RESET_SUMMARY: &str = "Launch reset by user; gamescope compositor cleaned up.";

fn sigterm() -> ExitStatus {
    ExitStatus::from_raw(15)
}

fn overridden(
    status: ExitStatus,
    log: &str,
    kind: SessionKind,
    reason: TeardownReason,
) -> DiagnosticReport {
    let mut report = analyze(Some(status), log, METHOD_PROTON_RUN);
    apply_teardown_override(&mut report, kind, Some(reason));
    report
}

#[test]
fn a_finished_session_is_a_clean_exit_without_stale_severity_or_signal() {
    for (kind, reason, summary) in [
        (
            SessionKind::Game,
            TeardownReason::WatchdogNaturalExit,
            "Game exited; gamescope compositor cleaned up.",
        ),
        (
            SessionKind::Trainer,
            TeardownReason::LinkedSessionExit,
            "Trainer exited; gamescope compositor cleaned up.",
        ),
    ] {
        // 0x80: the core-dump flag of the wait status.
        let report = overridden(ExitStatus::from_raw(15 | 0x80), "", kind, reason);

        assert_eq!(report.severity, ValidationSeverity::Info);
        assert_eq!(report.summary, summary);
        assert_eq!(report.exit_info.description, summary);
        assert_eq!(report.exit_info.failure_mode, FailureMode::CleanExit);
        assert_eq!(report.exit_info.severity, ValidationSeverity::Info);
        assert_eq!(report.exit_info.signal, None);
        assert_eq!(report.exit_info.signal_name, None);
        assert!(!report.exit_info.core_dumped);
        assert!(report.suggestions.is_empty());
    }
}

/// The same rule `analyze` uses for a clean exit whose log has a known issue.
#[test]
fn a_clean_exit_keeps_the_severity_of_its_pattern_matches() {
    let report = overridden(
        sigterm(),
        FATAL_LOG,
        SessionKind::Game,
        TeardownReason::WatchdogNaturalExit,
    );

    let clean = analyze(Some(exit_code(0)), FATAL_LOG, METHOD_PROTON_RUN);
    assert_eq!(report.pattern_matches, clean.pattern_matches);
    assert_eq!(report.severity, clean.severity);
    assert_eq!(report.exit_info.severity, ValidationSeverity::Info);
}

#[test]
fn a_user_reset_keeps_how_the_process_ended() {
    for (status, failure_mode, severity, signal) in [
        (
            sigterm(),
            FailureMode::Terminated,
            ValidationSeverity::Warning,
            Some(15),
        ),
        (
            ExitStatus::from_raw(11),
            FailureMode::Segfault,
            ValidationSeverity::Fatal,
            Some(11),
        ),
    ] {
        let report = overridden(status, "", SessionKind::Game, TeardownReason::UserRequest);

        assert_eq!(report.summary, RESET_SUMMARY);
        assert_eq!(report.exit_info.description, RESET_SUMMARY);
        assert_eq!(report.exit_info.failure_mode, failure_mode);
        assert_eq!(report.exit_info.severity, severity);
        assert_eq!(report.severity, severity);
        assert_eq!(report.exit_info.signal, signal);
        assert!(report.suggestions.is_empty());
    }
}

/// Gamescope may answer `SIGTERM` with exit code 0; the reset still ended it.
#[test]
fn a_user_reset_with_exit_zero_is_terminated() {
    let report = overridden(
        exit_code(0),
        "",
        SessionKind::Game,
        TeardownReason::UserRequest,
    );

    assert_eq!(report.exit_info.failure_mode, FailureMode::Terminated);
    assert_eq!(report.exit_info.severity, ValidationSeverity::Warning);
    assert_eq!(report.severity, ValidationSeverity::Warning);
}

#[test]
fn other_reasons_leave_the_report_alone() {
    let original = analyze(Some(sigterm()), "", METHOD_PROTON_RUN);
    for reason in [
        Some(TeardownReason::ReceiverClosed),
        Some(TeardownReason::NaturalExit),
        None,
    ] {
        let mut report = original.clone();
        apply_teardown_override(&mut report, SessionKind::Game, reason);
        assert_eq!(report, original, "{reason:?}");
    }
}

#[tokio::test]
async fn a_watchdog_teardown_records_a_clean_exit_with_info_severity() {
    let (harness, profile_id, operation_id) = seeded(METHOD_PROTON_RUN);
    let spec = LaunchCase::new(SessionKind::Game, METHOD_PROTON_RUN, operation_id);
    spec.outcome.mark(TeardownReason::WatchdogNaturalExit);

    let events = finish(&harness, spec, sigterm()).await;

    assert_exited(&events, None, Some(15));
    assert!(!surfaced(&events));
    let row = only_row(&harness.metadata);
    assert_eq!(row.status, "succeeded");
    assert_eq!(row.failure_mode.as_deref(), Some("clean_exit"));
    assert_eq!(row.severity.as_deref(), Some("info"));
    assert_eq!(row.signal, Some(15), "history keeps the raw signal");
    assert!(has_snapshot(&harness.metadata, &profile_id));
    assert!(is_known_good(&harness.metadata, &profile_id));
}

#[tokio::test]
async fn a_user_reset_is_not_a_success_and_is_not_tagged() {
    for status in [sigterm(), exit_code(0)] {
        let (harness, profile_id, operation_id) = seeded(METHOD_PROTON_RUN);
        let spec = LaunchCase::new(SessionKind::Game, METHOD_PROTON_RUN, operation_id);
        spec.outcome.mark(TeardownReason::UserRequest);

        let events = finish(&harness, spec, status).await;

        assert!(!surfaced(&events), "the user asked for this teardown");
        let row = only_row(&harness.metadata);
        assert_eq!(row.status, "failed", "{status:?}");
        assert_eq!(row.failure_mode.as_deref(), Some("terminated"));
        assert_eq!(row.severity.as_deref(), Some("warning"));
        assert!(!has_snapshot(&harness.metadata, &profile_id));
        assert!(!is_known_good(&harness.metadata, &profile_id));
    }
}

#[tokio::test]
async fn a_reset_trainer_is_reported_as_reset() {
    let (harness, _, operation_id) = seeded(METHOD_PROTON_RUN);
    let spec = LaunchCase::new(SessionKind::Trainer, METHOD_PROTON_RUN, operation_id);
    spec.outcome.mark(TeardownReason::UserRequest);

    let events = finish(&harness, spec, sigterm()).await;

    assert_injections(
        &events,
        &[
            (
                InjectionLevel::Warning,
                InjectionSource::Runtime,
                "Trainer session teardown was recorded.",
            ),
            (
                InjectionLevel::Warning,
                InjectionSource::Runtime,
                "Trainer launch was reset by the user.",
            ),
        ],
    );
}

/// A reset the watchdog did not act on (no gamescope tree) tore nothing down:
/// the session still ends with its own result.
#[tokio::test]
async fn a_reset_that_tore_nothing_down_keeps_the_real_result() {
    let (harness, profile_id, operation_id) = seeded(METHOD_PROTON_RUN);
    let spec = LaunchCase::new(SessionKind::Game, METHOD_PROTON_RUN, operation_id);
    spec.outcome.record_reason(TeardownReason::UserRequest);

    finish(&harness, spec, exit_code(0)).await;

    let row = only_row(&harness.metadata);
    assert_eq!(row.status, "succeeded");
    assert_eq!(row.failure_mode.as_deref(), Some("clean_exit"));
    assert!(has_snapshot(&harness.metadata, &profile_id));
    assert!(is_known_good(&harness.metadata, &profile_id));
}

/// The child exited by itself and its result is stored; a watchdog mark that
/// arrives after that must not make the trainer wrap-up contradict it.
#[tokio::test]
async fn a_reset_marked_after_the_report_does_not_contradict_it() {
    let (harness, _, operation_id) = seeded(METHOD_PROTON_RUN);
    let spec = LaunchCase::new(SessionKind::Trainer, METHOD_PROTON_RUN, operation_id);
    let registry = Arc::new(LaunchSessionRegistry::new());
    let (session_id, _cancel) = registry.register(spec.kind, GUARD_PROFILE);
    let (publisher, mut events) = EventPublisher::channel(session_id);
    let ctx = session_context(&harness, registry, session_id, &spec);
    let mut finishing = Box::pin(SessionGuard::new(ctx, publisher).finish(Some(exit_code(0))));

    // Advance the finalizer only until the history row is written.
    let mut finished = false;
    while !finished && only_row(&harness.metadata).status == "started" {
        finished = tokio::time::timeout(Duration::from_millis(1), &mut finishing)
            .await
            .is_ok();
        std::thread::sleep(Duration::from_millis(20));
    }
    spec.outcome.mark(TeardownReason::UserRequest);
    if !finished {
        finishing.await;
    }

    assert_eq!(only_row(&harness.metadata).status, "succeeded");
    assert_injections(
        &collect_until_exited(&mut events).await,
        &[(
            InjectionLevel::Info,
            InjectionSource::Trainer,
            "Trainer launch completed.",
        )],
    );
}
