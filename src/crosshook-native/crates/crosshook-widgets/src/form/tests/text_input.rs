use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::{focused, keys, open, type_text};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{TextInput, TextInputState};

struct View {
    focus: FocusLayer,
    input: Entity<TextInputState>,
    value: String,
    blurs: usize,
    submits: usize,
    /// Draws the field only while set (a section switch).
    shown: bool,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let (a, b, c) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let field = self.shown.then(|| {
            TextInput::new("name", &self.input, self.value.clone())
                .label("Game Name")
                .on_change(move |value, _, cx| {
                    a.update(cx, |v, cx| {
                        v.value = value;
                        cx.notify();
                    })
                    .ok();
                })
                .on_blur(move |_, cx| {
                    b.update(cx, |v, _| v.blurs += 1).ok();
                })
                .on_submit(move |_, cx| {
                    c.update(cx, |v, _| v.submits += 1).ok();
                })
                .build(&mut self.focus, window, cx)
        });
        let next = Focusable::new(
            "next",
            Zone::Content,
            A11y::new(Role::Button, "Next"),
            "Next",
        )
        .build(&mut self.focus, window, cx);
        let root = div().size_full().children(field).child(next);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn field(cx: &mut TestAppContext) -> (Entity<View>, &mut VisualTestContext) {
    let (view, cx) = open(cx, |window, cx| View {
        focus: FocusLayer::new("t", cx),
        input: cx.new(|cx| TextInputState::new(window, cx)),
        value: "Alpha".to_owned(),
        blurs: 0,
        submits: 0,
        shown: true,
    });
    // gpui reports focus and blur only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn typing_reports_the_text_and_enter_submits(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("name"));
    keys(cx, "end");
    type_text(cx, " 2");
    assert_eq!(view.read_with(cx, |v, _| v.value.clone()), "Alpha 2");
    keys(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.submits), 1);
}

#[gpui::test]
fn blur_fires_once_when_focus_leaves(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    keys(cx, "tab");
    keys(cx, "tab");
    // gpui reports focus changes to blur listeners when the window draws.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("next"));
    assert_eq!(view.read_with(cx, |v, _| v.blurs), 1);
    keys(cx, "tab");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.blurs), 1);
}

#[gpui::test]
fn blur_is_reported_when_the_field_stops_being_drawn(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    keys(cx, "tab");
    view.update(cx, |v, cx| {
        v.shown = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.blurs), 1);
}

#[gpui::test]
fn an_outside_change_replaces_the_text(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    view.update(cx, |v, cx| {
        v.value = "Reloaded".to_owned();
        cx.notify();
    });
    cx.run_until_parked();
    let shown = view.read_with(cx, |v, cx| {
        v.input.read(cx).input.read(cx).value().to_string()
    });
    assert_eq!(shown, "Reloaded");
}
