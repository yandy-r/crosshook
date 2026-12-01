//! Simulator tests for [`MultilineField`]: a headless `TestAppContext` window driven by real
//! keystrokes through the real keymap (GPUI Kit's input keys, the focus layer and
//! [`super::bind_keys`]).

use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{MultilineField, MultilineState};
use crate::a11y::snapshot::Recorder;
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::FieldStatus;
use crate::theme::Theme;

mod display;
mod editing;
mod snapshot;

/// How the test view builds its field.
#[derive(Clone, Default)]
pub(super) struct Setup {
    pub max_length: Option<usize>,
    pub allow_tab: bool,
    pub disabled: bool,
    pub error: Option<&'static str>,
}

/// A "before" button, the field under test and an "after" button.
pub(super) struct View {
    pub focus: FocusLayer,
    pub state: Entity<MultilineState>,
    pub value: String,
    pub changes: usize,
    pub setup: Setup,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let before = button("before", &mut self.focus, window, cx);
        let me = cx.weak_entity();
        let setup = self.setup.clone();
        let field = MultilineField::new("notes", &self.state, self.value.clone())
            .label("Launch notes")
            .help("Shown on the launch page")
            .placeholder("Anything to remember")
            .required(true)
            .max_length(setup.max_length)
            .allow_tab(setup.allow_tab)
            .disabled(setup.disabled)
            .status(FieldStatus {
                error: setup.error.map(Into::into),
                dirty: false,
            })
            .on_change(move |value, _, cx| {
                me.update(cx, |v, cx| {
                    v.value = value;
                    v.changes += 1;
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let after = button("after", &mut self.focus, window, cx);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .child(before)
            .child(field)
            .child(after);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

/// A focusable button with id and label `id`.
fn button(
    id: &'static str,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    Focusable::new(id, Zone::Content, A11y::new(Role::Button, id), id)
        .on_activate(|_, _| {})
        .build(focus, window, cx)
}

/// Installs GPUI Kit, the theme, the accessibility recorder and every key binding the app does.
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Recorder::default());
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crate::focus::bind_keys(cx);
        super::bind_keys(cx);
    });
}

/// Opens the test view with `value` and `setup`, active and drawn twice (the first frame
/// registers the focusables).
pub(super) fn open<'a>(
    cx: &'a mut TestAppContext,
    value: &str,
    setup: Setup,
) -> (Entity<View>, &'a mut VisualTestContext) {
    init(cx);
    let value = value.to_owned();
    let (view, cx) = cx.add_window_view(|window, cx| View {
        focus: FocusLayer::new("t", cx),
        state: cx.new(|cx| MultilineState::new(window, cx)),
        value,
        changes: 0,
        setup,
    });
    // gpui reports focus and blur only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (view, cx)
}

/// Sends `keys` (space-separated keystrokes) and settles.
pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// Types `text` into whatever has focus, as a keyboard layout or IME commit would, and settles.
pub(super) fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// The focus layer's focused id.
pub(super) fn focused(view: &Entity<View>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |v, _| {
        v.focus.zones().focused().map(|id| id.as_str().to_owned())
    })
}

/// The value the screen last received.
pub(super) fn value(view: &Entity<View>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, _| v.value.clone())
}

/// The text the textarea shows.
pub(super) fn shown(view: &Entity<View>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, cx| v.state.read(cx).value(cx))
}

/// Whether the last frame drew an element with debug selector `selector`.
pub(super) fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}
