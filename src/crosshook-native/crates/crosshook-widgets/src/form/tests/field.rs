use gpui::{
    div, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window,
};

use super::{drawn, open, redraw};
use crate::form::{Field, FieldStatus};

struct View {
    status: FieldStatus,
    required: bool,
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            Field::new("name", "Profile name")
                .required(self.required)
                .help("Shown in the library")
                .status(self.status.clone())
                .child(div().h_8().child("control")),
        )
    }
}

#[gpui::test]
fn help_shows_until_an_error_replaces_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, |_, _| View {
        status: FieldStatus::default(),
        required: true,
    });
    assert!(drawn(cx, "field-label:name"));
    assert!(drawn(cx, "field-required:name"));
    assert!(drawn(cx, "field-help:name"));
    assert!(!drawn(cx, "field-error:name"));

    view.update(cx, |v, _| {
        v.status.error = Some("Name is required".into());
        v.required = false;
    });
    redraw(&view, cx);
    assert!(drawn(cx, "field-error:name"));
    assert!(!drawn(cx, "field-help:name"));
    assert!(!drawn(cx, "field-required:name"));
}
