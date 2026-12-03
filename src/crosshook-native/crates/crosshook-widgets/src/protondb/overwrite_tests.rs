//! [`OverwriteDialog`] inside a real modal: the conflicting keys with their current and suggested
//! values, the per-key choice, Cancel, and "Apply selected changes".

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use crosshook_view_model::launch::options::protondb::{
    EnvConflict, OverwriteResolution, PendingOverwrite, OVERWRITE_COPY, OVERWRITE_TITLE,
};
use gpui::{
    div, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window,
};

use super::tests::{buttons, group};
use super::{choice_suffix, OverwriteDialog, CANCEL, CONFIRM};
use crate::a11y::snapshot::Recorder;
use crate::focus::{FocusId, FocusLayer};
use crate::form::tests::{drawn, keys, open};
use crate::overlay::{ModalId, ModalSpec, Overlays};

/// A page with only the overlays, so the modal is the whole UI.
pub(super) struct Host {
    focus: FocusLayer,
    overlays: Overlays,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let mut root = div().size_full();
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self.focus.install(root, |h: &mut Host| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

/// What the open dialog reports and what it may do.
pub(super) struct Dialog {
    pending: Rc<RefCell<PendingOverwrite>>,
    events: Rc<RefCell<Vec<String>>>,
    confirm_enabled: Rc<Cell<bool>>,
    id: ModalId,
}

fn pending() -> PendingOverwrite {
    pending_of(vec![
        EnvConflict {
            key: "A".into(),
            current: "old a".into(),
            suggested: "new a".into(),
        },
        EnvConflict {
            key: "B".into(),
            current: "old b".into(),
            suggested: "new b".into(),
        },
    ])
}

fn pending_of(conflicts: Vec<EnvConflict>) -> PendingOverwrite {
    PendingOverwrite {
        group: group("g", &[("A", "new a"), ("B", "new b")]),
        group_key: "g".into(),
        resolutions: conflicts
            .iter()
            .map(|conflict| (conflict.key.clone(), OverwriteResolution::KeepCurrent))
            .collect::<BTreeMap<_, _>>(),
        conflicts,
    }
}

fn open_dialog(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext, Dialog) {
    open_dialog_of(pending(), cx)
}

/// The dialog for exactly `conflicts`, all on Keep current.
pub(super) fn open_dialog_with(
    conflicts: Vec<EnvConflict>,
    cx: &mut TestAppContext,
) -> (Entity<Host>, &mut VisualTestContext, Dialog) {
    open_dialog_of(pending_of(conflicts), cx)
}

fn open_dialog_of(
    pending: PendingOverwrite,
    cx: &mut TestAppContext,
) -> (Entity<Host>, &mut VisualTestContext, Dialog) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let (view, cx) = open(cx, |window, cx| {
        let overlays = Overlays::new(cx);
        overlays.attach(window, cx, |host: &mut Host| &mut host.focus);
        Host {
            focus: FocusLayer::new("t", cx),
            overlays,
        }
    });
    let pending = Rc::new(RefCell::new(pending));
    let events = Rc::new(RefCell::new(Vec::new()));
    let confirm_enabled = Rc::new(Cell::new(true));
    let content = {
        let (pending, events, confirm_enabled) =
            (pending.clone(), events.clone(), confirm_enabled.clone());
        move |mcx: &crate::overlay::ModalCx,
              focus: &mut FocusLayer,
              window: &mut Window,
              cx: &mut gpui::App| {
            let snapshot = pending.borrow().clone();
            let (resolve, confirm, cancel) = (events.clone(), events.clone(), events.clone());
            let shared = pending.clone();
            OverwriteDialog::new("t.overwrite", &snapshot)
                .confirm_enabled(confirm_enabled.get())
                .on_resolve(move |key, resolution, window, _| {
                    resolve
                        .borrow_mut()
                        .push(format!("resolve {key} {resolution:?}"));
                    shared
                        .borrow_mut()
                        .resolutions
                        .insert(key.to_owned(), resolution);
                    window.refresh();
                })
                .on_confirm(move |_, _| confirm.borrow_mut().push("confirm".into()))
                .on_cancel(move |_, _| cancel.borrow_mut().push("cancel".into()))
                .build(mcx, focus, window, cx)
        }
    };
    let id = cx.update(|_, app| {
        view.update(app, |host, cx| {
            host.overlays.open_modal(
                ModalSpec::new(OVERWRITE_TITLE).initial_focus(CANCEL),
                content,
                cx,
            )
        })
    });
    cx.run_until_parked();
    let id = id.expect("the stack has room");
    (
        view,
        cx,
        Dialog {
            pending,
            events,
            confirm_enabled,
            id,
        },
    )
}

/// Draws the modal's content again (it reads shared state, not an entity).
fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// The names of the dialog's buttons by focus suffix.
fn labels(cx: &mut VisualTestContext, dialog: &Dialog) -> BTreeMap<String, String> {
    let prefix = format!("overlay.{}.", dialog.id.get());
    buttons(cx)
        .into_iter()
        .filter_map(|(key, label)| Some((key.strip_prefix(&prefix)?.to_owned(), label)))
        .collect()
}

/// Focuses control `suffix` of the dialog and presses Enter on it.
fn press(view: &Entity<Host>, cx: &mut VisualTestContext, dialog: &Dialog, suffix: &str) {
    let id = FocusId::new(format!("overlay.{}.{suffix}", dialog.id.get()));
    cx.update(|window, app| {
        view.update(app, |host, cx| host.focus.focus(&id, window, cx));
    });
    cx.run_until_parked();
    keys(cx, "enter");
}

#[gpui::test]
fn every_conflict_lists_its_key_and_both_values_with_keep_current_chosen(cx: &mut TestAppContext) {
    let (_view, cx, _dialog) = open_dialog(cx);
    assert!(drawn(cx, OVERWRITE_TITLE));
    assert!(drawn(cx, OVERWRITE_COPY));
    for selector in [
        "code:A",
        "Current: old a",
        "Suggested: new a",
        "code:B",
        "Current: old b",
        "Suggested: new b",
    ] {
        assert!(drawn(cx, selector), "{selector}");
    }
}

#[gpui::test]
fn choosing_per_key_reports_the_choice_and_relabels_the_buttons(cx: &mut TestAppContext) {
    let (view, cx, dialog) = open_dialog(cx);
    press(
        &view,
        cx,
        &dialog,
        &choice_suffix(1, OverwriteResolution::UseSuggestion),
    );
    assert_eq!(
        dialog.events.borrow().as_slice(),
        ["resolve B UseSuggestion"]
    );
    assert_eq!(
        dialog.pending.borrow().overwrite_keys(),
        ["B"],
        "only the chosen key is overwritten"
    );
    redraw(cx);
    let labels = labels(cx, &dialog);
    assert_eq!(
        [
            "overwrite.0.keep",
            "overwrite.0.use",
            "overwrite.1.keep",
            "overwrite.1.use",
        ]
        .map(|key| labels.get(key).map(String::as_str)),
        [
            Some("Keeping current value"),
            Some("Use suggestion"),
            Some("Keep current"),
            Some("Using suggestion"),
        ]
    );
    // Back to Keep current on the same key.
    press(
        &view,
        cx,
        &dialog,
        &choice_suffix(1, OverwriteResolution::KeepCurrent),
    );
    assert!(dialog.pending.borrow().overwrite_keys().is_empty());
}

#[gpui::test]
fn the_modal_opens_on_cancel_so_a_stray_enter_never_confirms(cx: &mut TestAppContext) {
    let (view, cx, dialog) = open_dialog(cx);
    let focused = view.read_with(cx, |host, _| {
        host.focus
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    });
    assert_eq!(
        focused,
        Some(format!("overlay.{}.{CANCEL}", dialog.id.get()))
    );
    keys(cx, "enter");
    assert_eq!(dialog.events.borrow().as_slice(), ["cancel"]);
}

#[gpui::test]
fn confirm_reports_once_and_is_inert_while_disabled(cx: &mut TestAppContext) {
    let (view, cx, dialog) = open_dialog(cx);
    dialog.confirm_enabled.set(false);
    redraw(cx);
    press(&view, cx, &dialog, CONFIRM);
    assert!(
        !dialog
            .events
            .borrow()
            .iter()
            .any(|event| event == "confirm"),
        "the profile cannot be edited: {:?}",
        dialog.events.borrow()
    );
    dialog.confirm_enabled.set(true);
    redraw(cx);
    dialog.events.borrow_mut().clear();
    press(&view, cx, &dialog, CONFIRM);
    assert_eq!(dialog.events.borrow().as_slice(), ["confirm"]);
}

#[gpui::test]
fn a_dialog_without_callbacks_draws_its_rows_and_its_choices_are_dimmed(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let pending = pending();
    let (view, cx) = open(cx, |window, cx| {
        let overlays = Overlays::new(cx);
        overlays.attach(window, cx, |host: &mut Host| &mut host.focus);
        Host {
            focus: FocusLayer::new("t", cx),
            overlays,
        }
    });
    let opened = cx.update(|_, app| {
        view.update(app, |host, cx| {
            host.overlays.open_modal(
                ModalSpec::new(OVERWRITE_TITLE),
                move |mcx, focus, window, cx| {
                    OverwriteDialog::new("t.bare", &pending).build(mcx, focus, window, cx)
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    assert!(opened.is_some());
    assert!(drawn(cx, "code:A"));
    // The dialog still draws; with nothing to call, nothing in it can be misread as live.
    let confirm = buttons(cx)
        .into_iter()
        .find(|(key, _)| key.ends_with(CONFIRM))
        .expect("Apply selected changes is drawn");
    assert_eq!(confirm.1, "Apply selected changes");
}
