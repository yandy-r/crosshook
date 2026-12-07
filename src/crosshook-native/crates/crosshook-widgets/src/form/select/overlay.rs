//! Opening a [`super::Select`]'s list in the window's overlays, as a list box in the overlay
//! focus zone, and keeping the select's state in step with it.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gpui::{App, Entity, MouseButton, MouseDownEvent, SharedString, Window};

use super::{Control, PickFn, SelectOption, SelectState};
use crate::focus::Rect;
use crate::overlay::{AnchorTarget, ListboxOption, ListboxSpec, OverlayId, Overlays};

/// The overlay list a select has open, and the rows and selection it was opened with.
pub(super) struct Open {
    id: OverlayId,
    rows: Vec<(SharedString, bool)>,
    selected: Option<usize>,
}

fn rows<V>(options: &[SelectOption<V>]) -> Vec<(SharedString, bool)> {
    options
        .iter()
        .map(|o| (o.label.clone(), o.disabled))
        .collect()
}

/// Opens `ctl`'s options in `overlays` below the trigger, focused on option `start`. `None` when
/// the trigger has not been drawn yet or the overlays refuse the list (a full stack, too many
/// options, none enabled); the caller then opens it inline.
///
/// Returns the open list and a weak handle to its pick reporter, which [`super::Select::build`]
/// refreshes every frame with that frame's props.
pub(super) fn open<V: Clone + PartialEq + 'static>(
    overlays: &Overlays,
    ctl: &Rc<Control<V>>,
    start: Option<usize>,
    cx: &mut App,
) -> Option<(Open, Weak<RefCell<PickFn>>)> {
    let bounds = ctl.state.read(cx).popup.trigger()?;
    let trigger = Rect::new(
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    );
    let options = ctl
        .options
        .iter()
        .map(|o| ListboxOption::new(o.label.clone()).disabled(o.disabled))
        .collect();
    let spec = ListboxSpec::new(ctl.label.clone(), options)
        .selected(ctl.selected)
        .highlighted(start)
        .min_width(Some(trigger.width));
    // The host stores this closure and owns the reporter slot, so a pick still reports after
    // the select has noticed the list closed (the host runs the pick deferred, possibly after a
    // frame). The slot holds the select's props, never the host or the select's state.
    let slot = Rc::new(RefCell::new(ctl.reporter()));
    let weak = Rc::downgrade(&slot);
    let state = ctl.state.clone();
    let id = overlays.open_listbox(
        AnchorTarget::Rect(trigger),
        spec,
        move |index, window, cx| {
            state.update(cx, |s, cx| {
                s.overlay = None;
                cx.notify();
            });
            let pick = slot.borrow().clone();
            pick(index, window, cx);
        },
        cx,
    )?;
    // The list closes in the first frame that does not build the select (see `sync`).
    overlays.bind_owner(id, cx);
    let open = Open {
        id,
        rows: rows(&ctl.options),
        selected: ctl.selected,
    };
    Some((open, weak))
}

/// Keeps the select's overlay list in step with this frame's props:
///
/// - marks the select drawn, so the overlays keep its open list (they close a list whose select
///   was not built in a frame);
/// - forgets a list that closed (a pick, Escape, B, Tab, a press outside, a replacing menu, its
///   select not drawn);
/// - closes an open list when the select is disabled, its options changed (a pick would then
///   name the wrong option) or its selection changed (the list would show and announce the old
///   one).
pub(super) fn sync<V>(
    state: &Entity<SelectState>,
    overlays: Option<&Overlays>,
    options: &[SelectOption<V>],
    selected: Option<usize>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(open) = &state.read(cx).overlay else {
        return;
    };
    let id = open.id;
    let stale = disabled || open.selected != selected || open.rows != rows(options);
    match overlays {
        Some(overlays) if overlays.is_open(id, cx) => {
            if !stale {
                overlays.owner_drawn(id, cx);
                return;
            }
            // After this frame: the focus layer restores focus against the frame's controls,
            // which are not all registered while the select is still being built.
            let overlays = overlays.clone();
            window.defer(cx, move |_, cx| overlays.close(id, cx));
        }
        _ => {}
    }
    forget(state, cx);
}

/// Forgets an overlay list that already closed, before a key or click acts on the select (the
/// select has not been drawn since it closed).
pub(super) fn forget_closed(
    state: &Entity<SelectState>,
    overlays: Option<&Overlays>,
    cx: &mut App,
) {
    let Some(open) = &state.read(cx).overlay else {
        return;
    };
    if !overlays.is_some_and(|overlays| overlays.is_open(open.id, cx)) {
        forget(state, cx);
    }
}

fn forget(state: &Entity<SelectState>, cx: &mut App) {
    state.update(cx, |s, _| {
        s.overlay = None;
        s.pick = Weak::new();
    });
}

/// The trigger's capture-phase press handler: notes whether a primary press starts while the
/// overlay list is open. The list closes on that press (outside it), so its click must not
/// reopen it. Every press resets the note.
pub(super) fn press_guard(
    state: &Entity<SelectState>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |event, _, cx| {
        let primary = event.button == MouseButton::Left;
        state.update(cx, |s, _| s.swallow_click = primary && s.overlay.is_some());
    }
}
