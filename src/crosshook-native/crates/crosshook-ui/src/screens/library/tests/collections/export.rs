//! The view modal's Export Preset through the portal adapter fake: the save chooser's
//! request, the write with the chooser's replace permission, cancel writing nothing, and a
//! failure shown in the modal.

use std::rc::Rc;

use crosshook_view_model::file_dialog::SaveMode;

use super::chooser::ScriptedChooser;
use super::view::tab_to;
use super::*;
use crate::platform::dialogs::DialogKind;

fn open_rpg(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, "nav.collection.rpg");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn export(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    tab_to(view, cx, "export");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn export_saves_through_the_portal_with_its_replace_permission(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    let chooser = Rc::new(ScriptedChooser::picking(
        "/home/user/rpg.crosshook-collection.toml",
    ));
    store.0.borrow_mut().dialogs = Some(chooser.clone());
    open_rpg(&view, cx);
    export(&view, cx);

    let requests = chooser.requests.borrow();
    assert_eq!(requests.len(), 1);
    assert!(
        matches!(
            &requests[0].kind,
            DialogKind::SaveFile { suggested_name: Some(name) }
                if name == "collection.crosshook-collection.toml"
        ),
        "{:?}",
        requests[0].kind
    );
    assert_eq!(
        store.0.borrow().exports,
        [(
            "rpg".to_owned(),
            "/home/user/rpg.crosshook-collection.toml".into(),
            SaveMode::Replace
        )]
    );
    assert_eq!(depth(&view, cx), 1, "the view stays open");
    assert!(!view.read_with(cx, |shell, _| shell.collection_view_busy_for_test()));
}

#[gpui::test]
fn a_cancelled_chooser_writes_nothing(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::cancelling()));
    open_rpg(&view, cx);
    export(&view, cx);
    assert!(store.0.borrow().exports.is_empty());
    assert!(
        !view.read_with(cx, |shell, _| shell.collection_view_busy_for_test()),
        "cancel unlocks the modal"
    );
}

#[gpui::test]
fn a_failed_export_is_shown_in_the_modal(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().dialogs = Some(Rc::new(ScriptedChooser::picking("/home/user/x.toml")));
    store.0.borrow_mut().fail_export = true;
    open_rpg(&view, cx);
    export(&view, cx);
    assert!(
        cx.debug_bounds("collections.view.error").is_some(),
        "the error is drawn"
    );
    assert_eq!(depth(&view, cx), 1);
}

#[gpui::test]
fn without_a_chooser_there_is_no_export_button(cx: &mut TestAppContext) {
    let (view, cx, _store) = open_with_collections(cx);
    open_rpg(&view, cx);
    let found = view.update_in(cx, |shell, window, cx| {
        let edit = shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().replace(".edit", ".export"))
            .unwrap_or_default();
        shell.focus_control(&crosshook_widgets::focus::FocusId::new(edit), window, cx)
    });
    assert!(!found);
}
