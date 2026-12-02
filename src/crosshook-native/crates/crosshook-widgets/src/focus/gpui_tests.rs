//! `#[gpui::test]` tests: a small view on a headless `TestAppContext`, driven by real keystrokes
//! through the real keymap (Tab, arrows, F6, Home/End, Enter, Space).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, px, size, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window, WindowBounds, WindowHandle, WindowOptions,
};

use super::{bind_keys, A11y, FocusId, FocusLayer, Focusable, ModalZone, Role, Zone};

/// What the shell draws; tests flip these between frames.
#[derive(Default, Clone, Copy)]
struct Flags {
    save_disabled: bool,
    hide_launch: bool,
    dialog: bool,
    slider: bool,
    /// A page control (a content-zone one) drawn inside the dialog's modal scope.
    scoped: bool,
}

struct Shell {
    focus: FocusLayer,
    activated: Rc<Cell<u32>>,
    /// The slider's value, stepped by Left and Right while it is focused.
    volume: Rc<Cell<i32>>,
    /// A focusable widget the layer does not manage.
    foreign: gpui::FocusHandle,
    flags: Flags,
}

fn control(id: &'static str, zone: Zone, role: Role) -> Focusable {
    Focusable::new(
        id,
        zone,
        A11y::new(role, id),
        div().w(px(100.)).h(px(40.)).child(id),
    )
}

fn counting(f: Focusable, counter: &Rc<Cell<u32>>, step: u32) -> Focusable {
    let counter = counter.clone();
    f.on_activate(move |_, _| counter.set(counter.get() + step))
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let flags = self.flags;
        let focus = &mut self.focus;
        let mut sidebar = div().flex().flex_col().gap(px(20.));
        for id in ["nav.library", "nav.settings"] {
            sidebar =
                sidebar.child(control(id, Zone::Sidebar, Role::Link).build(focus, window, cx));
        }
        let mut content = div().flex().gap(px(20.));
        if !flags.hide_launch {
            let launch = counting(
                control("card.launch", Zone::Content, Role::Button),
                &self.activated,
                1,
            );
            content = content.child(launch.build(focus, window, cx));
        }
        let search = counting(
            control("card.search", Zone::Content, Role::TextInput),
            &self.activated,
            100,
        );
        let save = control("card.save", Zone::Content, Role::Button).disabled(flags.save_disabled);
        content = content
            .child(search.build(focus, window, cx))
            .child(save.build(focus, window, cx));
        if flags.slider {
            let volume = self.volume.clone();
            let slider = control("card.volume", Zone::Content, Role::Slider)
                .on_step(move |step, _, _| volume.set(volume.get() + step));
            content = content.child(slider.build(focus, window, cx));
        }
        let mut root = div()
            .size_full()
            .flex()
            .gap(px(100.))
            .child(sidebar)
            .child(content)
            .child(
                gpui::InteractiveElement::track_focus(div(), &self.foreign)
                    .w(px(50.))
                    .h(px(20.)),
            );
        if flags.dialog {
            let mut dialog = div()
                .absolute()
                .top(px(400.))
                .left(px(300.))
                .flex()
                .gap(px(20.));
            for id in ["dialog.ok", "dialog.cancel"] {
                dialog =
                    dialog.child(control(id, Zone::Overlay, Role::Button).build(focus, window, cx));
            }
            if flags.scoped {
                let field = focus.with_modal_scope(ModalZone::Overlay, 0, |focus| {
                    control("scoped.field", Zone::Content, Role::TextInput).build(focus, window, cx)
                });
                dialog = dialog.child(field);
            }
            root = root.child(dialog);
        }
        self.focus
            .install(root, |shell: &mut Shell| &mut shell.focus, cx)
    }
}

type Opened = (WindowHandle<Shell>, Entity<Shell>, Rc<Cell<u32>>);

/// Opens the shell. With `focus_first`, Tab-focuses the first control the way a user would.
fn open(cx: &mut TestAppContext, flags: Flags, focus_first: bool) -> Opened {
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
                cx.new(|cx| Shell {
                    focus: FocusLayer::new("library", cx),
                    activated: counter,
                    volume: Rc::default(),
                    foreign: cx.focus_handle(),
                    flags,
                })
            },
        )
        .expect("open window")
    });
    cx.run_until_parked();
    let view = window.root(cx).expect("root view");
    if focus_first {
        keys(window, cx, "tab");
    }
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

/// Runs `f` on the shell, then redraws.
fn update(
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
) {
    window
        .update(cx, |shell, window, cx| {
            f(shell, window, cx);
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
}

/// Moves gpui focus to `id` directly, the way a click or a widget does, then redraws.
fn focus_directly(window: WindowHandle<Shell>, cx: &mut TestAppContext, id: &'static str) {
    update(window, cx, |shell, window, cx| {
        shell.focus.handle(&FocusId::from(id), cx).focus(window, cx);
    });
    update(window, cx, |_, _, _| {});
}

fn gpui_focused(window: WindowHandle<Shell>, cx: &mut TestAppContext, id: &'static str) -> bool {
    window
        .update(cx, |shell, window, cx| {
            shell
                .focus
                .handle(&FocusId::from(id), cx)
                .is_focused(window)
        })
        .unwrap()
}

#[gpui::test]
fn a_fresh_window_takes_keys_without_any_focused_control(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), false);
    assert_eq!(focused(&view, cx), None);
    keys(window, cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("nav.library"));
    assert!(gpui_focused(window, cx, "nav.library"));
}

#[gpui::test]
fn keyboard_only_traversal_spatial_moves_and_zone_cycling(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    assert_eq!(focused(&view, cx).as_deref(), Some("nav.library"));
    keys(window, cx, "tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("nav.settings"),
        "Tab follows registration order"
    );
    keys(window, cx, "right");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.launch"),
        "Right hands off to the content zone"
    );
    keys(window, cx, "end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.save"));
    keys(window, cx, "home right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    keys(window, cx, "f6");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("nav.settings"),
        "F6 skips the empty inspector and lands on the sidebar's remembered item"
    );
    keys(window, cx, "shift-f6");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.search"),
        "content remembers its last item, not its first"
    );
    assert!(
        gpui_focused(window, cx, "card.search"),
        "the model's focus is the gpui focus"
    );
}

#[gpui::test]
fn enter_and_space_activate_buttons_but_not_text_fields(cx: &mut TestAppContext) {
    let (window, view, activated) = open(cx, Flags::default(), true);
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    keys(window, cx, "enter space");
    assert_eq!(activated.get(), 2, "Enter and Space activate a button");
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    keys(window, cx, "space enter");
    assert_eq!(
        activated.get(),
        2,
        "a text field keeps Enter and Space for itself"
    );
}

#[gpui::test]
fn disabled_controls_are_skipped(cx: &mut TestAppContext) {
    let flags = Flags {
        save_disabled: true,
        ..Flags::default()
    };
    let (window, view, _) = open(cx, flags, true);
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

#[gpui::test]
fn focus_moves_off_a_control_that_disappeared_without_a_sync(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    update(window, cx, |shell, _, _| shell.flags.hide_launch = true);
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    assert!(gpui_focused(window, cx, "card.search"));
}

#[gpui::test]
fn focus_moves_off_a_control_that_became_disabled(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.save"));
    update(window, cx, |shell, _, _| shell.flags.save_disabled = true);
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    assert!(gpui_focused(window, cx, "card.launch"));
}

#[gpui::test]
fn a_modal_traps_focus_and_restores_the_opener_on_close(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    update(window, cx, |shell, window, cx| {
        shell.flags.dialog = true;
        shell.focus.open_modal(ModalZone::Overlay, 0, window, cx);
    });
    assert_eq!(focused(&view, cx).as_deref(), Some("dialog.ok"));
    keys(window, cx, "tab tab f6");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("dialog.ok"),
        "Tab cycles inside the dialog and F6 is inert"
    );
    assert!(
        gpui_focused(window, cx, "dialog.ok"),
        "an inert key keeps gpui focus"
    );
    focus_directly(window, cx, "nav.library");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("dialog.ok"),
        "focus behind the dialog is pulled back"
    );
    assert!(gpui_focused(window, cx, "dialog.ok"));
    update(window, cx, |shell, window, cx| {
        shell.flags.dialog = false;
        shell.focus.close_modal(window, cx);
    });
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    assert!(
        gpui_focused(window, cx, "card.search"),
        "gpui focus is restored too"
    );
}

#[gpui::test]
fn a_page_control_drawn_in_a_modal_scope_is_reachable_under_the_trap(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    update(window, cx, |shell, window, cx| {
        shell.flags.dialog = true;
        shell.flags.scoped = true;
        shell.focus.open_modal(ModalZone::Overlay, 0, window, cx);
    });
    assert_eq!(focused(&view, cx).as_deref(), Some("dialog.ok"));
    keys(window, cx, "tab tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("scoped.field"),
        "the content-zone control joined the dialog's Tab order"
    );
    keys(window, cx, "tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("dialog.ok"),
        "Tab wraps inside the scope, never to the page behind it"
    );
}

#[gpui::test]
fn the_ring_follows_focus_and_the_model_follows_clicks(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right");
    let rings = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, window, cx| {
                ["nav.library", "card.launch", "card.search"].map(|id| {
                    let handle = shell.focus.handle(&FocusId::from(id), cx);
                    shell.focus.ring_visible(&handle, window, cx)
                })
            })
            .unwrap()
    };
    assert_eq!(rings(cx), [false, true, false]);
    focus_directly(window, cx, "card.search");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.search"),
        "the model follows gpui focus"
    );
    assert_eq!(rings(cx), [false, false, true], "the ring moves with it");
}

#[gpui::test]
fn a_route_switch_restores_the_routes_remembered_control(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    update(window, cx, |shell, window, cx| {
        shell.focus.set_route("profiles", window, cx);
    });
    keys(window, cx, "left");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    update(window, cx, |shell, window, cx| {
        shell.focus.set_route("library", window, cx);
    });
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.search"),
        "library remembers its control"
    );
    assert!(gpui_focused(window, cx, "card.search"));
}

/// Presses and releases `key` (key-down through the keymap, then a real key-up), the way gpui
/// sees a physical key. gpui synthesizes a keyboard click on the key-up of Enter or Space.
fn press(window: WindowHandle<Shell>, cx: &mut TestAppContext, key: &'static str) {
    keys(window, cx, key);
    let up = gpui::PlatformInput::KeyUp(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).unwrap(),
    });
    window
        .update(cx, |_, window, cx| window.dispatch_event(up, cx))
        .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn a_key_press_and_release_activates_once_and_never_a_text_field(cx: &mut TestAppContext) {
    let (window, view, activated) = open(cx, Flags::default(), true);
    keys(window, cx, "right");
    press(window, cx, "enter");
    press(window, cx, "space");
    assert_eq!(
        activated.get(),
        2,
        "one activation per key, not one more on release"
    );
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.search"));
    press(window, cx, "space");
    press(window, cx, "enter");
    assert_eq!(
        activated.get(),
        2,
        "a released key does not activate a text field"
    );
}

#[gpui::test]
fn left_and_right_step_a_focused_slider_while_up_down_and_tab_still_move(cx: &mut TestAppContext) {
    let flags = Flags {
        slider: true,
        ..Flags::default()
    };
    let (window, view, _) = open(cx, flags, true);
    keys(window, cx, "right end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.volume"));
    keys(window, cx, "right right left");
    let volume = view.read_with(cx, |shell, _| shell.volume.get());
    assert_eq!(volume, 1, "Left and Right step the value");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.volume"),
        "and do not move focus"
    );
    keys(window, cx, "shift-tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.save"),
        "Tab still leaves the slider"
    );
    keys(window, cx, "right");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.volume"),
        "arrows still reach it"
    );
}

#[gpui::test]
fn a_click_on_the_background_blurs_without_focus_snapping_back(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right right");
    assert!(gpui_focused(window, cx, "card.search"));
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_click(gpui::point(px(1200.), px(700.)), gpui::Modifiers::none());
    update(window, cx, |_, _, _| {});
    update(window, cx, |_, _, _| {});
    assert!(
        !gpui_focused(window, cx, "card.search"),
        "the click blurred the field"
    );
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("card.search"),
        "the model remembers it"
    );
    keys(window, cx, "right");
    assert!(
        gpui_focused(window, cx, "card.save"),
        "the next key moves on from it"
    );
}

#[gpui::test]
fn repair_never_takes_focus_from_a_widget_the_layer_does_not_manage(cx: &mut TestAppContext) {
    let (window, view, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    update(window, cx, |shell, window, cx| {
        shell.foreign.focus(window, cx);
    });
    update(window, cx, |shell, _, _| shell.flags.hide_launch = true);
    update(window, cx, |_, _, _| {});
    let foreign = window
        .update(cx, |shell, window, _| shell.foreign.is_focused(window))
        .unwrap();
    assert!(
        foreign,
        "the foreign widget keeps focus while the model repairs"
    );
}

#[gpui::test]
fn switching_to_the_current_route_keeps_focus(cx: &mut TestAppContext) {
    let (window, _, _) = open(cx, Flags::default(), true);
    keys(window, cx, "right right");
    update(window, cx, |shell, window, cx| {
        shell.focus.set_route("library", window, cx);
    });
    assert!(gpui_focused(window, cx, "card.search"));
}

#[gpui::test]
fn a_requested_focus_waits_for_a_control_that_is_drawn_later(cx: &mut TestAppContext) {
    let hidden = Flags {
        hide_launch: true,
        ..Flags::default()
    };
    let (window, view, _) = open(cx, hidden, false);
    update(window, cx, |shell, _, _| {
        shell
            .focus
            .request_focus_and_reveal(FocusId::from("card.launch"));
    });
    assert_eq!(focused(&view, cx), None, "nothing to focus yet");
    update(window, cx, |shell, _, _| shell.flags.hide_launch = false);
    update(window, cx, |_, _, _| {});
    assert_eq!(focused(&view, cx).as_deref(), Some("card.launch"));
    assert!(gpui_focused(window, cx, "card.launch"));
}

#[gpui::test]
fn a_requested_focus_gives_up_after_a_few_frames(cx: &mut TestAppContext) {
    let hidden = Flags {
        hide_launch: true,
        ..Flags::default()
    };
    let (window, view, _) = open(cx, hidden, false);
    update(window, cx, |shell, _, _| {
        shell
            .focus
            .request_focus_and_reveal(FocusId::from("card.launch"));
    });
    for _ in 0..8 {
        update(window, cx, |_, _, _| {});
    }
    update(window, cx, |shell, _, _| shell.flags.hide_launch = false);
    update(window, cx, |_, _, _| {});
    assert_eq!(focused(&view, cx), None, "the stale request was dropped");
}
