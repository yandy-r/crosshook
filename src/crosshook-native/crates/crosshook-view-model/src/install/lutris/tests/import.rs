//! The import: the start request, the close lock, the ordered progress, the
//! failed start and its retry, the result summary, and closing.

use super::*;

fn snapshot(current: u64, total: Option<u64>, message: &str) -> I {
    I::Progress {
        request: IMPORT,
        progress: LutrisImportProgress {
            current,
            total,
            message: Some(message.to_owned()),
        },
    }
}

#[test]
fn confirm_starts_the_selected_rows_in_source_order() {
    let _ = Script::new(opened(vec![alpha(), beta(), gamma(), broken()]))
        .step(check(0, false), [])
        .step(
            I::ConfirmImport,
            [E::StartImport {
                request: IMPORT,
                indices: vec![1, 2],
            }],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Importing);
            assert!(m.is_busy());
            assert!(m.modal_open());
            assert!(!m.can_close());
            assert!(!m.can_import());
            assert_eq!(m.import_request(), Some(IMPORT));
            assert_eq!(m.import_button_label(), "Importing\u{2026}");
            assert_eq!(m.importing_text(), "Importing 2 profiles\u{2026}");
            assert_eq!(m.progress(), None);
            assert_eq!(
                m.progress_bar(),
                LutrisProgressBar::Hidden,
                "Classic hides the bar under three profiles"
            );
            assert_eq!(m.error(), None);
            assert_eq!(m.result(), None);
        });
}

#[test]
fn classic_shows_an_indeterminate_bar_from_three_profiles() {
    let model = importing(vec![alpha(), beta(), gamma(), broken()]);
    assert_eq!(model.importing_text(), "Importing 3 profiles\u{2026}");
    assert_eq!(model.progress_bar(), LutrisProgressBar::Indeterminate);
    assert_eq!(model.progress(), None);
}

#[test]
fn nothing_starts_or_closes_while_an_import_is_in_flight() {
    let _ = Script::new(importing(vec![alpha()]))
        .step(I::ConfirmImport, [])
        .step(I::Close, [])
        .step(I::Open, [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Importing);
            assert!(m.modal_open());
            assert!(!m.can_close());
            assert_eq!(m.import_request(), Some(IMPORT));
        });
}

#[test]
fn progress_moves_forward_and_is_determinate_with_a_total() {
    let _ = Script::new(importing(vec![alpha(), beta(), gamma(), broken()]))
        .step(progress(IMPORT, 1, Some(4)), [])
        .assert_state(|m| {
            assert_eq!(
                m.progress().and_then(LutrisImportProgress::percent),
                Some(25)
            );
            assert_eq!(m.progress_bar(), LutrisProgressBar::Determinate(25));
            assert_eq!(m.progress().and_then(|p| p.message.clone()), None);
        })
        .step(snapshot(2, Some(4), "Writing beta-game"), [])
        .assert_state(|m| {
            assert_eq!(
                m.progress().and_then(LutrisImportProgress::percent),
                Some(50)
            );
            assert_eq!(
                m.progress().and_then(|p| p.message.as_deref()),
                Some("Writing beta-game")
            );
        })
        // Out of order: ignored.
        .step(progress(IMPORT, 1, Some(4)), [])
        // The same snapshot again: a duplicate, ignored.
        .step(snapshot(2, Some(4), "Writing beta-game"), [])
        .assert_state(|m| {
            assert_eq!(
                m.progress().and_then(LutrisImportProgress::percent),
                Some(50)
            );
            assert_eq!(
                m.progress().and_then(|p| p.message.as_deref()),
                Some("Writing beta-game")
            );
        })
        // Above the total reads as done.
        .step(progress(IMPORT, 9, Some(4)), [])
        .assert_state(|m| {
            assert_eq!(m.progress_bar(), LutrisProgressBar::Determinate(100));
            assert_eq!(m.stage(), S::Importing, "progress never ends the import");
        });

    // An unknown total keeps the bar indeterminate; a same-count snapshot
    // with a new message still applies.
    let mut model = importing(vec![alpha()]);
    assert_eq!(
        model.reduce(snapshot(1, None, "Importing")),
        Vec::<E>::new()
    );
    assert_eq!(model.progress_bar(), LutrisProgressBar::Indeterminate);
    assert_eq!(
        model.progress().and_then(LutrisImportProgress::percent),
        None
    );
    assert!(model.reduce(snapshot(1, None, "Verifying")).is_empty());
    assert_eq!(
        model.progress().and_then(|p| p.message.as_deref()),
        Some("Verifying")
    );
    // Under three profiles without any snapshot there is no bar (Classic).
    let model = importing(vec![alpha(), beta()]);
    assert_eq!(model.progress_bar(), LutrisProgressBar::Hidden);
}

#[test]
fn progress_of_another_request_is_ignored() {
    let mut model = importing(vec![alpha()]);
    assert!(model.reduce(progress(IMPORT - 1, 1, Some(2))).is_empty());
    assert!(model.reduce(progress(IMPORT + 1, 1, Some(2))).is_empty());
    assert_eq!(model.progress(), None);
    assert_eq!(model.progress_bar(), LutrisProgressBar::Hidden);
}

#[test]
fn a_failed_start_returns_to_the_selection_with_the_error_and_allows_a_retry() {
    let _ = Script::new(opened(vec![alpha(), beta()]))
        .step(check(0, false), [])
        .step(
            I::ConfirmImport,
            [E::StartImport {
                request: IMPORT,
                indices: vec![1],
            }],
        )
        .step(
            finished(
                IMPORT,
                Err(error(
                    ServiceErrorKind::Unavailable,
                    "The profile store is unavailable.",
                )),
            ),
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Selecting);
            assert!(m.can_close());
            assert_eq!(m.error(), Some("The profile store is unavailable."));
            assert_eq!(m.selected_count(), 1, "the selection is kept");
            assert!(m.is_selected(1));
            assert!(m.can_import());
            assert_eq!(m.import_button_label(), "Import 1 Profile");
            assert_eq!(m.result(), None);
            assert_eq!(m.import_request(), None);
            assert_eq!(m.progress(), None);
        })
        // Retry: a new request, the same selection, no error.
        .step(
            I::ConfirmImport,
            [E::StartImport {
                request: IMPORT + 1,
                indices: vec![1],
            }],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Importing);
            assert_eq!(m.error(), None);
        })
        .step(
            finished(
                IMPORT + 1,
                Ok(result(vec![row(&beta(), O::Imported, None)])),
            ),
            [],
        )
        .assert_state(|m| assert_eq!(m.stage(), S::Results));

    // A cancelled start shows nothing.
    let mut model = importing(vec![alpha()]);
    let _ = model.reduce(finished(
        IMPORT,
        Err(error(
            ServiceErrorKind::Cancelled,
            "The task was cancelled.",
        )),
    ));
    assert_eq!(model.stage(), S::Selecting);
    assert_eq!(model.error(), None);
    assert!(model.can_import());
}

#[test]
fn a_completed_import_shows_the_classic_summary() {
    let rows = vec![
        row(&alpha(), O::Imported, None),
        row(&broken(), O::Skipped, Some("Entry is not importable.")),
        row(&beta(), O::Failed, Some("Invalid profile name.")),
        row(&gamma(), O::Failed, None),
    ];
    let _ = Script::new(importing(vec![alpha(), beta(), gamma(), broken()]))
        .step(finished(IMPORT, Ok(result(rows))), [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Results);
            assert!(m.modal_open());
            assert!(m.can_close());
            assert!(!m.is_busy());
            assert_eq!(m.import_request(), None);
            assert_eq!(m.progress(), None);
            assert_eq!(m.progress_bar(), LutrisProgressBar::Hidden);
            assert_eq!(m.error(), None);
            assert_eq!(m.result().map(|r| r.imported_count), Some(1));
            let summary = m.summary().expect("the import reported");
            assert_eq!(summary.headline, "1 profile imported.");
            assert_eq!(summary.failed.as_deref(), Some("2 failed."));
            assert_eq!(summary.skipped.as_deref(), Some("1 skipped."));
            assert_eq!(
                summary.failures,
                vec![
                    LutrisImportFailure {
                        game_name: "Beta Game".to_owned(),
                        error: "Invalid profile name.".to_owned(),
                    },
                    LutrisImportFailure {
                        game_name: "Gamma".to_owned(),
                        error: UNKNOWN_ERROR.to_owned(),
                    },
                ],
                "failed rows in result order, a missing error reads Unknown error"
            );
        });

    // Plural headline, no optional parts.
    let mut model = importing(vec![alpha(), beta()]);
    let _ = model.reduce(finished(
        IMPORT,
        Ok(result(vec![
            row(&alpha(), O::Imported, None),
            row(&beta(), O::Imported, None),
        ])),
    ));
    let summary = model.summary().expect("the import reported");
    assert_eq!(summary.headline, "2 profiles imported.");
    assert_eq!(
        (summary.failed.clone(), summary.skipped.clone()),
        (None, None)
    );
    assert!(summary.failures.is_empty());
}

#[test]
fn a_duplicate_or_stale_completion_is_ignored() {
    let mut model = importing(vec![alpha()]);
    let _ = model.reduce(finished(
        IMPORT,
        Ok(result(vec![row(&alpha(), O::Imported, None)])),
    ));
    // The same completion again, one of another request, and late progress.
    assert!(model
        .reduce(finished(
            IMPORT,
            Ok(result(vec![row(&alpha(), O::Failed, Some("late"))])),
        ))
        .is_empty());
    assert!(model
        .reduce(finished(IMPORT - 1, Ok(result(vec![]))))
        .is_empty());
    assert!(model.reduce(progress(IMPORT, 1, Some(1))).is_empty());
    assert_eq!(model.stage(), S::Results);
    assert_eq!(
        model.summary().map(|s| s.headline.clone()),
        Some("1 profile imported.".to_owned())
    );
    assert_eq!(model.progress(), None);

    // After a failed start and a retry, the failed request's late completion
    // does not end the retry.
    let mut model = importing(vec![alpha()]);
    let _ = model.reduce(finished(
        IMPORT,
        Err(error(ServiceErrorKind::Internal, "boom")),
    ));
    let _ = model.reduce(I::ConfirmImport);
    assert!(model
        .reduce(finished(IMPORT, Ok(result(vec![]))))
        .is_empty());
    assert!(model.reduce(progress(IMPORT, 1, Some(1))).is_empty());
    assert_eq!(model.stage(), S::Importing);
    assert_eq!(model.import_request(), Some(IMPORT + 1));
    assert_eq!(model.result(), None);

    // A completion while the selection is shown (before any retry) too.
    let mut model = importing(vec![alpha()]);
    let _ = model.reduce(finished(
        IMPORT,
        Err(error(ServiceErrorKind::Internal, "boom")),
    ));
    assert!(model
        .reduce(finished(IMPORT, Ok(result(vec![]))))
        .is_empty());
    assert_eq!(model.stage(), S::Selecting);
    assert_eq!(model.result(), None);
}

#[test]
fn closing_after_results_returns_to_idle_with_the_page_notice() {
    let rows = vec![
        row(&alpha(), O::Imported, None),
        row(&beta(), O::Skipped, None),
        row(&gamma(), O::Failed, Some("Invalid profile name.")),
    ];
    let _ = Script::new(importing(vec![alpha(), beta(), gamma()]))
        .step(finished(IMPORT, Ok(result(rows))), [])
        .step(I::Close, [E::CloseModal])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert!(!m.modal_open());
            assert!(!m.is_busy());
            assert!(!m.can_close());
            assert_eq!(m.preview(), None);
            assert!(m.entries().is_empty());
            assert_eq!(m.result(), None);
            assert_eq!(m.summary(), None);
            assert_eq!(m.selected_count(), 0);
            assert_eq!(m.error(), None);
            assert_eq!(
                m.notice(),
                Some("Imported 1 Lutris profile (1 skipped) (1 failed).")
            );
        })
        // Nothing left to close; the next Open is a new request.
        .step(I::Close, [])
        .step(I::Open, [prepare(IMPORT + 1, None)])
        .assert_state(|m| assert_eq!(m.notice(), None));

    // No skipped or failed entries: no parenthesized parts.
    let mut model = importing(vec![alpha(), beta()]);
    let _ = model.reduce(finished(
        IMPORT,
        Ok(result(vec![
            row(&alpha(), O::Imported, None),
            row(&beta(), O::Imported, None),
        ])),
    ));
    assert_eq!(
        model.result().map(LutrisImportResult::page_notice),
        Some("Imported 2 Lutris profiles.".to_owned())
    );
}

#[test]
fn closing_the_selection_keeps_an_import_error_for_the_page() {
    let mut model = importing(vec![alpha()]);
    let _ = model.reduce(finished(
        IMPORT,
        Err(error(
            ServiceErrorKind::Unavailable,
            "The profile store is unavailable.",
        )),
    ));
    assert_eq!(model.reduce(I::Close), [E::CloseModal]);
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.error(), Some("The profile store is unavailable."));
    assert_eq!(model.notice(), None);
    assert_eq!(model.preview(), None);

    // A clean selection closes without carrying anything over.
    let mut model = opened(vec![alpha()]);
    assert_eq!(model.reduce(I::Close), [E::CloseModal]);
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.error(), None);
    assert_eq!(model.notice(), None);
    assert_eq!(model.selected_count(), 0);
    assert_eq!(model.reduce(I::Open), [prepare(IMPORT, None)]);
}

#[test]
fn percent_is_bounded_and_unknown_without_a_total() {
    let percent = |current, total| {
        LutrisImportProgress {
            current,
            total,
            message: None,
        }
        .percent()
    };
    assert_eq!(percent(5, Some(0)), None);
    assert_eq!(percent(900, Some(100)), Some(100));
    assert_eq!(percent(5, None), None);
    assert_eq!(percent(u64::MAX, Some(1)), Some(100));
}
