//! The rows: the default selection, toggles, Select All, the empty and the
//! all-skipped previews, and the texts Classic renders per row.

use super::*;

#[test]
fn rows_toggle_one_at_a_time_and_select_all_flips_between_all_and_none() {
    let _ = Script::new(opened(vec![alpha(), beta(), broken()]))
        .step(check(0, false), [])
        .assert_state(|m| {
            assert_eq!(m.selection(), Sel::Partial);
            assert_eq!(m.selected_count(), 1);
            assert!(!m.is_selected(0));
            assert!(m.is_selected(1));
            assert!(m.can_import());
            assert_eq!(m.import_button_label(), "Import 1 Profile");
        })
        // Setting the same state again changes nothing.
        .step(check(0, false), [])
        .assert_state(|m| assert_eq!(m.selected_count(), 1))
        // Partial: Select All takes every importable row.
        .step(I::ToggleSelectAll, [])
        .assert_state(|m| {
            assert_eq!(m.selection(), Sel::All);
            assert_eq!(m.selected_count(), 2);
            assert_eq!(m.import_button_label(), "Import 2 Profiles");
        })
        // All: Select All clears them.
        .step(I::ToggleSelectAll, [])
        .assert_state(|m| {
            assert_eq!(m.selection(), Sel::None);
            assert_eq!(m.selected_count(), 0);
            assert!(!m.can_import());
            assert_eq!(m.import_button_label(), "Import 0 Profiles");
        })
        // Nothing selected: Import does nothing.
        .step(I::ConfirmImport, [])
        .assert_state(|m| assert_eq!(m.stage(), S::Selecting))
        // None: Select All takes them all again.
        .step(I::ToggleSelectAll, [])
        .assert_state(|m| {
            assert_eq!(m.selection(), Sel::All);
            assert!(m.is_selected(0));
            assert!(m.is_selected(1));
        });
}

#[test]
fn a_non_importable_row_cannot_be_selected() {
    let _ = Script::new(opened(vec![alpha(), broken()]))
        .step(check(1, true), [])
        .assert_state(|m| {
            assert!(!m.is_selected(1));
            assert!(!m.can_toggle(1));
            assert!(m.can_toggle(0));
            assert_eq!(m.selected_count(), 1);
            assert_eq!(m.selection(), Sel::All, "still every importable row");
        })
        // An index past the list is ignored too.
        .step(check(7, true), [])
        .assert_state(|m| assert_eq!(m.selected_count(), 1));
}

#[test]
fn an_empty_preview_opens_with_nothing_to_import() {
    let _ = Script::new(LutrisImportModel::new())
        .step(I::Open, [prepare(1, None)])
        .step(prepared(1, Ok(preview(ROOT, vec![]))), [E::OpenModal])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Selecting);
            assert_eq!(m.entry_count(), 0);
            assert_eq!(m.importable_count(), 0);
            assert!(m.importable_indices().is_empty());
            assert!(m.skipped_indices().is_empty());
            assert_eq!(m.selection(), Sel::None);
            assert_eq!(m.empty_list_message(), Some(EMPTY_LIST_MESSAGE));
            assert_eq!(m.title_suffix(), None);
            assert!(!m.can_import());
            assert!(m.can_close());
        })
        .step(I::ToggleSelectAll, [])
        .step(I::ConfirmImport, [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Selecting);
            assert_eq!(m.selection(), Sel::None);
        });
}

#[test]
fn a_preview_of_only_skipped_rows_imports_nothing() {
    let model = opened(vec![broken()]);
    assert_eq!(model.importable_count(), 0);
    assert!(model.importable_indices().is_empty());
    assert_eq!(model.skipped_indices(), [0]);
    assert_eq!(model.selection(), Sel::None);
    assert_eq!(model.empty_list_message(), None, "the row is listed");
    assert_eq!(model.title_suffix().as_deref(), Some("(1 game)"));
    assert!(!model.can_import());
    assert_eq!(
        model.entries()[0].warnings_text(),
        "Missing game executable"
    );
}

#[test]
fn the_selection_is_frozen_while_importing() {
    let _ = Script::new(importing(vec![alpha(), beta(), broken()]))
        .step(check(0, false), [])
        .step(check(2, true), [])
        .step(I::ToggleSelectAll, [])
        .assert_state(|m| {
            assert_eq!(m.selected_count(), 2);
            assert_eq!(m.selection(), Sel::All);
            assert!(!m.can_toggle(0));
            assert!(!m.is_selected(2));
        });
}

#[test]
fn row_texts_match_classic() {
    let alpha = alpha();
    assert_eq!(
        alpha.mapped_summary(),
        format!(
            "Launch: proton_run \u{b7} Exe: /mnt/games/alpha-quest/Game.exe \u{b7} \
             Prefix: /prefixes/alpha-quest \u{b7} Proton: {PROTON}"
        )
    );
    assert_eq!(alpha.subtitle(), "alpha-quest \u{b7} wine");
    assert_eq!(alpha.warnings_text(), "");
    assert_eq!(beta().warnings_text(), "Runner build not installed on host");
    assert_eq!(
        with_warnings(alpha, &["One", "Two"]).warnings_text(),
        "One \u{b7} Two"
    );
    assert_eq!(
        LutrisImportEntry::default().mapped_summary(),
        NO_MAPPED_FIELDS
    );
    let partial = LutrisImportEntry {
        launch_method: "native".to_owned(),
        prefix_path: "/pfx".to_owned(),
        ..LutrisImportEntry::default()
    };
    assert_eq!(
        partial.mapped_summary(),
        "Launch: native \u{b7} Prefix: /pfx"
    );
}

#[test]
fn the_modal_texts_follow_the_preview_and_the_stage() {
    let model = opened(vec![alpha(), beta(), broken()]);
    assert_eq!(model.title_suffix().as_deref(), Some("(3 games)"));
    assert_eq!(
        model.source_text().as_deref(),
        Some("Source: /home/user/.lutris")
    );
    assert_eq!(model.import_button_label(), "Import 2 Profiles");
    assert_eq!(model.progress_bar(), LutrisProgressBar::Hidden);
    assert_eq!(model.importing_text(), "Importing 2 profiles\u{2026}");

    // Diagnostics show with the rows; the suffix is pluralized Classic's way.
    let mut scan = preview(ROOT, vec![alpha()]);
    scan.diagnostics
        .push("Skipped '/home/user/.lutris/games/x.yml': invalid YAML".to_owned());
    let mut model = LutrisImportModel::new();
    let _ = model.reduce(I::Open);
    let _ = model.reduce(prepared(1, Ok(scan)));
    assert_eq!(
        model.diagnostics(),
        ["Skipped '/home/user/.lutris/games/x.yml': invalid YAML"]
    );
    assert_eq!(model.title_suffix().as_deref(), Some("(1 game)"));
    // The suffix and the error line belong to the selection only.
    let _ = model.reduce(I::ConfirmImport);
    assert_eq!(model.title_suffix(), None);
    let _ = model.reduce(finished(
        IMPORT,
        Ok(result(vec![row(&alpha(), O::Imported, None)])),
    ));
    assert_eq!(model.title_suffix(), None);
    assert_eq!(
        model.source_text().as_deref(),
        Some("Source: /home/user/.lutris")
    );
}
