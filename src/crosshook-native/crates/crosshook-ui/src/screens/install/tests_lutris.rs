//! Lutris import in the real Install shell: prepare, directory fallback,
//! selection, the ordered feed, results, close locking and retry.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::install::{
    LutrisImportEntry, LutrisImportIntent, LutrisImportPreview, LutrisImportProgress,
    LutrisImportResult, LutrisImportStage,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;
use tokio::sync::mpsc;

use super::tests_support::*;
use crate::bridge::{
    LocalFuture, LutrisImportFeed, LutrisImportPort, LutrisImportUpdate, PreparedLutris,
    StartedLutrisImport,
};

#[derive(Default)]
struct LutrisBackend {
    calls: Vec<String>,
    starts: Vec<Vec<usize>>,
    prepared_names: Vec<Vec<String>>,
    prepares: VecDeque<Result<PreparedLutris, ServiceError>>,
    hold_prepares: bool,
    prepare_waiters: Vec<mpsc::UnboundedSender<Result<PreparedLutris, ServiceError>>>,
    runs: Vec<mpsc::UnboundedSender<LutrisImportUpdate>>,
    start_error: Option<ServiceError>,
}

#[derive(Clone, Default)]
struct LutrisFake(Rc<RefCell<LutrisBackend>>);

impl LutrisFake {
    fn with_previews(previews: Vec<LutrisImportPreview>) -> Self {
        let fake = Self::default();
        fake.0.borrow_mut().prepares = previews
            .into_iter()
            .map(|preview| Ok(PreparedLutris::for_test(preview)))
            .collect();
        fake
    }

    fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    fn resolve_prepare(&self, index: usize, preview: LutrisImportPreview) {
        self.0.borrow().prepare_waiters[index]
            .send(Ok(PreparedLutris::for_test(preview)))
            .unwrap();
    }

    fn foreign_finish(&self, index: usize, result: LutrisImportResult) {
        self.0.borrow().runs[index]
            .send(LutrisImportUpdate::Finished {
                job_id: "foreign".to_owned(),
                result: Ok(result),
            })
            .unwrap();
    }

    fn progress(&self, index: usize, current: u64, total: u64) {
        let job_id = format!("lutris-{}", index + 1);
        self.0.borrow().runs[index]
            .send(LutrisImportUpdate::Progress {
                job_id,
                progress: LutrisImportProgress {
                    current,
                    total: Some(total),
                    message: Some("Imported alpha".to_owned()),
                },
            })
            .unwrap();
    }

    fn finish(&self, index: usize, result: LutrisImportResult) {
        let job_id = format!("lutris-{}", index + 1);
        self.0.borrow().runs[index]
            .send(LutrisImportUpdate::Finished {
                job_id,
                result: Ok(result),
            })
            .unwrap();
    }
}

impl LutrisImportPort for LutrisFake {
    fn prepare(
        &self,
        directory: Option<String>,
    ) -> LocalFuture<Result<PreparedLutris, ServiceError>> {
        self.0.borrow_mut().calls.push(format!(
            "prepare:{}",
            directory.as_deref().unwrap_or("auto")
        ));
        let hold = self.0.borrow().hold_prepares;
        if hold {
            let (tx, mut rx) = mpsc::unbounded_channel();
            self.0.borrow_mut().prepare_waiters.push(tx);
            return Box::pin(async move {
                rx.recv().await.unwrap_or_else(|| {
                    Err(ServiceError::new(
                        ServiceErrorKind::Internal,
                        "held Lutris prepare was dropped",
                    ))
                })
            });
        }
        let result = self
            .0
            .borrow_mut()
            .prepares
            .pop_front()
            .unwrap_or_else(|| Ok(PreparedLutris::for_test(preview())));
        Box::pin(ready(result))
    }

    fn start(
        &self,
        prepared: PreparedLutris,
        indices: Vec<usize>,
    ) -> LocalFuture<Result<StartedLutrisImport, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.prepared_names.push(
            prepared
                .preview()
                .entries
                .iter()
                .map(|entry| entry.suggested_name.clone())
                .collect(),
        );
        backend.starts.push(indices);
        backend.calls.push("start".to_owned());
        if let Some(error) = backend.start_error.take() {
            return Box::pin(ready(Err(error)));
        }
        let job_id = format!("lutris-{}", backend.runs.len() + 1);
        let (tx, rx) = mpsc::unbounded_channel();
        backend.runs.push(tx);
        Box::pin(ready(Ok(StartedLutrisImport {
            job_id,
            feed: LutrisImportFeed::new(channel_feed(rx)),
        })))
    }
}

fn entry(name: &str, importable: bool) -> LutrisImportEntry {
    LutrisImportEntry {
        source_path: format!("/lutris/games/{name}.yml"),
        suggested_name: name.to_owned(),
        game_name: name.to_uppercase(),
        runner: "wine".to_owned(),
        launch_method: "proton_run".to_owned(),
        executable_path: format!("/games/{name}/game.exe"),
        prefix_path: format!("/games/{name}/prefix"),
        proton_path: "/proton/proton".to_owned(),
        warnings: if importable {
            Vec::new()
        } else {
            vec!["No executable was mapped.".to_owned()]
        },
        importable,
    }
}

fn preview() -> LutrisImportPreview {
    LutrisImportPreview {
        entries: vec![
            entry("alpha", true),
            entry("beta", true),
            entry("broken", false),
        ],
        lutris_root: Some("/lutris".to_owned()),
        diagnostics: vec!["One unreadable row was skipped.".to_owned()],
    }
}

fn result() -> LutrisImportResult {
    LutrisImportResult {
        results: vec![crosshook_view_model::install::LutrisImportEntryResult {
            source_path: "/lutris/games/alpha.yml".to_owned(),
            game_name: "ALPHA".to_owned(),
            outcome: crosshook_view_model::install::LutrisImportOutcome::Imported,
            profile_name: Some("alpha".to_owned()),
            profile_path: Some("/profiles/alpha.toml".to_owned()),
            error: None,
        }],
        imported_count: 1,
        skipped_count: 0,
        failed_count: 0,
    }
}

fn open_lutris(cx: &mut TestAppContext, fake: LutrisFake) -> Opened<'_> {
    let o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.screen.update(o.cx, |screen, cx| {
        screen.host.lutris = Some(Rc::new(fake));
        cx.notify();
    });
    o.cx.run_until_parked();
    o
}

impl Opened<'_> {
    fn lutris(&mut self, intent: LutrisImportIntent) {
        self.screen
            .update(self.cx, |screen, cx| screen.send_lutris(intent, cx));
        self.cx.run_until_parked();
    }

    fn lutris_stage(&self) -> LutrisImportStage {
        self.screen
            .read_with(self.cx, |screen, _| screen.lutris_model().stage())
    }
}

#[gpui::test]
fn lutris_prepare_select_progress_results_and_close(cx: &mut TestAppContext) {
    let fake = LutrisFake::with_previews(vec![preview()]);
    let mut o = open_lutris(cx, fake.clone());
    o.lutris(LutrisImportIntent::Open);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Selecting);
    assert_eq!(o.overlay_depth(), 1);
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.lutris_model().selected_count()),
        2,
        "every importable row starts selected"
    );

    o.lutris(LutrisImportIntent::SetRowChecked {
        index: 1,
        checked: false,
    });
    o.lutris(LutrisImportIntent::ConfirmImport);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Importing);
    assert_eq!(fake.0.borrow().starts, [vec![0]]);
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.lutris_feed_count()),
        1
    );
    o.lutris(LutrisImportIntent::Close);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Importing);
    assert_eq!(o.overlay_depth(), 1, "an uncancellable import stays open");

    fake.progress(0, 1, 1);
    o.cx.run_until_parked();
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .lutris_model()
            .progress()
            .and_then(LutrisImportProgress::percent)),
        Some(100)
    );
    fake.foreign_finish(0, result());
    o.cx.run_until_parked();
    assert_eq!(
        o.lutris_stage(),
        LutrisImportStage::Importing,
        "a foreign job cannot complete this import"
    );
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.lutris_feed_count()),
        1
    );
    fake.finish(0, result());
    o.cx.run_until_parked();
    assert_eq!(o.lutris_stage(), LutrisImportStage::Results);
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.lutris_feed_count()),
        0
    );
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .lutris_model()
            .summary()
            .map(|summary| summary.headline.clone())),
        Some("1 profile imported.".to_owned())
    );
    let results_focus = o.shell.read_with(o.cx, |shell, _| {
        shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    });
    assert!(
        results_focus
            .as_deref()
            .is_some_and(|id| id.ends_with(".close")),
        "Results lands focus on Close, got {results_focus:?}"
    );

    o.lutris(LutrisImportIntent::Close);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Idle);
    assert_eq!(o.overlay_depth(), 0);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .lutris_model()
            .notice()
            .map(str::to_owned)),
        Some("Imported 1 Lutris profile.".to_owned())
    );
}

#[gpui::test]
fn lutris_missing_default_root_uses_the_portal_directory(cx: &mut TestAppContext) {
    let missing = LutrisImportPreview {
        entries: Vec::new(),
        lutris_root: None,
        diagnostics: vec!["No default Lutris root.".to_owned()],
    };
    let fake = LutrisFake::with_previews(vec![missing, preview()]);
    let mut o = open_lutris(cx, fake.clone());
    o.lutris(LutrisImportIntent::Open);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Selecting);
    assert_eq!(
        fake.calls(),
        vec!["prepare:auto".to_owned(), format!("prepare:{INSTALLER}"),]
    );
}

#[gpui::test]
fn lutris_start_failure_keeps_selection_and_can_retry(cx: &mut TestAppContext) {
    let fake = LutrisFake::with_previews(vec![preview()]);
    fake.0.borrow_mut().start_error = Some(ServiceError::new(
        ServiceErrorKind::Conflict,
        "a Lutris import is already running",
    ));
    let mut o = open_lutris(cx, fake.clone());
    o.lutris(LutrisImportIntent::Open);
    o.lutris(LutrisImportIntent::ConfirmImport);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Selecting);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .lutris_model()
            .error()
            .map(str::to_owned)),
        Some("a Lutris import is already running".to_owned())
    );
    assert_eq!(o.overlay_depth(), 1);
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.lutris_feed_count()),
        0
    );

    o.lutris(LutrisImportIntent::ConfirmImport);
    assert_eq!(o.lutris_stage(), LutrisImportStage::Importing);
    assert_eq!(fake.0.borrow().starts.len(), 2);
    fake.finish(0, result());
    o.cx.run_until_parked();
    assert_eq!(o.lutris_stage(), LutrisImportStage::Results);
}

#[gpui::test]
fn lutris_late_prepared_callback_cannot_replace_current_mapped_entries(cx: &mut TestAppContext) {
    let fake = LutrisFake::default();
    fake.0.borrow_mut().hold_prepares = true;
    let mut o = open_lutris(cx, fake.clone());
    o.lutris(LutrisImportIntent::Open);
    fake.resolve_prepare(
        0,
        LutrisImportPreview {
            entries: Vec::new(),
            lutris_root: None,
            diagnostics: Vec::new(),
        },
    );
    o.cx.run_until_parked();
    let current = preview();
    fake.resolve_prepare(1, current.clone());
    o.cx.run_until_parked();
    assert_eq!(o.lutris_stage(), LutrisImportStage::Selecting);

    let stale = LutrisImportPreview {
        entries: vec![entry("stale", true)],
        lutris_root: Some("/stale-lutris".to_owned()),
        diagnostics: Vec::new(),
    };
    o.screen.update(o.cx, |screen, cx| {
        // The automatic prepare was request 1; the picked-directory preview
        // is request 3. This duplicates the late callback, not a model-only
        // intent, so the panel's mapped-entry guard is exercised.
        screen.lutris_prepared(1, Ok(PreparedLutris::for_test(stale)), cx);
    });
    o.cx.run_until_parked();
    o.lutris(LutrisImportIntent::ConfirmImport);
    let expected: Vec<String> = current
        .entries
        .iter()
        .map(|entry| entry.suggested_name.clone())
        .collect();
    assert_eq!(fake.0.borrow().prepared_names, [expected]);
    fake.finish(0, result());
    o.cx.run_until_parked();
}

#[gpui::test]
fn lutris_results_render_two_failed_rows_with_unique_alert_ids(cx: &mut TestAppContext) {
    let fake = LutrisFake::with_previews(vec![preview()]);
    let mut o = open_lutris(cx, fake.clone());
    o.lutris(LutrisImportIntent::Open);
    o.lutris(LutrisImportIntent::ConfirmImport);
    let first = crosshook_view_model::install::LutrisImportEntryResult {
        source_path: "/lutris/games/alpha.yml".to_owned(),
        game_name: "ALPHA".to_owned(),
        outcome: crosshook_view_model::install::LutrisImportOutcome::Failed,
        profile_name: None,
        profile_path: None,
        error: Some("first failure".to_owned()),
    };
    let second = crosshook_view_model::install::LutrisImportEntryResult {
        source_path: "/lutris/games/beta.yml".to_owned(),
        game_name: "BETA".to_owned(),
        error: Some("second failure".to_owned()),
        ..first.clone()
    };
    fake.finish(
        0,
        LutrisImportResult {
            results: vec![first, second],
            imported_count: 0,
            skipped_count: 0,
            failed_count: 2,
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.lutris_stage(), LutrisImportStage::Results);
    assert_eq!(o.overlay_depth(), 1);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .lutris_model()
            .summary()
            .map(|summary| summary.failures.len())),
        Some(2),
        "both failure alerts render without duplicate element ids"
    );
}

#[gpui::test]
fn lutris_escape_closes_selection_and_returns_focus(cx: &mut TestAppContext) {
    let fake = LutrisFake::with_previews(vec![preview()]);
    let mut o = open_lutris(cx, fake);
    let focused = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("install.game.lutris"), window, cx)
    });
    assert!(focused, "the real Install action is drawn and focusable");
    o.cx.run_until_parked();
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())),
        Some("install.game.lutris".to_owned()),
        "the trigger owns focus before opening"
    );
    o.key("enter");
    assert_eq!(o.lutris_stage(), LutrisImportStage::Selecting);
    assert_eq!(o.overlay_depth(), 1);
    o.key("escape");
    assert_eq!(o.lutris_stage(), LutrisImportStage::Idle);
    assert_eq!(o.overlay_depth(), 0);
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.lutris_feed_count()),
        0
    );
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())),
        Some("install.game.lutris".to_owned()),
        "the overlay returns focus to its trigger"
    );
}

#[cfg(feature = "test-support")]
mod community;
