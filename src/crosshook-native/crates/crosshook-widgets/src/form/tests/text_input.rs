use gpui::{
    div, AppContext as _, Context, Entity, EntityInputHandler as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext,
    Window,
};
use gpui_component::input::InputState;

use gpui_component::input::Escape;

use super::{compose, focused, keys, open, type_text};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{TextInput, TextInputState};

struct View {
    focus: FocusLayer,
    input: Entity<TextInputState>,
    value: String,
    changes: usize,
    blurs: usize,
    submits: usize,
    /// Escapes that reached the field's surroundings (a dialog would close).
    escapes: usize,
    /// Draws the field only while set (a section switch).
    shown: bool,
    disabled: bool,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let (a, b, c) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let field = self.shown.then(|| {
            TextInput::new("name", &self.input, self.value.clone())
                .label("Game Name")
                .disabled(self.disabled)
                .on_change(move |value, _, cx| {
                    a.update(cx, |v, cx| {
                        v.value = value;
                        v.changes += 1;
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
        let root = div()
            .size_full()
            .on_action(cx.listener(|v, _: &Escape, _, _| v.escapes += 1))
            .children(field)
            .child(next);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn field(cx: &mut TestAppContext) -> (Entity<View>, &mut VisualTestContext) {
    let (view, cx) = open(cx, |window, cx| View {
        focus: FocusLayer::new("t", cx),
        input: cx.new(|cx| TextInputState::new(window, cx)),
        value: "Alpha".to_owned(),
        changes: 0,
        blurs: 0,
        submits: 0,
        escapes: 0,
        shown: true,
        disabled: false,
    });
    // gpui reports focus and blur only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

/// The recorded text entries: name, value and whether each is disabled.
fn entries(cx: &mut VisualTestContext) -> Vec<(Option<String>, Option<String>, bool)> {
    fn collect(
        node: crate::gpui_test_node::Node<'_>,
        entries: &mut Vec<(Option<String>, Option<String>, bool)>,
    ) {
        if matches!(
            node.role(),
            gpui::accesskit::Role::TextInput | gpui::accesskit::Role::PasswordInput
        ) {
            entries.push((node.label(), node.value(), node.is_disabled()));
        }
        for child in node.children() {
            collect(child, entries);
        }
    }
    let (update, _) = cx.update(|_, cx| crate::a11y::snapshot::tree(cx));
    let tree = accesskit_consumer::Tree::new(update, true);
    let mut entries = Vec::new();
    collect(tree.state().root(), &mut entries);
    entries
}

#[gpui::test]
fn a_form_field_exposes_one_named_entry_with_its_value(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::a11y::snapshot::Recorder::default()));
    let (_, cx) = field(cx);
    assert_eq!(
        entries(cx),
        [(
            Some("Game Name".to_owned()),
            Some("Alpha".to_owned()),
            false
        )]
    );
}

/// YAN-3235: GPUI Kit's input never marks its node disabled, so a disabled
/// field must expose a node that is (AT-SPI then drops `enabled`).
#[gpui::test]
fn a_disabled_field_exposes_one_disabled_entry_with_its_value(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::a11y::snapshot::Recorder::default()));
    let (view, cx) = field(cx);
    view.update(cx, |v, cx| {
        v.disabled = true;
        cx.notify();
    });
    cx.update(|_, cx| crate::a11y::snapshot::clear(cx));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(
        entries(cx),
        [(Some("Game Name".to_owned()), Some("Alpha".to_owned()), true)]
    );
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

/// The Kit input behind the view's field.
fn kit_input(view: &Entity<View>, cx: &mut VisualTestContext) -> Entity<InputState> {
    view.read_with(cx, |v, cx| v.input.read(cx).input.clone())
}

#[gpui::test]
fn enter_during_composition_commits_the_preedit_and_does_not_submit(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    keys(cx, "tab end");
    compose(&kit_input(&view, cx), cx, "にほん");
    keys(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.submits), 0);
    assert_eq!(view.read_with(cx, |v, _| v.value.clone()), "Alphaにほん");
    // The composition is committed: the next Enter submits.
    keys(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.submits), 1);
}

#[gpui::test]
fn escape_during_composition_cancels_the_preedit_and_stays_in_the_field(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    keys(cx, "tab end");
    let changes_before = view.read_with(cx, |v, _| v.changes);
    compose(&kit_input(&view, cx), cx, "にほ");
    keys(cx, "escape");
    assert_eq!(view.read_with(cx, |v, _| v.escapes), 0);
    // Cancelling reports nothing: the preedit never reached the form.
    assert_eq!(view.read_with(cx, |v, _| v.changes), changes_before);
    assert_eq!(view.read_with(cx, |v, _| v.value.clone()), "Alpha");
    let shown = kit_input(&view, cx).read_with(cx, |input, _| input.value().to_string());
    assert_eq!(shown, "Alpha");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("name"));
    // With nothing composing, Escape reaches the surroundings again.
    keys(cx, "escape");
    assert_eq!(view.read_with(cx, |v, _| v.escapes), 1);
}

#[gpui::test]
fn the_preedit_is_not_reported_until_it_is_committed(cx: &mut TestAppContext) {
    let (view, cx) = field(cx);
    keys(cx, "tab end");
    compose(&kit_input(&view, cx), cx, "か");
    assert_eq!(view.read_with(cx, |v, _| v.value.clone()), "Alpha");
    kit_input(&view, cx).update_in(cx, |input, window, cx| {
        input.replace_text_in_range(None, "漢", window, cx);
    });
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.value.clone()), "Alpha漢");
}
