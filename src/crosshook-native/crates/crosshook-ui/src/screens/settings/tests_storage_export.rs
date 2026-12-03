//! Storage Health and Diagnostic Export (M3-09): every control's accessible
//! name (scan, sort, target checkbox, remove, the confirmation's buttons,
//! export, Open folder, Copy path), and a failed export's visible error.

use std::path::PathBuf;

use crosshook_view_model::error::{ServiceError, ServiceErrorKind};
use crosshook_view_model::settings::diagnostics::{DiagnosticsEffect, ExportPhase};
use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use super::diagnostics::{COPY_PATH_ID, EXPORT_ID, OPEN_FOLDER_ID, REDACT_ID};
use super::prefix_storage::{target_focus_id, REMOVE_ID, SCAN_ID, SORT_ID};
use super::tests::{depth, open, page, press};
use super::tests_traversal::{name_of, names};

#[gpui::test]
fn storage_health_controls_and_the_cleanup_confirmation_have_accessible_names(
    cx: &mut TestAppContext,
) {
    let (view, cx, _) = open(cx, SettingsSection::StorageHealth);
    cx.update(|_, cx| cx.set_global(snapshot::Recorder::default()));
    assert_eq!(name_of(&names(cx), SCAN_ID), "Run Scan");

    press(&view, cx, SCAN_ID);
    press(&view, cx, target_focus_id(0));
    let scanned = names(cx);
    for id in [
        SCAN_ID.to_owned(),
        SORT_ID.to_owned(),
        target_focus_id(0),
        target_focus_id(1),
        REMOVE_ID.to_owned(),
    ] {
        assert!(!name_of(&scanned, &id).is_empty(), "{id} has no name");
    }
    assert!(
        name_of(&scanned, &target_focus_id(0)).contains("~/prefixes/orphan"),
        "a target checkbox names its path: {:?}",
        name_of(&scanned, &target_focus_id(0))
    );

    press(&view, cx, REMOVE_ID);
    assert_eq!(depth(&view, cx), 1, "the confirmation is open");
    let dialog = names(cx);
    let button = |suffix: &str| {
        dialog
            .iter()
            .find(|(key, _)| key.starts_with("overlay.") && key.ends_with(suffix))
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| panic!("no {suffix} button: {dialog:?}"))
    };
    assert_eq!(button(".cancel"), "Cancel");
    assert_eq!(button(".confirm"), "Delete");
}

#[gpui::test]
fn diagnostic_export_controls_have_accessible_names(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, SettingsSection::DiagnosticExport);
    cx.update(|_, cx| cx.set_global(snapshot::Recorder::default()));
    let idle = names(cx);
    assert_eq!(name_of(&idle, EXPORT_ID), "Export Diagnostic Bundle…");
    assert_eq!(name_of(&idle, REDACT_ID), "Redact home directory paths");

    log.borrow_mut().pick = Some(PathBuf::from("/home/u/bug/crosshook-diagnostics.tar.gz"));
    press(&view, cx, EXPORT_ID);
    let done = names(cx);
    assert_eq!(name_of(&done, OPEN_FOLDER_ID), "Open folder");
    assert_eq!(name_of(&done, COPY_PATH_ID), "Copy path");
    assert!(!name_of(&done, EXPORT_ID).is_empty());
}

#[gpui::test]
fn a_failed_export_shows_the_error_and_can_be_retried(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, SettingsSection::DiagnosticExport);
    let file = PathBuf::from("/home/u/bug/crosshook-diagnostics.tar.gz");
    log.borrow_mut().pick = Some(file.clone());
    log.borrow_mut().export_error = Some(ServiceError::new(
        ServiceErrorKind::Io,
        "the destination is not writable",
    ));

    press(&view, cx, EXPORT_ID);
    assert_eq!(log.borrow().exports.len(), 1, "the export ran once");
    let screen = page(&view, cx);
    let (phase, error, done) = screen.read_with(cx, |s, _| {
        let vm = s.diagnostics_model();
        (
            vm.phase(),
            vm.error().map(ToOwned::to_owned),
            vm.done().cloned(),
        )
    });
    assert_eq!(phase, ExportPhase::Idle, "the button is usable again");
    assert_eq!(error.as_deref(), Some("the destination is not writable"));
    assert!(done.is_none());
    // No result: neither Open folder nor Copy path is offered.
    for id in [OPEN_FOLDER_ID, COPY_PATH_ID] {
        let id = FocusId::from(id);
        let drawn = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
        assert!(!drawn, "{id} without a bundle");
    }

    // Exporting again after the failure succeeds and clears the error.
    log.borrow_mut().export_error = None;
    press(&view, cx, EXPORT_ID);
    assert_eq!(
        log.borrow().exports.last(),
        Some(&DiagnosticsEffect::Export {
            path: file,
            replace: true,
            redact_paths: true,
        })
    );
    let error = screen.read_with(cx, |s, _| {
        s.diagnostics_model().error().map(ToOwned::to_owned)
    });
    assert_eq!(error, None);
    press(&view, cx, OPEN_FOLDER_ID);
}
