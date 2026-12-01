//! Prints one launch session's events: log lines to stdout, everything else
//! to stderr. Writers are injected so the output is testable.

use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crosshook_app::log_tail::LogBatch;
use crosshook_app::services::launch::{LaunchEvent, SessionEnd};
use crosshook_core::launch::{DiagnosticReport, LaunchValidationIssue, ValidationSeverity};

use crate::cli_error::CliError;

/// Presents a launch session on a pair of output streams.
pub(crate) struct SessionPresenter<O, E> {
    stdout: O,
    stderr: E,
    log_path: PathBuf,
    /// First stdout write failure; later lines are not written, but the
    /// session is still followed to its end.
    output_error: Option<io::Error>,
    /// `(code, signal)` of [`LaunchEvent::Exited`].
    exited: Option<(Option<i32>, Option<i32>)>,
}

impl<O: Write, E: Write> SessionPresenter<O, E> {
    pub(crate) fn new(stdout: O, stderr: E, log_path: &Path) -> Self {
        Self {
            stdout,
            stderr,
            log_path: log_path.to_path_buf(),
            output_error: None,
            exited: None,
        }
    }

    /// Prints the advisories collected before the spawn.
    pub(crate) fn warnings(&mut self, warnings: &[LaunchValidationIssue]) {
        for warning in warnings {
            self.note(&format!("warning: {}", warning.message));
        }
    }

    /// Prints one session event.
    pub(crate) fn event(&mut self, event: LaunchEvent) {
        match event {
            LaunchEvent::Log { batch, .. } => self.log(&batch),
            LaunchEvent::Diagnostic { report, .. } => self.diagnostic(&report),
            LaunchEvent::Exited { code, signal, .. } => self.exited = Some((code, signal)),
            // Trainer sessions only; the CLI launches games.
            LaunchEvent::Injection { .. } => {}
        }
    }

    /// The command's result once the session has ended. A compositor the
    /// gamescope watchdog ended after the game exited is a success, as in the
    /// launch history; its signal is not the game's.
    pub(crate) fn finish(self, end: SessionEnd) -> Result<(), CliError> {
        if let Some(error) = self.output_error {
            return Err(CliError::LaunchFailure(error.to_string()));
        }
        if end.gamescope_cleaned_up && self.exited.is_some() {
            return Ok(());
        }
        let status = match self.exited {
            Some((Some(code), _)) => ExitStatus::from_raw(code << 8),
            Some((None, Some(signal))) => ExitStatus::from_raw(signal),
            Some((None, None)) | None => {
                return Err(CliError::LaunchFailure(
                    "launch process exit status is unknown".to_string(),
                ));
            }
        };
        if status.success() {
            Ok(())
        } else {
            Err(CliError::ProcessExited(status))
        }
    }

    fn log(&mut self, batch: &LogBatch) {
        match batch {
            LogBatch::Lines(lines) => {
                if self.output_error.is_none() {
                    self.output_error = lines
                        .iter()
                        .try_for_each(|line| writeln!(self.stdout, "{line}"))
                        .and_then(|()| self.stdout.flush())
                        .err();
                }
            }
            LogBatch::Dropped { n } => {
                let log = self.log_path.display();
                let notice =
                    format!("warning: launch output skipped {n} log batches; see the log at {log}");
                self.note(&notice);
            }
            LogBatch::Truncated { bytes } => {
                let log = self.log_path.display();
                let notice = format!(
                    "warning: launch output truncated (about {bytes} bytes not shown); see the log at {log}"
                );
                self.note(&notice);
            }
        }
    }

    fn diagnostic(&mut self, report: &DiagnosticReport) {
        self.note(&report.summary);
        for pattern_match in &report.pattern_matches {
            self.note(&format!(
                "[{}] {}: {}",
                severity_label(pattern_match.severity),
                pattern_match.summary,
                pattern_match.suggestion
            ));
        }
    }

    /// Writes one stderr line. There is nowhere left to report a stderr
    /// failure, and it must not end a running session.
    fn note(&mut self, line: &str) {
        let _ = writeln!(self.stderr, "{line}");
    }
}

fn severity_label(severity: ValidationSeverity) -> &'static str {
    match severity {
        ValidationSeverity::Fatal => "fatal",
        ValidationSeverity::Warning => "warning",
        ValidationSeverity::Info => "info",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshook_core::launch::{LaunchSessionRegistry, SessionId, SessionKind, ValidationError};
    use std::sync::Arc;

    const NATURAL: SessionEnd = SessionEnd {
        gamescope_cleaned_up: false,
    };

    fn session_id() -> SessionId {
        Arc::new(LaunchSessionRegistry::new())
            .register(SessionKind::Game, "test".to_owned())
            .0
    }

    /// Feeds `events` to a presenter; returns (stdout, stderr, result).
    fn present(
        events: Vec<LaunchEvent>,
        warnings: &[LaunchValidationIssue],
    ) -> (String, String, Result<(), CliError>) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut presenter = SessionPresenter::new(&mut out, &mut err, Path::new("/tmp/launch.log"));
        presenter.warnings(warnings);
        for event in events {
            presenter.event(event);
        }
        let result = presenter.finish(NATURAL);
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
            result,
        )
    }

    fn log(batch: LogBatch) -> LaunchEvent {
        LaunchEvent::Log {
            session_id: session_id(),
            batch,
        }
    }

    fn exited(code: Option<i32>, signal: Option<i32>) -> LaunchEvent {
        LaunchEvent::Exited {
            session_id: session_id(),
            code,
            signal,
        }
    }

    fn failure(events: Vec<LaunchEvent>) -> (String, i32) {
        let error = present(events, &[]).2.expect_err("unsuccessful launch");
        (error.to_string(), error.exit_code())
    }

    #[test]
    fn log_lines_go_to_stdout_only() {
        let lines = LogBatch::Lines(vec!["one".into(), String::new(), "two".into()]);
        let (out, err, result) = present(vec![log(lines), exited(Some(0), None)], &[]);
        assert_eq!(out, "one\n\ntwo\n");
        assert_eq!(err, "");
        assert!(result.is_ok());
    }

    #[test]
    fn output_loss_is_reported_on_stderr_with_the_log_path() {
        let (out, err, _) = present(
            vec![
                log(LogBatch::Truncated { bytes: 4096 }),
                log(LogBatch::Dropped { n: 7 }),
            ],
            &[],
        );
        assert_eq!(out, "");
        assert_eq!(
            err,
            "warning: launch output truncated (about 4096 bytes not shown); see the log at /tmp/launch.log\n\
             warning: launch output skipped 7 log batches; see the log at /tmp/launch.log\n"
        );
    }

    #[test]
    fn pre_spawn_warnings_go_to_stderr() {
        let issue = ValidationError::RuntimePrefixPathMissing.issue();
        let (out, err, _) = present(Vec::new(), std::slice::from_ref(&issue));
        assert_eq!(out, "");
        assert_eq!(err, format!("warning: {}\n", issue.message));
    }

    #[test]
    fn the_exit_code_is_the_process_code() {
        assert_eq!(
            failure(vec![exited(Some(3), None)]),
            (
                "launch process exited with status exit status: 3".to_owned(),
                3
            )
        );
        assert_eq!(failure(vec![exited(Some(255), None)]).1, 255);
    }

    #[test]
    fn a_signal_exits_with_128_plus_the_signal() {
        let (message, code) = failure(vec![exited(None, Some(9))]);
        assert_eq!(code, 137);
        assert!(message.contains("signal: 9"), "{message}");
        assert_eq!(failure(vec![exited(None, Some(15))]).1, 143);
    }

    #[test]
    fn a_gamescope_cleanup_is_a_success_whatever_signal_ended_it() {
        let end = SessionEnd {
            gamescope_cleaned_up: true,
        };
        for status in [(None, Some(15)), (None, Some(9)), (Some(1), None)] {
            let mut presenter =
                SessionPresenter::new(Vec::new(), Vec::new(), Path::new("/tmp/l.log"));
            presenter.event(exited(status.0, status.1));
            assert!(presenter.finish(end).is_ok());
        }
    }

    #[test]
    fn an_unknown_status_is_a_launch_failure() {
        for events in [vec![exited(None, None)], Vec::new()] {
            assert_eq!(
                failure(events),
                ("launch process exit status is unknown".to_owned(), 4)
            );
        }
    }

    #[test]
    fn a_closed_stdout_fails_the_command_after_the_session_ended() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut presenter = SessionPresenter::new(Closed, Vec::new(), Path::new("/tmp/l.log"));
        presenter.event(log(LogBatch::Lines(vec!["lost".into()])));
        presenter.event(log(LogBatch::Lines(vec!["also lost".into()])));
        presenter.event(exited(Some(0), None));
        let error = presenter
            .finish(NATURAL)
            .expect_err("stdout failure is reported");
        assert_eq!(error.exit_code(), 4);
        assert!(error.to_string().contains("broken pipe"), "{error}");
    }
}
