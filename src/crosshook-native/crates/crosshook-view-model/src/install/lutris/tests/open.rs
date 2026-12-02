//! Opening: the automatic prepare, the chooser (picked, cancelled, failed),
//! the second missing root, and the stale answers of an earlier request.

use super::*;

#[test]
fn a_new_model_is_closed_with_no_texts() {
    let model = LutrisImportModel::new();
    assert_eq!(model.stage(), S::Idle);
    assert!(!model.is_busy());
    assert!(!model.modal_open());
    assert!(!model.can_close());
    assert_eq!(model.button_label(), "Import from Lutris");
    assert_eq!(model.preview(), None);
    assert!(model.entries().is_empty());
    assert!(model.diagnostics().is_empty());
    assert_eq!(model.lutris_root(), None);
    assert_eq!(model.error(), None);
    assert_eq!(model.notice(), None);
    assert_eq!(model.progress(), None);
    assert_eq!(model.result(), None);
    assert_eq!(model.import_request(), None);
    assert_eq!(LutrisImportModel::default().stage(), S::Idle);
}

#[test]
fn open_prepares_the_default_root_and_a_root_opens_the_modal() {
    let _ = Script::new(LutrisImportModel::new())
        .step(I::Open, [prepare(1, None)])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Preparing);
            assert!(m.is_busy());
            assert_eq!(m.button_label(), "Scanning Lutris\u{2026}");
            assert!(!m.modal_open());
            assert!(!m.can_close());
            assert_eq!(m.preview(), None);
        })
        .step(
            prepared(1, Ok(preview(ROOT, vec![alpha(), beta(), broken()]))),
            [E::OpenModal],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Selecting);
            assert!(!m.is_busy());
            assert!(m.modal_open());
            assert!(m.can_close());
            assert_eq!(m.button_label(), "Import from Lutris");
            assert_eq!(m.lutris_root(), Some(ROOT));
            assert_eq!(
                m.source_text().as_deref(),
                Some("Source: /home/user/.lutris")
            );
            assert_eq!(m.entry_count(), 3);
            assert_eq!(m.importable_indices(), [0, 1]);
            assert_eq!(m.skipped_indices(), [2]);
            assert_eq!(m.importable_count(), 2);
            // Every importable row starts selected; the skipped one cannot be.
            assert_eq!(m.selected_count(), 2);
            assert_eq!(m.selection(), Sel::All);
            assert!(m.is_selected(0));
            assert!(m.is_selected(1));
            assert!(!m.is_selected(2));
            assert!(m.can_import());
            assert_eq!(m.error(), None);
            assert_eq!(m.result(), None);
        });
}

#[test]
fn a_missing_default_root_asks_once_for_a_directory_and_a_picked_one_prepares_again() {
    let _ = Script::new(LutrisImportModel::new())
        .step(I::Open, [prepare(1, None)])
        .step(
            prepared(1, Ok(missing(&["Lutris library directory was not found."]))),
            [pick(2)],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Picking);
            assert!(m.is_busy());
            assert_eq!(m.error(), None, "the first miss is not an error");
            assert!(!m.modal_open());
            assert!(!m.can_close());
        })
        .step(picked(2, Ok(Some(PICKED))), [prepare(3, Some(PICKED))])
        .assert_state(|m| assert_eq!(m.stage(), S::Preparing))
        .step(
            prepared(3, Ok(preview(PICKED, vec![alpha()]))),
            [E::OpenModal],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Selecting);
            assert_eq!(m.lutris_root(), Some(PICKED));
            assert_eq!(m.selected_count(), 1);
            assert_eq!(m.error(), None);
        });
}

#[test]
fn a_cancelled_chooser_returns_to_idle_without_an_error() {
    for answer in [picked(2, Ok(None)), picked(2, Ok(Some("")))] {
        let mut model = picking();
        assert!(model.reduce(answer).is_empty());
        assert_eq!(model.stage(), S::Idle);
        assert_eq!(model.error(), None);
        assert_eq!(model.notice(), None);
        assert!(!model.is_busy());
        assert!(!model.modal_open());
        assert_eq!(model.preview(), None);
        // The counter survived the cancelled opening.
        assert_eq!(model.reduce(I::Open), [prepare(3, None)]);
    }
}

#[test]
fn a_second_missing_root_is_the_joined_diagnostics_or_the_classic_fallback() {
    for (diagnostics, expected) in [
        (
            vec![
                "Skipped 'a.yml': invalid YAML.",
                "Skipped 'b.yml': invalid YAML.",
            ],
            "Skipped 'a.yml': invalid YAML. Skipped 'b.yml': invalid YAML.",
        ),
        (vec![], ROOT_NOT_FOUND),
    ] {
        let mut model = picking();
        let _ = model.reduce(picked(2, Ok(Some(PICKED))));
        assert_eq!(model.stage(), S::Preparing);
        assert!(model
            .reduce(prepared(3, Ok(missing(&diagnostics))))
            .is_empty());
        assert_eq!(model.stage(), S::Idle);
        assert_eq!(model.error(), Some(expected));
        assert!(!model.modal_open(), "no preview, so no modal");
        assert!(!model.is_busy());
        assert!(!model.can_close());
        assert_eq!(model.preview(), None);
        // Open again: a fresh request, and the error goes.
        assert_eq!(model.reduce(I::Open), [prepare(4, None)]);
        assert_eq!(model.error(), None);
    }
}

#[test]
fn a_failed_prepare_or_chooser_shows_the_error_on_the_page() {
    let mut model = LutrisImportModel::new();
    let _ = model.reduce(I::Open);
    assert!(model
        .reduce(prepared(
            1,
            Err(error(
                ServiceErrorKind::Io,
                "The Lutris library could not be read.",
            )),
        ))
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.error(), Some("The Lutris library could not be read."));

    let mut model = picking();
    assert!(model
        .reduce(picked(
            2,
            Err(error(
                ServiceErrorKind::Unavailable,
                "The desktop portal is unavailable.",
            )),
        ))
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.error(), Some("The desktop portal is unavailable."));
}

#[test]
fn a_cancelled_answer_shows_nothing() {
    let cancelled = || error(ServiceErrorKind::Cancelled, "The task was cancelled.");
    let mut model = LutrisImportModel::new();
    let _ = model.reduce(I::Open);
    assert!(model.reduce(prepared(1, Err(cancelled()))).is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.error(), None);

    let mut model = picking();
    assert!(model.reduce(picked(2, Err(cancelled()))).is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.error(), None);
}

#[test]
fn stale_prepare_and_chooser_answers_never_replace_newer_state() {
    let mut model = opened_after_pick(vec![alpha()]);
    // The automatic prepare's answer again, now with a root of its own.
    assert!(model
        .reduce(prepared(1, Ok(preview(ROOT, vec![beta(), gamma()]))))
        .is_empty());
    // The chooser's answer again.
    assert!(model.reduce(picked(2, Ok(Some(ROOT)))).is_empty());
    // An answer to a request that was never issued.
    assert!(model
        .reduce(prepared(99, Ok(preview(ROOT, vec![]))))
        .is_empty());
    assert!(model.reduce(picked(99, Ok(Some(ROOT)))).is_empty());
    assert_eq!(model.stage(), S::Selecting);
    assert_eq!(model.lutris_root(), Some(PICKED));
    assert_eq!(model.entry_count(), 1);
    assert_eq!(model.selected_count(), 1);
}

#[test]
fn open_and_close_are_ignored_unless_their_stage_allows() {
    let mut model = LutrisImportModel::new();
    assert_eq!(model.reduce(I::Open), [prepare(1, None)]);
    assert!(model.reduce(I::Open).is_empty(), "preparing");
    assert!(model.reduce(I::Close).is_empty(), "no modal yet");
    let _ = model.reduce(prepared(1, Ok(missing(&[]))));
    assert!(model.reduce(I::Open).is_empty(), "picking");
    assert!(model.reduce(I::Close).is_empty(), "still no modal");
    let _ = model.reduce(picked(2, Ok(Some(PICKED))));
    assert!(model.reduce(I::Open).is_empty(), "preparing the directory");
    let _ = model.reduce(prepared(3, Ok(preview(PICKED, vec![alpha()]))));
    assert!(model.reduce(I::Open).is_empty(), "the modal is open");
    assert_eq!(model.reduce(I::ConfirmImport).len(), 1);
    assert!(model.reduce(I::Open).is_empty(), "importing");
    let _ = model.reduce(finished(PICKED_IMPORT, Ok(result(vec![]))));
    assert!(model.reduce(I::Open).is_empty(), "results");
}
