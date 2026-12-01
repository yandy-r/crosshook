//! The context-menu trigger: wraps a child so a right click or Shift+F10 / the Menu key opens a
//! menu through [`Overlays::open_menu`].
//!
//! A right click anchors the menu at the pointer ([`AnchorTarget::Point`]); the keyboard anchors it
//! at the wrapper's bounds ([`AnchorTarget::Rect`]), which a canvas probe records every frame. The
//! key action only reaches the wrapper while focus is on one of its descendants, so a child that
//! should open the menu from the keyboard must contain a focusable control.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Styled as _, Window,
};

use crate::focus::focusable::bounds_probe;
use crate::focus::Rect;
use crate::overlay::host::Overlays;
use crate::overlay::keys::{OpenContextMenu, CONTEXT_MENU_CONTEXT};
use crate::overlay::placement::AnchorTarget;
use crate::overlay::view::menu::MenuItem;

/// Wraps `child` in a context-menu trigger.
///
/// `items` runs each time the menu opens, so it can reflect the current state; `on_select` runs
/// with the chosen item's id once the menu has closed and focus is restored. Opening a menu
/// replaces any menu or popover already open above the base surface.
pub fn context_menu(
    overlays: &Overlays,
    id: impl Into<ElementId>,
    child: impl IntoElement,
    items: impl Fn(&mut Window, &mut App) -> Vec<MenuItem> + 'static,
    on_select: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let bounds = Rc::new(Cell::new(None::<Rect>));
    let items = Rc::new(items);
    let on_select = Rc::new(on_select);

    let probe_bounds = Rc::clone(&bounds);
    let probe = bounds_probe(move |rect, _, _| probe_bounds.set(Some(rect)));

    let open = {
        let overlays = overlays.clone();
        move |anchor: AnchorTarget, window: &mut Window, cx: &mut App| {
            let menu = items(window, cx);
            let on_select = Rc::clone(&on_select);
            // A full stack opens nothing, and the press does nothing.
            let _ = overlays.open_menu(
                anchor,
                menu,
                move |item, window, cx| on_select(item, window, cx),
                cx,
            );
        }
    };
    let open_at_pointer = open.clone();

    div()
        .id(id)
        .relative()
        .key_context(CONTEXT_MENU_CONTEXT)
        .on_action(move |_: &OpenContextMenu, window, cx| {
            if let Some(rect) = bounds.get() {
                open(AnchorTarget::Rect(rect), window, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            open_at_pointer(
                AnchorTarget::Point {
                    x: event.position.x.as_f32(),
                    y: event.position.y.as_f32(),
                },
                window,
                cx,
            );
            // An enclosing context-menu wrapper must not replace this menu with its own.
            cx.stop_propagation();
        })
        .child(child)
        .child(probe)
        .into_any_element()
}
