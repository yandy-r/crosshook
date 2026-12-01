//! Modal suite: stacking, the focus trap, restore, Escape and Back, and the empty stack.
//!
//! Two modals stack in these tests. Modal A has `a.next` (opens B) and `a.close`; modal B has
//! `b.ok` and `b.close`. Both lay their buttons out the same way, so B's buttons sit exactly over
//! A's: a click at B's centre proves which layer takes it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    div, point, px, AnyElement, App, Entity, IntoElement as _, Modifiers, ParentElement as _,
    Pixels, Point, Styled as _, TestAppContext, Window, WindowHandle,
};

use super::harness::{
    focused, gpui_focused, keys, open, rect_of, spawn_confirm, update, visual, HarnessOpts, Shell,
};
use crate::focus::{A11y, FocusId, FocusLayer, Rect, Role};
use crate::overlay::{
    ConfirmSpec, DismissOverlayBack, DismissPolicy, ModalCx, ModalId, ModalSpec, Overlays,
};

/// What the two modals record: how often their buttons ran, their ids and the order they closed in.
#[derive(Clone, Default)]
struct Probe {
    a_next: Rc<Cell<u32>>,
    b_ok: Rc<Cell<u32>>,
    a: Rc<Cell<Option<ModalId>>>,
    b: Rc<Cell<Option<ModalId>>>,
    closed: Rc<RefCell<Vec<(ModalId, crate::overlay::DismissReason)>>>,
}

impl Probe {
    fn a(&self) -> ModalId {
        self.a.get().expect("modal A is open")
    }

    fn b(&self) -> ModalId {
        self.b.get().expect("modal B is open")
    }

    /// The focus id of control `suffix` in modal A.
    fn in_a(&self, suffix: &str) -> String {
        format!("overlay.{}.{suffix}", self.a().get())
    }

    /// The focus id of control `suffix` in modal B.
    fn in_b(&self, suffix: &str) -> String {
        format!("overlay.{}.{suffix}", self.b().get())
    }
}

/// A 100x40 button in a modal that runs `on_activate`.
fn modal_button(
    ids: &ModalCx,
    suffix: &'static str,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    ids.focusable(
        suffix,
        A11y::new(Role::Button, suffix),
        div().w(px(100.)).h(px(40.)).child(suffix),
    )
    .on_activate(on_activate)
    .build(focus, window, cx)
}

/// Two buttons stacked in a column.
fn column(first: AnyElement, second: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(10.))
        .child(first)
        .child(second)
        .into_any_element()
}

/// Opens modal B (`b.ok` counts, `b.close` closes it) on top of the stack.
fn open_b(overlays: &Overlays, probe: &Probe, cx: &mut App) -> Option<ModalId> {
    let (host, state) = (overlays.clone(), probe.clone());
    let closed = probe.closed.clone();
    let id = overlays.open_modal(
        ModalSpec::new("B")
            .initial_focus("b.ok")
            .on_dismiss(move |id, reason, _, _| closed.borrow_mut().push((id, reason))),
        move |ids, focus, window, cx| {
            let ok = state.b_ok.clone();
            let ok = modal_button(
                ids,
                "b.ok",
                move |_, _| ok.set(ok.get() + 1),
                focus,
                window,
                cx,
            );
            let (host, id) = (host.clone(), ids.id);
            let close = modal_button(
                ids,
                "b.close",
                move |_, cx| host.close(id, cx),
                focus,
                window,
                cx,
            );
            column(ok, close)
        },
        cx,
    );
    probe.b.set(id);
    id
}

/// Opens modal A (`a.next` counts and opens B, `a.close` closes A).
fn open_a(overlays: &Overlays, probe: &Probe, cx: &mut App) -> Option<ModalId> {
    let (host, state) = (overlays.clone(), probe.clone());
    let closed = probe.closed.clone();
    let id = overlays.open_modal(
        ModalSpec::new("A")
            .initial_focus("a.next")
            .on_dismiss(move |id, reason, _, _| closed.borrow_mut().push((id, reason))),
        move |ids, focus, window, cx| {
            let (next_host, next_state) = (host.clone(), state.clone());
            let next = modal_button(
                ids,
                "a.next",
                move |_, cx| {
                    next_state.a_next.set(next_state.a_next.get() + 1);
                    open_b(&next_host, &next_state, cx);
                },
                focus,
                window,
                cx,
            );
            let (host, id) = (host.clone(), ids.id);
            let close = modal_button(
                ids,
                "a.close",
                move |_, cx| host.close(id, cx),
                focus,
                window,
                cx,
            );
            column(next, close)
        },
        cx,
    );
    probe.a.set(id);
    id
}

/// Opens A from the shell, focused on `a.next`.
fn open_modal_a(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    probe: &Probe,
) {
    let id = update(view, window, cx, |shell, _, cx| {
        open_a(&shell.overlays, probe, cx)
    });
    assert!(id.is_some(), "the stack has room for modal A");
}

/// Opens A, then B through A's `a.next` button with the Enter key.
fn open_a_then_b(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    probe: &Probe,
) {
    open_modal_a(view, window, cx, probe);
    keys(window, cx, "enter");
}

fn depth(view: &Entity<Shell>, cx: &mut TestAppContext) -> usize {
    view.read_with(cx, |shell, cx| shell.overlays.depth(cx))
}

fn escaped(view: &Entity<Shell>, cx: &mut TestAppContext) -> u32 {
    view.read_with(cx, |shell, _| shell.escaped.get())
}

fn centre(rect: Rect) -> Point<Pixels> {
    point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    )
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// A left click at the centre of `rect`, then parks.
fn click(window: WindowHandle<Shell>, cx: &mut TestAppContext, rect: Rect) {
    let mut mouse = visual(window, cx);
    mouse.simulate_click(centre(rect), Modifiers::none());
    cx.run_until_parked();
}

/// Moves gpui focus straight onto the control `id`, the way a stray `focus()` call would.
fn focus_directly(window: WindowHandle<Shell>, cx: &mut TestAppContext, id: impl Into<FocusId>) {
    let id = id.into();
    update(
        &window.root(cx).expect("root view"),
        window,
        cx,
        |shell, window, cx| shell.focus.handle(&id, cx).focus(window, cx),
    );
    // One more frame, for the layer to notice the stray focus and pull it back.
    update(
        &window.root(cx).expect("root view"),
        window,
        cx,
        |_, _, _| {},
    );
}

fn assert_focus(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    id: &str,
    why: &str,
) {
    assert_eq!(focused(view, cx).as_deref(), Some(id), "{why}: focus layer");
    assert!(gpui_focused(window, cx, id.to_owned()), "{why}: gpui focus");
}

fn focus_start(cx: &mut TestAppContext) -> (WindowHandle<Shell>, Entity<Shell>) {
    open(
        cx,
        HarnessOpts {
            focus_first: true,
            ..HarnessOpts::default()
        },
    )
}

mod dismiss;
mod stacking;
