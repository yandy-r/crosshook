use crosshook_view_model::{Form, FormModel, ServiceError, ServiceErrorKind};
use gpui::{
    div, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window,
};

use super::{drawn, open, redraw};
use crate::form::{AutosaveChip, AutosaveStatus};
use crate::theme::styles::Tone;

#[derive(Clone, Debug, PartialEq)]
struct Notes(String);

impl FormModel for Notes {
    type Field = ();
    const FIELDS: &'static [()] = &[()];
    fn field_id(_: ()) -> &'static str {
        "notes"
    }
    fn field_changed(&self, other: &Self, _: ()) -> bool {
        self != other
    }
}

#[test]
fn status_follows_the_submit_cycle() {
    let mut form = Form::new(Notes(String::new()));
    assert_eq!(AutosaveStatus::of(&form), AutosaveStatus::Idle);
    form.edit((), |n| n.0.push('x'));
    let (id, _) = form.begin_submit().expect("valid");
    assert_eq!(AutosaveStatus::of(&form), AutosaveStatus::Saving);
    form.finish_submit(id, Ok(()));
    assert_eq!(AutosaveStatus::of(&form), AutosaveStatus::Saved);
    form.edit((), |n| n.0.push('y'));
    let (id, _) = form.begin_submit().expect("valid");
    form.finish_submit(
        id,
        Err(&ServiceError::new(ServiceErrorKind::Io, "disk full")),
    );
    assert_eq!(
        AutosaveStatus::of(&form),
        AutosaveStatus::Error(Some("disk full".into()))
    );
    assert_eq!(
        AutosaveStatus::of(&form).label(),
        Some(("Not saved".into(), Tone::Danger))
    );
}

#[test]
fn edits_during_a_save_leave_the_chip_idle_after_it_succeeds() {
    let mut form = Form::new(Notes(String::new()));
    form.edit((), |n| n.0.push('x'));
    let (id, _) = form.begin_submit().expect("valid");
    form.edit((), |n| n.0.push('y'));
    form.finish_submit(id, Ok(()));
    assert!(form.is_form_dirty());
    assert_eq!(AutosaveStatus::of(&form), AutosaveStatus::Idle);
}

struct View(AutosaveStatus);

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(AutosaveChip::new("launch", self.0.clone()))
    }
}

#[gpui::test]
fn the_chip_draws_only_with_something_to_report(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, |_, _| View(AutosaveStatus::Idle));
    assert!(!drawn(cx, "autosave:launch"));
    for status in [
        AutosaveStatus::Saving,
        AutosaveStatus::Saved,
        AutosaveStatus::Error(None),
    ] {
        view.update(cx, |v, _| v.0 = status);
        redraw(&view, cx);
        assert!(drawn(cx, "autosave:launch"));
    }
}
