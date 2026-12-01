//! The acceptance flows across every primitive, on the form gallery: focus traversal, validation
//! display after a failed submit (client and backend), tab switching, and the secret staying out
//! of `Debug` output end to end.

use crosshook_view_model::{ServiceError, SubmitState};
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{drawn, focused, keys, open, redraw, type_text};
use crate::form::gallery::{FormGallery, LaunchField, Method, Section};

/// Every primitive's first focus stop, in Tab order.
const TAB_ORDER: [&str; 8] = [
    "section.0",
    "method",
    "proton",
    "fps",
    "env.add",
    "api-key",
    "api-key.reveal",
    "save",
];

fn now(view: &Entity<FormGallery>, cx: &mut VisualTestContext) -> Option<String> {
    focused(view, cx, |v| &v.focus)
}

/// Tabs from the start until `id` has focus.
fn tab_to(view: &Entity<FormGallery>, cx: &mut VisualTestContext, id: &str) {
    for _ in 0..TAB_ORDER.len() {
        keys(cx, "tab");
        if now(view, cx).as_deref() == Some(id) {
            return;
        }
    }
    panic!("{id} is not in the Tab order");
}

#[gpui::test]
fn tab_and_shift_tab_reach_every_primitive_and_wrap(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, FormGallery::new);
    for id in TAB_ORDER {
        keys(cx, "tab");
        assert_eq!(now(&view, cx).as_deref(), Some(id));
    }
    keys(cx, "tab");
    assert_eq!(now(&view, cx).as_deref(), Some(TAB_ORDER[0]));
    for id in TAB_ORDER.iter().rev() {
        keys(cx, "shift-tab");
        assert_eq!(now(&view, cx).as_deref(), Some(*id));
    }
}

#[gpui::test]
fn arrows_move_spatially_between_closed_primitives(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, FormGallery::new);
    keys(cx, "tab");
    keys(cx, "down");
    assert_eq!(now(&view, cx).as_deref(), Some("method"));
    // A closed select leaves Up and Down to the focus layer.
    keys(cx, "down");
    assert_eq!(now(&view, cx).as_deref(), Some("proton"));
    keys(cx, "up up");
    assert!(now(&view, cx).is_some_and(|id| id.starts_with("section.")));
}

#[gpui::test]
fn the_section_tabs_switch_with_the_arrows(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, FormGallery::new);
    keys(cx, "tab right");
    assert_eq!(view.read_with(cx, |v, _| v.section), Section::Artwork);
    // "Advanced" is disabled, so Right wraps to the first tab.
    keys(cx, "right");
    assert_eq!(view.read_with(cx, |v, _| v.section), Section::Launch);
}

#[gpui::test]
fn a_failed_submit_shows_client_then_backend_errors(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, FormGallery::new);
    assert!(!drawn(cx, "field-error:method"));
    tab_to(&view, cx, "save");
    keys(cx, "enter");
    assert_eq!(
        view.read_with(cx, |v, _| v.form.submit_state()),
        SubmitState::Failed
    );
    assert!(drawn(cx, "field-error:method"));
    assert!(!drawn(cx, "field-help:fps") || !drawn(cx, "field-error:fps"));
    assert!(drawn(cx, "autosave:gallery"));

    // Pick a method with the keyboard: the error clears with the edit.
    tab_to(&view, cx, "method");
    keys(cx, "enter enter");
    assert_eq!(
        view.read_with(cx, |v, _| v.form.value().method),
        Some(Method::Steam)
    );
    assert!(!drawn(cx, "field-error:method"));

    // The backend rejects the FPS limit: its error shows under that field.
    tab_to(&view, cx, "save");
    keys(cx, "enter");
    let id = view
        .read_with(cx, |v, _| v.pending)
        .expect("a valid form submits");
    // A second Save while that submit is in flight starts nothing and keeps its id.
    keys(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.pending), Some(id));
    view.update(cx, |v, _| {
        let error = ServiceError::validation("fps_limit", "Must be 240 or lower");
        v.form.finish_submit(id, Err(&error));
    });
    redraw(&view, cx);
    assert_eq!(
        view.read_with(cx, |v, _| v
            .form
            .error(LaunchField::FpsLimit)
            .map(str::to_owned)),
        Some("Must be 240 or lower".to_owned())
    );
    assert!(drawn(cx, "field-error:fps"));
    assert!(!drawn(cx, "field-error:method"));
}

#[gpui::test]
fn a_typed_secret_never_reaches_debug_output(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, FormGallery::new);
    tab_to(&view, cx, "api-key");
    type_text(cx, "sgdb-0123456789abcdef");
    let (exposed, debug) = view.read_with(cx, |v, _| {
        (
            v.form.value().api_key.expose().to_owned(),
            format!("{:?} {:#?}", v.form, v.form.value()),
        )
    });
    assert_eq!(exposed, "sgdb-0123456789abcdef");
    assert!(!debug.contains("0123456789abcdef"), "{debug}");
    assert!(debug.contains("Secret(<redacted>)"));
}
