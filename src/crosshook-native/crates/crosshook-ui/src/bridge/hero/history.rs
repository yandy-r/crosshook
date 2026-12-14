//! Recent launches: the profile's newest launch history rows, newest first, each projected
//! to a headline, details and diagnostics line.

use std::rc::Rc;

use chrono::{DateTime, Local};
use crosshook_core::metadata::LaunchHistoryEntry;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::text::one_line;

use crate::bridge::{LocalFuture, Session};
use crate::format::{format_short_datetime, FormatLocale};

const RECENT_LAUNCH_LIMIT: u32 = 20;

#[derive(Debug)]
pub(crate) struct LaunchRow {
    pub headline: String,
    pub details: String,
    pub diagnostics: String,
}

impl LaunchRow {
    fn new(row: LaunchHistoryEntry, locale: &FormatLocale) -> Self {
        let started = DateTime::parse_from_rfc3339(&row.started_at).ok();
        let format_time = |raw: &str| {
            DateTime::parse_from_rfc3339(raw).map_or_else(
                |_| one_line(raw, 64),
                |time| format_short_datetime(&time.with_timezone(&Local), locale),
            )
        };
        let status = match row.status.as_str() {
            "started" => "In progress".to_owned(),
            "succeeded" => "Succeeded".to_owned(),
            "failed" => "Failed".to_owned(),
            "abandoned" => "Abandoned".to_owned(),
            other => one_line(other, 32),
        };
        let mut details = one_line(&row.launch_method, 48);
        if let Some(finished) = row.finished_at {
            details.push_str(&format!(" · finished {}", format_time(&finished)));
            if let (Some(started), Ok(finished)) =
                (started, DateTime::parse_from_rfc3339(&finished))
            {
                let elapsed = finished.signed_duration_since(started);
                if elapsed >= chrono::TimeDelta::zero() {
                    details.push_str(&format!(" · {} s", elapsed.num_seconds()));
                }
            }
        }

        let diagnostics = [
            row.severity.map(|value| one_line(&value, 24)),
            row.failure_mode
                .map(|value| one_line(&value.replace('_', " "), 48)),
            row.exit_code.map(|code| format!("exit code {code}")),
            row.signal.map(|signal| format!("signal {signal}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

        Self {
            headline: format!("{} · {status}", format_time(&row.started_at)),
            details,
            diagnostics,
        }
    }
}

pub(crate) type RecentLaunches =
    Rc<dyn Fn(String) -> LocalFuture<Result<Vec<LaunchRow>, ServiceError>>>;

pub(super) fn recent_launches(session: Session) -> RecentLaunches {
    Rc::new(move |profile| {
        let app = session.app().clone();
        let work = session.run(async move {
            // Keep the launch service's empty response for its other callers.
            // This tab can explain the unavailable store.
            if !app.stores().metadata.is_available() {
                return Err(ServiceError::new(
                    ServiceErrorKind::Unavailable,
                    "The metadata store is inaccessible.",
                ));
            }
            let rows = app
                .services()
                .launch
                .launch_history(profile, Some(RECENT_LAUNCH_LIMIT))
                .await?;
            let locale = FormatLocale::from_environment();
            Ok::<_, ServiceError>(
                rows.into_iter()
                    .map(|row| LaunchRow::new(row, &locale))
                    .collect(),
            )
        });
        Box::pin(async move { work.await? })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_launch_preserves_classic_fields_and_summarizes_the_outcome() {
        let started = "2025-04-23T14:04:00Z";
        let finished = "2025-04-23T14:06:07Z";
        let entry = LaunchHistoryEntry {
            operation_id: "failure".into(),
            launch_method: "proton_run".into(),
            status: "failed".into(),
            started_at: started.into(),
            finished_at: Some(finished.into()),
            exit_code: None,
            signal: Some(11),
            severity: Some("error".into()),
            failure_mode: Some("segfault".into()),
        };
        let locale = FormatLocale::default();
        let row = LaunchRow::new(entry, &locale);
        let local = |value| {
            let time = DateTime::parse_from_rfc3339(value)
                .unwrap()
                .with_timezone(&Local);
            format_short_datetime(&time, &locale)
        };
        assert_eq!(row.headline, format!("{} · Failed", local(started)));
        assert_eq!(
            row.details,
            format!("proton_run · finished {} · 127 s", local(finished))
        );
        assert_eq!(row.diagnostics, "error · segfault · signal 11");
    }
}
