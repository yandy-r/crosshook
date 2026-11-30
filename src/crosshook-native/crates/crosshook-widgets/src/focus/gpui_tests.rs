//! `#[gpui::test]` tests: a small view on a headless `TestAppContext`, driven by real keystrokes
//! through the real keymap (Tab, arrows, F6, Home/End, Enter, Space).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, px, size, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window, WindowBounds, WindowHandle, WindowOptions,
};

use super::{bind_keys, A11y, FocusId, FocusLayer, Focusable, Role, Zone};

struct Shell {
    focus: FocusLayer,
    activated: Rc<Cell<u32>>,
    save_disabled: bool,
}

fn cell(label: &'static str) -> impl IntoElement {
    div().w(px(100.)).h(px(40.)).child(label)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let activated = self.activated.clone();
        let nav = |id: &'static str, focus: &mut FocusLayer, cx: &mut gpui::App| {
            Focusable::new(id, Zone::Sidebar, A11y::new(Role::Link, id), cell(id)).build(focus, cx)
        };
        let sidebar = div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(nav("nav.library", &mut self.focus, cx))
            .child(nav("nav.settings", &mut self.focus, cx));
        let launch = Focusable::new(
            "card.launch",
            Zone::Content,
            A11y::new(Role::Button, "Launch"),
            cell("Launch"),
        )
        .on_activate(move |_, _| activated.set(activated.get() + 1))
        .build(&mut self.focus, cx);
        let search = Focusable::new(
            "card.search",
            Zone::Content,
            A11y::new(Role::TextInput, "Search"),
            cell("Search"),
        )
        .on_activate({
            let activated = self.activated.clone();
            move |_, _| activated.set(activated.get() + 100)
        })
        .build(&mut self.focus, cx);
        let save = Focusable::new(
            "card.save",
            Zone::Content,
            A11y::new(Role::Button, "Save"),
            cell("Save"),
        )
        .disabled(self.save_disabled)
        .build(&mut self.focus, cx);
        let content = div()
            .flex()
            .gap(px(20.))
            .child(launch)
            .child(search)
            .child(save);
        let root = div()
            .size_full()
            .flex()
            .gap(px(100.))
            .child(sidebar)
            .child(content);
        FocusLayer::install(root, |shell: &mut Shell| &mut shell.focus, cx)
    }
}

fn open(
    cx: &mut TestAppContext,
    save_disabled: bool,
) -> (WindowHandle<Shell>, Entity<Shell>, Rc<Cell<u32>>) {
    let activated = Rc::new(Cell::new(0));
    let counter = activated.clone();
    let window = cx.update(|cx| {
        bind_keys(cx);
        let bounds = gpui::Bounds {
            origin: gpui::Point::default(),
            size: size(px(1280.), px(800.)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| Shell {
                    focus: FocusLayer::new("library"),
                    activated: counter,
                    save_disabled,
                })
            },
        )
        .expect("open window")
    });
    cx.run_until_parked();
    let view = window.root(cx).expect("root view");
    // Something must hold gpui focus inside the root for its key context to receive keys.
    window
        .update(cx, |shell, window, cx| {
            shell.focus.navigate(super::Nav::Next, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    (window, view, activated)
}

fn keys(window: WindowHandle<Shell>, cx: &mut TestAppContext, keys: &str) {
    cx.simulate_keystrokes(window.into(), keys);
    cx.run_until_parked();
}

fn focused(view: &Entity<Shell>, cx: &mut TestAppContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

#[gpui::test]
fn keyboard_only_traversal_spatial_moves_and_zone_cycling(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, false);
    assert_eq!(focused(&view, cx).as_deref(), Some("nav.library"));
    keys(window, cx, "tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("nav.settings"),
        "Tab follows registration order"
    );
    keys(window, cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("nav.library"));
    keys(window, cx, "right");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.launch"),
        "Right hands off to the content zone"
    );
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    keys(window, cx, "end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.save"));
    keys(window, cx, "home");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    keys(window, cx, "f6");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("nav.library"),
        "F6 wraps past the empty inspector"
    );
    keys(window, cx, "shift-f6");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.launch"),
        "content remembers its last item"
    );
    let gpui_focus = window
        .update(cx, |shell, window, cx| {
            let handle = shell.focus.handle(&FocusId::from("card.launch"), cx);
            handle.is_focused(window)
        })
        .unwrap();
    assert!(gpui_focus, "the model's focus is the gpui focus");
}

#[gpui::test]
fn enter_and_space_activate_buttons_but_not_text_fields(cx: &mut TestAppContext) {
    let (window, view, activated) = open(cx, false);
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    keys(window, cx, "enter");
    keys(window, cx, "space");
    assert_eq!(activated.get(), 2, "Enter and Space activate a button");
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    keys(window, cx, "space");
    keys(window, cx, "enter");
    assert_eq!(
        activated.get(),
        2,
        "a text field keeps Enter and Space for itself"
    );
}

#[gpui::test]
fn disabled_controls_are_skipped(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, true);
    keys(window, cx, "right right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    keys(window, cx, "right");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.launch"),
        "wraps past the disabled Save"
    );
    keys(window, cx, "end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
}
