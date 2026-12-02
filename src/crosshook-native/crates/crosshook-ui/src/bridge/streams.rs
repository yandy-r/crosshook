//! Job and launch-session event streams, as UI-owned types.
//!
//! Handle-first (M1-04): a job or launch returns its stream already
//! subscribed, before any event can be published, so the UI never misses the
//! start. [`JobStream`] and [`SessionStream`] carry that stream to the view,
//! which runs it with [`job_subscription`] / [`session_subscription`] under
//! its stable id (see [`super::Keyed`]). Re-attaching to a job by id
//! ([`super::Session::job_stream`]) yields live events, or the retained
//! `Finished` once.

use crosshook_app::jobs::{JobEvent, JobEventKind, JobEvents, JobHandle, Outcome};
use crosshook_app::log_tail::LogBatch;
use crosshook_app::services::launch::{InjectionLevel, InjectionSource, LaunchEvent, LaunchEvents};
use crosshook_core::launch::DiagnosticReport as CoreDiagnosticReport;
use crosshook_core::launch::SessionKind as CoreSessionKind;
use crosshook_view_model::hero::{
    InjectionLevel as ViewInjectionLevel, InjectionRow, InjectionSource as ViewInjectionSource,
};
use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::{DiagnosticMatch, DiagnosticReport, DiagnosticSuggestion};
use crosshook_view_model::library::SessionKind as ViewSessionKind;
use crosshook_view_model::ServiceError;
use gpui::{Context, Task};

use super::call::{stream, EventSource};

/// Log output shared by job and session updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogUpdate {
    /// Complete lines.
    Lines(Vec<String>),
    /// The view fell behind and this many events were dropped.
    Dropped(u64),
    /// The final drain stopped early with about this many bytes unread; the
    /// log file is complete.
    Truncated(u64),
}

impl From<LogBatch> for LogUpdate {
    fn from(batch: LogBatch) -> Self {
        match batch {
            LogBatch::Lines(lines) => Self::Lines(lines),
            LogBatch::Dropped { n } => Self::Dropped(n),
            LogBatch::Truncated { bytes } => Self::Truncated(bytes),
        }
    }
}

/// How a job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    /// It completed its work.
    Succeeded,
    /// It failed; the message is sanitized.
    Failed(ServiceError),
    /// It was cancelled (by the user or at shutdown).
    Cancelled,
}

/// One job event. `Finished` is always the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobUpdate {
    /// Log output.
    Log(LogUpdate),
    /// Progress report.
    Progress {
        /// Units completed.
        current: u64,
        /// Total units, when known.
        total: Option<u64>,
        /// Optional status line.
        message: Option<String>,
    },
    /// The job ended.
    Finished(JobOutcome),
}

fn job_update(event: JobEvent) -> JobUpdate {
    match event.kind {
        JobEventKind::Log(batch) => JobUpdate::Log(batch.into()),
        JobEventKind::Progress(progress) => JobUpdate::Progress {
            current: progress.current,
            total: progress.total,
            message: progress.message,
        },
        JobEventKind::Finished(outcome) => JobUpdate::Finished(match outcome {
            Outcome::Succeeded => JobOutcome::Succeeded,
            Outcome::Failed(error) => JobOutcome::Failed(error.into()),
            Outcome::Cancelled => JobOutcome::Cancelled,
        }),
    }
}

/// Severity of an injection-log row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectionSeverity {
    /// Progress.
    Info,
    /// Recoverable problem.
    Warning,
    /// Failure.
    Error,
}

/// One launch-session event. `Exited` is always the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionUpdate {
    /// Child output.
    Log(LogUpdate),
    /// A sanitized injection-log row (trainer sessions).
    Injection {
        /// Row severity.
        severity: InjectionSeverity,
        /// Sanitized message.
        message: String,
        /// Profile the row belongs to.
        profile_name: String,
        /// RFC 3339 timestamp of the row.
        timestamp: String,
        /// Row origin.
        source: ViewInjectionSource,
        /// Kind of the session that produced the row.
        session_kind: ViewSessionKind,
        /// Hook the row is about, when it names one.
        hook_name: Option<String>,
        /// Whether the row reports an unsupported runtime.
        unsupported_runtime: bool,
    },
    /// The post-exit diagnostic report.
    Diagnostic {
        /// One-line summary.
        summary: String,
        /// The full (sanitized) report the report modal shows.
        report: Box<DiagnosticReport>,
    },
    /// The child exited.
    Exited {
        /// Exit code, when it exited normally.
        code: Option<i32>,
        /// Terminating signal, when killed by one.
        signal: Option<i32>,
    },
}

fn session_update(event: LaunchEvent) -> SessionUpdate {
    match event {
        LaunchEvent::Log { batch, .. } => SessionUpdate::Log(batch.into()),
        LaunchEvent::Injection { event, .. } => SessionUpdate::Injection {
            severity: match event.level {
                InjectionLevel::Info => InjectionSeverity::Info,
                InjectionLevel::Warning => InjectionSeverity::Warning,
                InjectionLevel::Error => InjectionSeverity::Error,
            },
            message: event.message.clone(),
            profile_name: event.profile_name.clone(),
            timestamp: chrono::DateTime::<chrono::Utc>::from(event.at).to_rfc3339(),
            source: match event.source {
                InjectionSource::Trainer => ViewInjectionSource::Trainer,
                InjectionSource::Injection => ViewInjectionSource::Injection,
                InjectionSource::Runtime => ViewInjectionSource::Runtime,
            },
            session_kind: match event.session_kind {
                CoreSessionKind::Game => ViewSessionKind::Game,
                CoreSessionKind::Trainer => ViewSessionKind::Trainer,
            },
            hook_name: None,
            unsupported_runtime: event.unsupported_runtime,
        },
        LaunchEvent::Diagnostic { report, .. } => SessionUpdate::Diagnostic {
            summary: report.summary.clone(),
            report: Box::new(diagnostic_report(&report)),
        },
        LaunchEvent::Exited { code, signal, .. } => SessionUpdate::Exited { code, signal },
    }
}

impl SessionUpdate {
    /// The tail row of an `Injection` update from session `session_id`,
    /// or `None` for any other update. The row's `id` is unset (`0`); the
    /// tail assigns it on acceptance.
    #[must_use]
    pub fn injection_row(&self, session_id: &str) -> Option<InjectionRow> {
        let Self::Injection {
            severity,
            message,
            profile_name,
            timestamp,
            source,
            session_kind,
            hook_name,
            unsupported_runtime,
        } = self
        else {
            return None;
        };
        Some(InjectionRow {
            id: 0,
            timestamp: timestamp.clone(),
            profile_name: profile_name.clone(),
            session_id: session_id.to_owned(),
            session_kind: *session_kind,
            level: match severity {
                InjectionSeverity::Info => ViewInjectionLevel::Info,
                InjectionSeverity::Warning => ViewInjectionLevel::Warning,
                InjectionSeverity::Error => ViewInjectionLevel::Error,
            },
            source: *source,
            message: message.clone(),
            hook_name: hook_name.clone(),
            unsupported_runtime: *unsupported_runtime,
        })
    }
}

/// The report modal's view of a core diagnostic report. `copy_text` is the report as pretty
/// JSON, as Classic's Copy Report writes it.
pub(super) fn diagnostic_report(report: &CoreDiagnosticReport) -> DiagnosticReport {
    let severity = Severity::from;
    let failure_mode = serde_json::to_value(&report.exit_info.failure_mode)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    DiagnosticReport {
        severity: severity(report.severity),
        summary: report.summary.clone(),
        exit_description: report.exit_info.description.clone(),
        failure_mode,
        exit_code: report.exit_info.code,
        signal: report.exit_info.signal,
        pattern_matches: report
            .pattern_matches
            .iter()
            .map(|m| DiagnosticMatch {
                severity: severity(m.severity),
                summary: m.summary.clone(),
                suggestion: m.suggestion.clone(),
            })
            .collect(),
        suggestions: report
            .suggestions
            .iter()
            .map(|s| DiagnosticSuggestion {
                severity: severity(s.severity),
                title: s.title.clone(),
                description: s.description.clone(),
            })
            .collect(),
        copy_text: serde_json::to_string_pretty(report).unwrap_or_default(),
    }
}

/// A job's event stream, subscribed when the job started (or re-attached).
pub struct JobStream {
    id: String,
    events: JobEvents,
}

impl From<JobEvents> for JobStream {
    fn from(events: JobEvents) -> Self {
        Self {
            id: events.job_id().as_str().to_owned(),
            events,
        }
    }
}

/// Handle-first: the handle `JobRegistry::start` returns is already
/// subscribed, so even an instantly finishing job is observed.
impl From<JobHandle> for JobStream {
    fn from(handle: JobHandle) -> Self {
        handle.into_events().into()
    }
}

impl JobStream {
    /// The job's stable id: the subscription identity.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl EventSource for JobStream {
    type Item = JobUpdate;

    async fn next(&mut self) -> Option<JobUpdate> {
        self.events.recv().await.map(job_update)
    }
}

/// A launch session's event stream, subscribed before the child spawned.
pub struct SessionStream {
    id: String,
    events: LaunchEvents,
}

/// Handle-first: a `LaunchSession`'s events were subscribed before the
/// child spawned (`bridge::AppLaunch` hands it to the launch flows).
impl From<LaunchEvents> for SessionStream {
    fn from(events: LaunchEvents) -> Self {
        Self {
            id: events.session_id().to_string(),
            events,
        }
    }
}

impl SessionStream {
    /// The session's stable id: the subscription identity.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl EventSource for SessionStream {
    type Item = SessionUpdate;

    async fn next(&mut self) -> Option<SessionUpdate> {
        self.events.recv().await.map(session_update)
    }
}

/// Runs a job's stream into the view until `Finished`. Keep the task in a
/// [`super::Keyed`] under [`JobStream::id`].
pub fn job_subscription<V: 'static, U: 'static>(
    cx: &mut Context<V>,
    job: impl EventSource<Item = U>,
    on_update: impl FnMut(&mut V, U, &mut Context<V>) + 'static,
) -> Task<()> {
    stream(cx, job, on_update)
}

/// Runs a launch session's stream into the view until `Exited`. Keep the task
/// in a [`super::Keyed`] under [`SessionStream::id`].
pub fn session_subscription<V: 'static>(
    cx: &mut Context<V>,
    session: SessionStream,
    on_update: impl FnMut(&mut V, SessionUpdate, &mut Context<V>) + 'static,
) -> Task<()> {
    stream(cx, session, on_update)
}

#[cfg(test)]
mod tests {
    use crosshook_app::jobs::{JobId, JobProgress};
    use crosshook_app::AppError;
    use crosshook_view_model::ServiceErrorKind;

    use super::*;

    fn event(kind: JobEventKind) -> JobEvent {
        JobEvent {
            job_id: JobId::from_string("job-1"),
            kind,
        }
    }

    #[test]
    fn a_diagnostic_report_keeps_its_fields_and_copies_as_pretty_json() {
        let core: CoreDiagnosticReport = serde_json::from_str(
            r#"{
                "severity": "fatal",
                "summary": "The game crashed.",
                "exit_info": {
                    "code": null, "signal": 11, "signal_name": "SIGSEGV", "core_dumped": false,
                    "failure_mode": "segfault", "description": "Killed by SIGSEGV",
                    "severity": "fatal"
                },
                "pattern_matches": [],
                "suggestions": [],
                "launch_method": "proton_run",
                "log_tail_path": null,
                "analyzed_at": "2026-01-01T00:00:00Z"
            }"#,
        )
        .expect("report parses");
        let report = diagnostic_report(&core);
        assert_eq!(report.severity, Severity::Fatal);
        assert_eq!(report.failure_mode, "segfault");
        assert_eq!(report.signal, Some(11));
        assert_eq!(report.exit_description, "Killed by SIGSEGV");
        assert!(report
            .copy_text
            .contains("\n  \"summary\": \"The game crashed.\""));
    }

    #[test]
    fn job_events_map_to_ui_updates() {
        assert_eq!(
            job_update(event(JobEventKind::Log(LogBatch::Dropped { n: 3 }))),
            JobUpdate::Log(LogUpdate::Dropped(3))
        );
        assert_eq!(
            job_update(event(JobEventKind::Progress(JobProgress {
                current: 1,
                total: Some(2),
                message: None,
            }))),
            JobUpdate::Progress {
                current: 1,
                total: Some(2),
                message: None
            }
        );
        assert_eq!(
            job_update(event(JobEventKind::Finished(Outcome::Cancelled))),
            JobUpdate::Finished(JobOutcome::Cancelled)
        );
        let JobUpdate::Finished(JobOutcome::Failed(error)) = job_update(event(
            JobEventKind::Finished(Outcome::Failed(AppError::validation("field", "bad input"))),
        )) else {
            panic!("a failed outcome maps to Failed");
        };
        assert_eq!(error.kind, ServiceErrorKind::Validation { field: "field" });
    }
}
