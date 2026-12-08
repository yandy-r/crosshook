//! YAN-2823: a text field's accessible description (Classic's `aria-describedby`) is spoken
//! through the installed announcer when the field takes focus. GPUI Kit's input node takes no
//! description, so none is recorded on it.

use crosshook_view_model::Secret;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::{focused, keys, open};
use crate::a11y::snapshot::{self, Recorder};
use crate::a11y::{install_expanded_announcer, Announcer};
use crate::focus::FocusLayer;
use crate::form::{
    KeyValueRow, KeyValueTable, KeyValueTableState, SecretInput, SecretInputState, TextInput,
    TextInputState,
};
use crate::overlay::Politeness;

const NAME_HELP: &str = "Shown in the library.";
const KEY_HELP: &str = "Find it in your SteamGridDB preferences.";
const VARS_HELP: &str =
    "Custom variables override built-in launch optimization variables when keys conflict.";

struct View {
    focus: FocusLayer,
    name: Entity<TextInputState>,
    key: Entity<SecretInputState>,
    vars: Entity<KeyValueTableState>,
    plain: Entity<TextInputState>,
    /// The announcer's live regions, drawn so the recorder sees them.
    regions: gpui::AnyView,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let name = TextInput::new("name", &self.name, "Alpha")
            .label("Name")
            .description(NAME_HELP)
            .build(&mut self.focus, window, cx);
        let key = SecretInput::new("key", &self.key, &Secret::default())
            .label("API key")
            .description(KEY_HELP)
            .build(&mut self.focus, window, cx);
        let vars = KeyValueTable::new("vars", &self.vars, &[KeyValueRow::new("DXVK_HUD", "1")])
            .key_label("Key")
            .value_label("Value")
            .description(VARS_HELP)
            .build(&mut self.focus, window, cx);
        let plain = TextInput::new("plain", &self.plain, "")
            .label("Notes")
            .build(&mut self.focus, window, cx);
        let root = div()
            .size_full()
            .child(name)
            .child(key)
            .child(vars)
            .child(plain)
            .child(self.regions.clone());
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn fields(cx: &mut TestAppContext) -> (Announcer, Entity<View>, &mut VisualTestContext) {
    let announcer = cx.update(|cx| {
        cx.set_global(Recorder::default());
        let announcer = Announcer::new(cx);
        install_expanded_announcer(&announcer, cx);
        announcer
    });
    let regions = announcer.view();
    let (view, cx) = open(cx, move |window, cx| View {
        focus: FocusLayer::new("t", cx),
        name: cx.new(|cx| TextInputState::new(window, cx)),
        key: cx.new(|cx| SecretInputState::new(window, cx)),
        vars: cx.new(|cx| KeyValueTableState::new(window, cx)),
        plain: cx.new(|cx| TextInputState::new(window, cx)),
        regions,
    });
    // gpui reports focus and blur only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (announcer, view, cx)
}

/// Tabs until `id` holds focus.
fn tab_to(view: &Entity<View>, cx: &mut VisualTestContext, id: &str) {
    for _ in 0..12 {
        if focused(view, cx, |v| &v.focus).as_deref() == Some(id) {
            return;
        }
        keys(cx, "tab");
    }
    panic!("{id} never took focus");
}

fn spoken(announcer: &Announcer, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        announcer
            .current(Politeness::Polite, cx)
            .map(|m| m.text.to_string())
    })
}

/// Lets the polite region show the next message.
fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(10));
    cx.run_until_parked();
}

#[gpui::test]
fn each_field_speaks_its_description_when_it_takes_focus(cx: &mut TestAppContext) {
    let (announcer, view, cx) = fields(cx);
    assert_eq!(spoken(&announcer, cx), None, "nothing before focus");
    for (id, help) in [
        ("name", NAME_HELP),
        ("key", KEY_HELP),
        ("vars.0.key", VARS_HELP),
    ] {
        tab_to(&view, cx, id);
        assert_eq!(spoken(&announcer, cx).as_deref(), Some(help), "{id}");
        settle(cx);
    }
    keys(cx, "tab");
    assert_eq!(
        focused(&view, cx, |v| &v.focus).as_deref(),
        Some("vars.0.value")
    );
    assert_eq!(
        spoken(&announcer, cx).as_deref(),
        Some(VARS_HELP),
        "the value cell shares the table's description"
    );
}

#[gpui::test]
fn a_field_without_a_description_speaks_nothing(cx: &mut TestAppContext) {
    let (announcer, view, cx) = fields(cx);
    tab_to(&view, cx, "vars.0.key");
    settle(cx);
    tab_to(&view, cx, "plain");
    settle(cx);
    assert_eq!(spoken(&announcer, cx), None, "the last message expired");
}

/// The Kit node keeps its name and gets no recorded description (Kit cannot carry one), and the
/// description reaches the tree as the polite region's message; the audit stays clean.
#[gpui::test]
fn the_description_reaches_the_tree_through_the_polite_region(cx: &mut TestAppContext) {
    let (_announcer, view, cx) = fields(cx);
    tab_to(&view, cx, "name");
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    crate::a11y::audit::audit(&update, &keys, None).assert_clean();
    let tree = accesskit_consumer::Tree::new(update, true);
    let mut nodes = Vec::new();
    fn walk(
        node: crate::gpui_test_node::Node<'_>,
        out: &mut Vec<(String, Option<String>, Vec<String>)>,
    ) {
        let children = node
            .children()
            .filter_map(|child| child.label().or_else(|| child.value()))
            .collect();
        out.push((
            node.label().unwrap_or_default(),
            node.description(),
            children,
        ));
        for child in node.children() {
            walk(child, out);
        }
    }
    walk(tree.state().root(), &mut nodes);
    let kit: Vec<_> = nodes.iter().filter(|(label, ..)| label == "Name").collect();
    assert!(!kit.is_empty(), "{nodes:?}");
    assert!(kit.iter().all(|(_, description, _)| description.is_none()));
    assert!(
        nodes
            .iter()
            .any(|(_, _, children)| children.iter().any(|child| child == NAME_HELP)),
        "the polite region shows the description: {nodes:?}"
    );
}
