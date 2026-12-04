use crosshook_view_model::Secret;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::{focused, keys, open, type_text};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{SecretInput, SecretInputState};

const TYPED: &str = "sgdb-0123456789abcdef";

struct View {
    focus: FocusLayer,
    key: Entity<SecretInputState>,
    value: Secret,
    /// What `on_change` read from the field's state on its last call.
    revealed_on_change: Option<bool>,
}

impl View {
    fn field(&self, cx: &mut Context<Self>) -> SecretInput {
        let (view, key) = (cx.weak_entity(), self.key.clone());
        SecretInput::new("sgdb", &self.key, &self.value)
            .label("SteamGridDB API key")
            .placeholder("Paste your key")
            .on_change(move |value, _, cx| {
                // Reading the field's own state from the callback must not panic.
                let revealed = key.read(cx).revealed();
                view.update(cx, |v, cx| {
                    v.value = value;
                    v.revealed_on_change = Some(revealed);
                    cx.notify();
                })
                .ok();
            })
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let field = self.field(cx).build(&mut self.focus, window, cx);
        let next = Focusable::new(
            "next",
            Zone::Content,
            A11y::new(Role::Button, "Next"),
            "Next",
        )
        .build(&mut self.focus, window, cx);
        let root = div().size_full().child(field).child(next);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn secret_field(cx: &mut TestAppContext) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, |window, cx| View {
        focus: FocusLayer::new("t", cx),
        key: cx.new(|cx| SecretInputState::new(window, cx)),
        value: Secret::default(),
        revealed_on_change: None,
    })
}

fn masked(view: &Entity<View>, cx: &mut VisualTestContext) -> bool {
    !view.read_with(cx, |v, cx| v.key.read(cx).revealed())
}

fn focus_of(view: &Entity<View>, cx: &mut VisualTestContext) -> Option<String> {
    focused(view, cx, |v| &v.focus)
}

#[gpui::test]
fn typing_reports_the_secret_and_stays_masked(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    keys(cx, "tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("sgdb"));
    type_text(cx, TYPED);
    assert_eq!(
        view.read_with(cx, |v, _| v.value.clone()),
        Secret::new(TYPED)
    );
    assert!(masked(&view, cx));
    assert_eq!(view.read_with(cx, |v, _| v.revealed_on_change), Some(false));
}

#[gpui::test]
fn the_toggle_reveals_and_masks_and_keeps_focus(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    assert!(masked(&view, cx));
    keys(cx, "tab tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("sgdb.reveal"));
    keys(cx, "enter");
    assert!(!masked(&view, cx));
    assert_eq!(focus_of(&view, cx).as_deref(), Some("sgdb.reveal"));
    keys(cx, "space");
    assert!(masked(&view, cx));
}

#[gpui::test]
fn an_external_value_fills_the_input(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    view.update(cx, |v, cx| {
        v.value = Secret::new("abc");
        cx.notify();
    });
    cx.run_until_parked();
    keys(cx, "tab");
    type_text(cx, "d");
    assert_eq!(
        view.read_with(cx, |v, _| v.value.clone()),
        Secret::new("abcd")
    );
}

#[gpui::test]
fn debug_output_never_shows_the_value(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    keys(cx, "tab");
    type_text(cx, TYPED);
    keys(cx, "tab enter");
    let shown = view.update(cx, |v, cx| {
        let builder = v.field(cx);
        let state = v.key.read(cx);
        format!(
            "{state:?} {state:#?} {builder:?} {builder:#?} {:?}",
            v.value
        )
    });
    assert!(!shown.contains("sgdb-"), "{shown}");
    assert!(!shown.contains("0123456789abcdef"), "{shown}");
    assert!(shown.contains("<redacted>"), "{shown}");
}

#[gpui::test]
fn leaving_the_field_and_its_toggle_masks_the_value_again(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    keys(cx, "tab tab enter");
    assert!(!masked(&view, cx));
    // Back to the input: still revealed.
    keys(cx, "shift-tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("sgdb"));
    assert!(!masked(&view, cx));
    keys(cx, "tab tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("next"));
    assert!(masked(&view, cx));
}

#[gpui::test]
fn an_outside_reset_replaces_the_focused_text(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    keys(cx, "tab");
    type_text(cx, "old");
    view.update(cx, |v, _| v.value = Secret::from("new"));
    super::redraw(&view, cx);
    type_text(cx, "X");
    assert_eq!(
        view.read_with(cx, |v, _| v.value.expose().to_owned()),
        "newX"
    );
}

fn clipboard_text(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

#[gpui::test]
fn copy_and_cut_are_blocked_while_masked(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
    keys(cx, "tab");
    type_text(cx, TYPED);
    keys(cx, "ctrl-a ctrl-c");
    assert_eq!(clipboard_text(cx).as_deref(), Some("before"));
    keys(cx, "ctrl-a ctrl-x");
    assert_eq!(clipboard_text(cx).as_deref(), Some("before"));
    assert_eq!(
        view.read_with(cx, |v, _| v.value.clone()),
        Secret::new(TYPED),
        "a blocked cut must not delete the value"
    );

    // Revealed on the user's request, copy works.
    keys(cx, "tab enter shift-tab");
    assert!(!masked(&view, cx));
    keys(cx, "ctrl-a ctrl-c");
    assert_eq!(clipboard_text(cx).as_deref(), Some(TYPED));
}

#[gpui::test]
fn clear_empties_and_masks_the_field(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    keys(cx, "tab");
    type_text(cx, TYPED);
    keys(cx, "tab enter");
    assert!(!masked(&view, cx));
    // A screen discarding the secret drops its form value and clears the field's state.
    view.update_in(cx, |v, window, cx| {
        v.value = Secret::default();
        v.key.update(cx, |key, cx| key.clear(window, cx));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(masked(&view, cx));
    let input = view.read_with(cx, |v, cx| {
        v.key.read(cx).input.read(cx).value().to_string()
    });
    assert!(input.is_empty());
    let shown = view.read_with(cx, |v, cx| format!("{:?}", v.key.read(cx)));
    assert!(
        shown.contains("<redacted>") && !shown.contains("sgdb-"),
        "{shown}"
    );
}

#[gpui::test]
fn the_accessibility_tree_never_carries_the_value(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::a11y::snapshot::Recorder::default()));
    let (_view, cx) = secret_field(cx);
    keys(cx, "tab");
    type_text(cx, TYPED);
    keys(cx, "tab enter");
    let tree = cx.update(|_, cx| format!("{:?}", crate::a11y::snapshot::tree(cx).0));
    assert!(tree.contains("SteamGridDB API key"), "{tree}");
    assert!(!tree.contains("0123456789abcdef"), "{tree}");
}

#[gpui::test]
fn a_composition_is_reported_only_once_committed(cx: &mut TestAppContext) {
    let (view, cx) = secret_field(cx);
    keys(cx, "tab");
    let input = view.read_with(cx, |v, cx| v.key.read(cx).input.clone());
    super::compose(&input, cx, "ㅎㅏ");
    // The preedit never reaches `on_change`, so nothing downstream (a save, a log) sees it.
    assert_eq!(
        view.read_with(cx, |v, _| v.value.clone()),
        Secret::default()
    );
    keys(cx, "enter");
    assert_eq!(
        view.read_with(cx, |v, _| v.value.clone()),
        Secret::new("ㅎㅏ")
    );
    assert!(masked(&view, cx));
}
