use gpui::{
    div, prelude::FluentBuilder as _, Context, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window,
};

use super::{drawn, open, redraw};
use crate::form::{Field, FieldStatus};

struct View {
    status: FieldStatus,
    required: bool,
    help: Option<&'static str>,
    hint: Option<&'static str>,
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            Field::new("name", "Profile name")
                .required(self.required)
                .when_some(self.help, Field::help)
                .when_some(self.hint, Field::hint)
                .status(self.status.clone())
                .child(div().h_8().child("control")),
        )
    }
}

fn view(required: bool, help: Option<&'static str>, hint: Option<&'static str>) -> View {
    View {
        status: FieldStatus::default(),
        required,
        help,
        hint,
    }
}

/// Whether a line's top is at or below another's bottom.
fn below(cx: &mut gpui::VisualTestContext, line: &'static str, other: &'static str) -> bool {
    let line = cx.debug_bounds(line).expect(line);
    let other = cx.debug_bounds(other).expect(other);
    line.origin.y >= other.origin.y + other.size.height
}

#[gpui::test]
fn help_shows_until_an_error_replaces_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, |_, _| view(true, Some("Shown in the library"), None));
    assert!(drawn(cx, "field-label:name"));
    assert!(drawn(cx, "field-required:name"));
    assert!(drawn(cx, "field-help:name"));
    assert!(!drawn(cx, "field-hint:name"));
    assert!(!drawn(cx, "field-error:name"));

    view.update(cx, |v, _| {
        v.status.error = Some("Name is required".into());
        v.required = false;
    });
    redraw(&view, cx);
    assert!(drawn(cx, "field-error:name"));
    assert!(!drawn(cx, "field-help:name"));
    assert!(!drawn(cx, "field-hint:name"));
    assert!(!drawn(cx, "field-required:name"));
}

#[gpui::test]
fn help_and_hint_show_together_and_an_error_replaces_only_the_help(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, |_, _| {
        view(false, Some("Shown in the library"), Some("umu title"))
    });
    assert!(drawn(cx, "field-help:name"));
    assert!(drawn(cx, "field-hint:name"));
    assert!(!drawn(cx, "field-error:name"));
    // The hint is a second line, under the help.
    assert!(below(cx, "field-hint:name", "field-help:name"));

    view.update(cx, |v, _| {
        v.status.error = Some("Name is required".into());
    });
    redraw(&view, cx);
    assert!(drawn(cx, "field-error:name"));
    assert!(!drawn(cx, "field-help:name"));
    assert!(drawn(cx, "field-hint:name"), "the hint outlives the error");
    assert!(below(cx, "field-hint:name", "field-error:name"));
}

#[gpui::test]
fn a_hint_without_help_is_the_only_line_under_the_control(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, |_, _| view(false, None, Some("umu title")));
    assert!(!drawn(cx, "field-help:name"));
    assert!(!drawn(cx, "field-error:name"));
    assert!(drawn(cx, "field-hint:name"));
}
