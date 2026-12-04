//! Import Preset and the import review (Classic `CollectionImportReviewModal`) through the
//! portal adapter fake: the ported `collections.spec.ts` "import preset flow" (open, Escape),
//! cancel writing nothing, ambiguous entries gating Import, every launch default drawn, a
//! taken name (also one created while the review is open), a second import while a preview
//! is still being read, and failures.

use std::rc::Rc;

use crosshook_view_model::library::collection_import::{
    AmbiguousEntry, ImportCandidate, ImportReview, Pick,
};

use super::chooser::ScriptedChooser;
use super::view::tab_to;
use super::*;
use crate::shell::view::collections::IMPORT_ID;

fn review() -> ImportReview {
    ImportReview {
        name: "Imported".into(),
        description: Some("from a file".into()),
        matched: vec![("alpha".into(), "Alpha Quest".into())],
        ambiguous: vec![AmbiguousEntry {
            label: "Twin".into(),
            steam_app_id: "1".into(),
            candidates: vec![
                ImportCandidate {
                    profile: "beta".into(),
                    label: "beta — Beta Racer".into(),
                },
                ImportCandidate {
                    profile: "gamma".into(),
                    label: "gamma — Gamma".into(),
                },
            ],
        }],
        unmatched: vec!["Missing — steam 9".into()],
        defaults: vec![
            "method = \"proton_run\"".into(),
            "custom_env_vars.LD_PRELOAD = \"/tmp/x.so\"".into(),
            "gamescope.enabled = true".into(),
        ],
    }
}

fn start_import(view: &Entity<Shell>, cx: &mut VisualTestContext, store: &FakeCollections) {
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::picking("/home/user/p.toml")));
    store.0.borrow_mut().import_review = Some(review());
    redraw(view, cx);
    focus(view, cx, IMPORT_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

/// Redraws the shell, so the sidebar shows Import Preset once the fake has a chooser.
fn redraw(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

fn draft(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<Pick> {
    view.read_with(cx, |shell, _| shell.import_draft_for_test())
        .and_then(|draft| draft.picks.first().copied())
}

/// `collections.spec.ts` "import preset flow": Import Preset opens the review, Escape closes
/// it and nothing is written.
#[gpui::test]
fn import_preset_opens_the_review_and_escape_writes_nothing(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    assert_eq!(
        store.0.borrow().previews,
        [std::path::PathBuf::from("/home/user/p.toml")]
    );
    assert_eq!(depth(&view, cx), 1, "the review is open");
    let on_name = focused(&view, cx).is_some_and(|id| id.as_str().ends_with(".name"));
    assert!(on_name, "focus starts on the name field");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    let store = store.0.borrow();
    assert!(store.applied.is_empty(), "cancel writes nothing");
    assert_eq!(store.discarded, 1, "the preview is forgotten");
    assert_eq!(store.all.len(), 2, "no collection was created");
}

#[gpui::test]
fn cancel_writes_nothing(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    tab_to(&view, cx, "cancel");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert!(store.0.borrow().applied.is_empty());
    assert_eq!(store.0.borrow().discarded, 1);
}

#[gpui::test]
fn every_launch_default_is_drawn_before_import(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    assert_eq!(review().defaults.len(), 3);
    for selector in [
        "collections.import.default.0",
        "collections.import.default.1",
        "collections.import.default.2",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is drawn");
    }
    assert!(cx.debug_bounds("collections.import.default.3").is_none());
}

#[gpui::test]
fn ambiguous_entries_must_be_answered_then_import_writes_the_answers(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    assert_eq!(draft(&view, cx), Some(Pick::Unset));
    // Import is disabled, so Enter in the name field does nothing yet.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.0.borrow().applied.is_empty());

    // Skip, beta, gamma: choose gamma.
    tab_to(&view, cx, "entry.0.2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(draft(&view, cx), Some(Pick::Profile(1)));
    tab_to(&view, cx, "import");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(
        store.0.borrow().applied,
        [(
            "Imported".to_owned(),
            Some("from a file".to_owned()),
            vec![Some("gamma".to_owned())]
        )]
    );
    assert_eq!(depth(&view, cx), 0, "the review closes");
    let names: Vec<String> = view.read_with(cx, |shell, _| {
        shell
            .collection_rows()
            .iter()
            .map(|row| row.name.clone())
            .collect()
    });
    assert!(
        names.contains(&"Imported".to_owned()),
        "the sidebar shows it: {names:?}"
    );
}

#[gpui::test]
fn a_taken_name_blocks_import(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    tab_to(&view, cx, "entry.0.0");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // Rename to an existing collection's name (ignoring case).
    tab_to(&view, cx, "name");
    for _ in 0.."Imported".len() {
        cx.simulate_keystrokes("backspace");
    }
    cx.simulate_input("rpgs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        store.0.borrow().applied.is_empty(),
        "a taken name never reaches the store"
    );
    assert_eq!(depth(&view, cx), 1);
}

#[gpui::test]
fn a_failed_import_stays_in_the_review(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    store.0.borrow_mut().fail_apply =
        Some("A collection named \"Imported\" already exists.".into());
    tab_to(&view, cx, "entry.0.0");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    tab_to(&view, cx, "import");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().applied.len(), 1);
    assert_eq!(depth(&view, cx), 1, "the review stays for a retry");
    assert!(cx.debug_bounds("collections.import.error").is_some());
}

#[gpui::test]
fn an_unreadable_preset_opens_no_review(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::picking("/home/user/bad.toml")));
    redraw(&view, cx);
    focus(&view, cx, IMPORT_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().previews.len(), 1);
    assert!(view
        .read_with(cx, |shell, _| shell.import_draft_for_test())
        .is_none());
    assert!(store.0.borrow().applied.is_empty());
}

#[gpui::test]
fn a_cancelled_chooser_previews_nothing(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::cancelling()));
    redraw(&view, cx);
    focus(&view, cx, IMPORT_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.0.borrow().previews.is_empty());
    assert_eq!(depth(&view, cx), 0);
}

/// A second Import Preset while the first file is still being read is ignored, so the
/// review that opens always applies its own preview.
#[gpui::test]
fn a_second_import_waits_for_the_first_preview(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().hold_previews = true;
    start_import(&view, cx, &store);
    assert_eq!(store.0.borrow().previews.len(), 1);
    assert_eq!(depth(&view, cx), 0, "the preview is still being read");

    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::picking("/home/user/b.toml")));
    redraw(&view, cx);
    focus(&view, cx, IMPORT_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        store.0.borrow().previews.len(),
        1,
        "no second preview can replace the first"
    );

    let held = std::mem::take(&mut store.0.borrow_mut().held_previews);
    for sender in held {
        let _ = sender.send(());
    }
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "the review opens");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    store.0.borrow_mut().hold_previews = false;
    let importing = view.read_with(cx, |shell, _| shell.import_draft_for_test().is_some());
    assert!(!importing, "the review is closed");
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::picking("/home/user/q.toml")));
    redraw(&view, cx);
    focus(&view, cx, IMPORT_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        store.0.borrow().previews.len(),
        2,
        "import works again after"
    );
}

/// A launch default longer than any line cap is still stored whole, so the review shows it
/// whole: nothing past an ellipsis can hide a library path.
#[gpui::test]
fn a_long_launch_default_is_drawn_whole(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    let tail = "/opt/hidden/last.so";
    let long = format!(
        "custom_env_vars.LD_PRELOAD = \"{}{tail}\"",
        "/usr/lib/a.so:".repeat(40)
    );
    let mut long_review = review();
    long_review.defaults = vec![long];
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::picking("/home/user/p.toml")));
    store.0.borrow_mut().import_review = Some(long_review);
    redraw(&view, cx);
    focus(&view, cx, IMPORT_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1);
    let drawn = view.read_with(cx, |shell, _| shell.import_default_lines_for_test());
    assert!(
        drawn
            .first()
            .is_some_and(|line| line.ends_with(&format!("{tail}\""))),
        "the whole value is drawn: {drawn:?}"
    );
}

/// A collection created while the review is open blocks its name too.
#[gpui::test]
fn a_name_taken_after_the_review_opened_blocks_import(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    start_import(&view, cx, &store);
    tab_to(&view, cx, "entry.0.0");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    store.0.borrow_mut().all.push(CollectionSummary {
        id: "imported".into(),
        name: "Imported".into(),
    });
    view.update(cx, Shell::reload_collections);
    cx.run_until_parked();
    let taken = view.read_with(cx, |shell, _| shell.import_name_error_for_test());
    assert!(taken.is_some(), "the review now marks the name as taken");
    tab_to(&view, cx, "name");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.0.borrow().applied.is_empty());
}
