//! Lutris preview/import over `LutrisService`: mapped profiles stay opaque
//! here, while the pure model receives display rows and typed results.
//!
//! A started feed subscribes before the batch begins, yields each settled
//! entry in order, then takes its result once before publishing `Finished`.

use std::path::PathBuf;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::jobs::{JobId, Outcome};
use crosshook_app::services::lutris::{LutrisImportEvent, LutrisImportRun};
use crosshook_core::profile::{
    LutrisImportEntry as CoreEntry, LutrisImportOutcome as CoreOutcome,
    LutrisImportPreview as CorePreview, LutrisImportProgress as CoreProgress,
    LutrisImportResult as CoreResult,
};
use crosshook_view_model::install::{
    LutrisImportEntry, LutrisImportOutcome, LutrisImportPreview, LutrisImportProgress,
    LutrisImportResult,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use futures_util::stream::{self, LocalBoxStream, StreamExt as _};

use super::super::call::{EventSource, LocalFuture};
use super::super::session::run_on;
use super::super::Session;

/// A prepared preview: display rows for the model and the backend's mapped
/// entries, kept private for the later selected batch.
#[derive(Clone)]
pub struct PreparedLutris {
    source: CorePreview,
    preview: LutrisImportPreview,
}

impl PreparedLutris {
    /// The display-only preview the model consumes.
    pub fn preview(&self) -> &LutrisImportPreview {
        &self.preview
    }

    fn selected(&self, indices: Vec<usize>) -> Result<Vec<CoreEntry>, ServiceError> {
        if indices.is_empty() {
            return Err(selection_error());
        }
        indices
            .into_iter()
            .map(|index| {
                self.source
                    .entries
                    .get(index)
                    .cloned()
                    .ok_or_else(selection_error)
            })
            .collect()
    }

    /// A display-only preview for a fake port. The fake maps indices itself;
    /// no mapped game profiles are needed by the view.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(preview: LutrisImportPreview) -> Self {
        Self {
            source: CorePreview {
                entries: Vec::new(),
                lutris_root: preview.lutris_root.as_ref().map(PathBuf::from),
                diagnostics: preview.diagnostics.clone(),
            },
            preview,
        }
    }
}

impl From<CorePreview> for PreparedLutris {
    fn from(source: CorePreview) -> Self {
        let preview = LutrisImportPreview {
            entries: source.entries.iter().map(display_entry).collect(),
            lutris_root: source
                .lutris_root
                .as_ref()
                .map(|path| path.display().to_string()),
            diagnostics: source.diagnostics.clone(),
        };
        Self { source, preview }
    }
}

fn display_entry(entry: &CoreEntry) -> LutrisImportEntry {
    LutrisImportEntry {
        source_path: entry.source_path.display().to_string(),
        suggested_name: entry.suggested_name.clone(),
        game_name: entry.game_name.clone(),
        runner: entry.runner.clone(),
        launch_method: entry.mapped.launch.method.clone(),
        executable_path: entry.mapped.game.executable_path.clone(),
        prefix_path: entry.mapped.runtime.prefix_path.clone(),
        proton_path: entry.mapped.runtime.proton_path.clone(),
        warnings: entry.warnings.clone(),
        importable: entry.importable,
    }
}

fn display_result(result: CoreResult) -> LutrisImportResult {
    LutrisImportResult {
        results: result
            .results
            .into_iter()
            .map(
                |row| crosshook_view_model::install::LutrisImportEntryResult {
                    source_path: row.entry.source_path.display().to_string(),
                    game_name: row.entry.game_name,
                    outcome: match row.outcome {
                        CoreOutcome::Imported => LutrisImportOutcome::Imported,
                        CoreOutcome::Skipped => LutrisImportOutcome::Skipped,
                        CoreOutcome::Failed => LutrisImportOutcome::Failed,
                    },
                    profile_name: row.profile_name,
                    profile_path: row.profile_path.map(|path| path.display().to_string()),
                    error: row.error,
                },
            )
            .collect(),
        imported_count: result.imported_count,
        skipped_count: result.skipped_count,
        failed_count: result.failed_count,
    }
}

fn display_progress(progress: CoreProgress) -> LutrisImportProgress {
    let action = match progress.outcome {
        CoreOutcome::Imported => "Imported",
        CoreOutcome::Skipped => "Skipped",
        CoreOutcome::Failed => "Failed",
    };
    LutrisImportProgress {
        current: progress.index as u64 + 1,
        total: Some(progress.total as u64),
        message: Some(format!("{action} {}", progress.suggested_name)),
    }
}

fn selection_error() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Internal,
        "Lutris import selection is unavailable",
    )
}

fn result_error() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Internal,
        "Lutris import result is unavailable",
    )
}

/// One update of a selected Lutris import batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LutrisImportUpdate {
    /// One entry settled, in submission order.
    Progress {
        /// The supervised job id.
        job_id: String,
        /// Overall progress with the settled entry's status.
        progress: LutrisImportProgress,
    },
    /// Every entry and the aggregated profile event preceded this result.
    Finished {
        /// The supervised job id.
        job_id: String,
        /// The take-once result, or why the batch ended without one.
        result: Result<LutrisImportResult, ServiceError>,
    },
}

/// A Lutris import's ordered event feed.
pub struct LutrisImportFeed(LocalBoxStream<'static, LutrisImportUpdate>);

impl LutrisImportFeed {
    /// Wraps a production run or a test channel.
    pub fn new(stream: LocalBoxStream<'static, LutrisImportUpdate>) -> Self {
        Self(stream)
    }
}

impl EventSource for LutrisImportFeed {
    type Item = LutrisImportUpdate;

    async fn next(&mut self) -> Option<LutrisImportUpdate> {
        self.0.next().await
    }
}

/// A started batch and its already-subscribed feed.
pub struct StartedLutrisImport {
    /// The supervised job id.
    pub job_id: String,
    /// Per-entry progress followed by exactly one terminal result.
    pub feed: LutrisImportFeed,
}

/// The service calls the Install screen's Lutris modal needs.
pub trait LutrisImportPort: 'static {
    /// Scans a default or picked Lutris root without writing.
    fn prepare(
        &self,
        directory: Option<String>,
    ) -> LocalFuture<Result<PreparedLutris, ServiceError>>;
    /// Starts one supervised batch of the preview's selected indices.
    fn start(
        &self,
        prepared: PreparedLutris,
        indices: Vec<usize>,
    ) -> LocalFuture<Result<StartedLutrisImport, ServiceError>>;
}

/// Production Lutris port over the bootstrapped app.
#[derive(Clone)]
pub struct AppLutris {
    app: BootstrappedApp,
}

impl AppLutris {
    /// Builds the port over the session's shared `LutrisService`.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// Builds the port over a test fixture.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }
}

impl LutrisImportPort for AppLutris {
    fn prepare(
        &self,
        directory: Option<String>,
    ) -> LocalFuture<Result<PreparedLutris, ServiceError>> {
        let app = self.app.clone();
        let worker = app.clone();
        let work = run_on(&app, async move {
            worker
                .services()
                .lutris
                .prepare_import(directory.map(PathBuf::from))
                .await
        });
        Box::pin(async move { Ok(PreparedLutris::from(work.await??)) })
    }

    fn start(
        &self,
        prepared: PreparedLutris,
        indices: Vec<usize>,
    ) -> LocalFuture<Result<StartedLutrisImport, ServiceError>> {
        let app = self.app.clone();
        let worker = app.clone();
        let work = run_on(&app, async move {
            let entries = prepared.selected(indices)?;
            worker
                .services()
                .lutris
                .start_import(entries)
                .map_err(ServiceError::from)
        });
        Box::pin(async move {
            let run = work.await??;
            let job_id = run.job_id().as_str().to_owned();
            let feed = production_feed(app, run);
            Ok(StartedLutrisImport { job_id, feed })
        })
    }
}

fn production_feed(app: BootstrappedApp, run: LutrisImportRun) -> LutrisImportFeed {
    let job_id = run.job_id().as_str().to_owned();
    let stream = stream::unfold(
        (app, run, job_id, false),
        |(app, mut run, job_id, terminated)| async move {
            if terminated {
                return None;
            }
            loop {
                match run.next().await {
                    Some(LutrisImportEvent::Entry(progress)) => {
                        return Some((
                            LutrisImportUpdate::Progress {
                                job_id: job_id.clone(),
                                progress: display_progress(progress),
                            },
                            (app, run, job_id, false),
                        ));
                    }
                    Some(LutrisImportEvent::Log(_)) => continue,
                    Some(LutrisImportEvent::Finished(outcome)) => {
                        let result = finish_result(&app, run.job_id(), outcome);
                        return Some((
                            LutrisImportUpdate::Finished {
                                job_id: job_id.clone(),
                                result,
                            },
                            (app, run, job_id, true),
                        ));
                    }
                    None => {
                        return Some((
                            LutrisImportUpdate::Finished {
                                job_id: job_id.clone(),
                                result: Err(result_error()),
                            },
                            (app, run, job_id, true),
                        ));
                    }
                }
            }
        },
    );
    LutrisImportFeed::new(Box::pin(stream))
}

fn finish_result(
    app: &BootstrappedApp,
    id: &JobId,
    outcome: Outcome,
) -> Result<LutrisImportResult, ServiceError> {
    match outcome {
        Outcome::Succeeded => app
            .services()
            .lutris
            .import_result(id)
            .map_err(ServiceError::from)?
            .map(display_result)
            .ok_or_else(result_error),
        Outcome::Failed(error) => Err(ServiceError::from(error)),
        Outcome::Cancelled => Err(ServiceError::new(
            ServiceErrorKind::Cancelled,
            "Lutris import was cancelled.",
        )),
    }
}
