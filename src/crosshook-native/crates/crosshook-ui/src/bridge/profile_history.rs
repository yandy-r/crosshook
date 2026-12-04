//! Native profile history through ProfileWriter. The service runs its diff on
//! the blocking pool. The native row index is also prepared off the UI thread.

use std::ops::Range;

use crosshook_app::services::profiles::ConfigDiffResult;
use crosshook_core::profile::SemanticChangeKind;
use crosshook_view_model::ServiceError;

use super::{LocalFuture, Session};
use crate::format::{format_exact_datetime, FormatLocale};

#[derive(Clone, Debug)]
pub(crate) struct Revision {
    pub id: i64,
    pub profile_name_at_write: String,
    pub source: String,
    pub created_at: String,
    pub restored_from: Option<i64>,
    pub known_good: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DiffMode {
    #[default]
    Unified,
    Semantic,
}

#[derive(Debug)]
pub(crate) struct FieldChange {
    pub path: String,
    pub kind: &'static str,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// An indexed view of the capped service payload, with each hunk's lines
/// contiguous so a collapsed hunk can be skipped without copying its text.
#[derive(Debug)]
pub(crate) struct UnifiedDiff {
    pub text: String,
    pub lines: Vec<Range<usize>>,
    pub hunk_headers: Vec<usize>,
}

impl UnifiedDiff {
    pub(crate) fn new(text: String) -> Self {
        let mut offset = 0;
        let mut hunk_headers = Vec::new();
        let lines = text
            .split_inclusive('\n')
            .enumerate()
            .map(|(index, line)| {
                if line.starts_with("@@ ") {
                    hunk_headers.push(index);
                }
                let start = offset;
                offset += line.len();
                start..start + line.trim_end_matches('\n').len()
            })
            .collect();
        Self {
            text,
            lines,
            hunk_headers,
        }
    }

    pub fn line(&self, index: usize) -> &str {
        &self.text[self.lines[index].clone()]
    }
}

#[derive(Debug)]
pub(crate) struct RevisionDiff {
    pub unified: UnifiedDiff,
    pub fields: Option<Vec<FieldChange>>,
    pub added: usize,
    pub removed: usize,
    pub truncated: bool,
    pub semantic_parse_failed: bool,
}

impl From<ConfigDiffResult> for RevisionDiff {
    fn from(diff: ConfigDiffResult) -> Self {
        Self {
            unified: UnifiedDiff::new(diff.diff_text),
            fields: diff.semantic_changes.map(|changes| {
                changes
                    .into_iter()
                    .map(|change| FieldChange {
                        path: change.path,
                        kind: match change.change_type {
                            SemanticChangeKind::Added => "Added",
                            SemanticChangeKind::Removed => "Removed",
                            SemanticChangeKind::Changed => "Changed",
                        },
                        before: change.old_value,
                        after: change.new_value,
                    })
                    .collect()
            }),
            added: diff.added_lines,
            removed: diff.removed_lines,
            truncated: diff.truncated,
            semantic_parse_failed: diff.semantic_parse_failed,
        }
    }
}

pub(crate) trait ProfileHistoryPort {
    fn list(&self, profile: String) -> LocalFuture<Result<Vec<Revision>, ServiceError>>;
    fn diff(
        &self,
        profile: String,
        revision: i64,
        comparison: Option<i64>,
        mode: DiffMode,
    ) -> LocalFuture<Result<RevisionDiff, ServiceError>>;
    fn mark(&self, profile: String, revision: i64) -> LocalFuture<Result<(), ServiceError>>;
    fn restore(&self, profile: String, revision: i64) -> LocalFuture<Result<(), ServiceError>>;
}

pub(crate) struct AppProfileHistory(pub(crate) Session);

impl ProfileHistoryPort for AppProfileHistory {
    fn list(&self, profile: String) -> LocalFuture<Result<Vec<Revision>, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            let rows = app
                .services()
                .profiles
                .config_history(profile, None)
                .await?;
            let locale = FormatLocale::from_environment();
            Ok::<_, crosshook_app::AppError>(
                rows.into_iter()
                    .map(|row| Revision {
                        id: row.id,
                        profile_name_at_write: row.profile_name_at_write,
                        source: row.source,
                        created_at: chrono::DateTime::parse_from_rfc3339(&row.created_at)
                            .map(|date| {
                                format_exact_datetime(&date.with_timezone(&chrono::Local), &locale)
                            })
                            .unwrap_or(row.created_at),
                        restored_from: row.source_revision_id,
                        known_good: row.is_last_known_working,
                    })
                    .collect(),
            )
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn diff(
        &self,
        profile: String,
        revision: i64,
        comparison: Option<i64>,
        mode: DiffMode,
    ) -> LocalFuture<Result<RevisionDiff, ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            let semantic = (mode == DiffMode::Semantic).then(|| "semantic".to_owned());
            app.services()
                .profiles
                .config_diff(profile, revision, comparison, semantic)
                .await
                .map(RevisionDiff::from)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn mark(&self, profile: String, revision: i64) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            app.services()
                .profiles
                .mark_known_good(profile, revision)
                .await
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn restore(&self, profile: String, revision: i64) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            app.services()
                .profiles
                .config_rollback(profile, revision)
                .await
                .map(drop)
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

#[cfg(all(test, feature = "test-support"))]
pub(crate) mod tests;
