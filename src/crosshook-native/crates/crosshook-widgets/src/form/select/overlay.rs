//! Opening a [`super::Select`]'s list in the window's overlays, as a list box in the overlay
//! focus zone, and keeping the select's state in step with it.

use std::rc::Rc;

use gpui::{App, Entity, MouseDownEvent, Window};

use super::{Control, SelectState};
use crate::focus::Rect;
use crate::overlay::{AnchorTarget, ListboxOption, ListboxSpec, OverlayId, Overlays};

/// Opens `ctl`'s options in `overlays` below the trigger, focused on option `start`. `None` when
/// the trigger has not been drawn yet or the overlays refuse the list (a full stack, too many
/// options, none enabled); the caller then opens it inline.
pub(super) fn open<V: Clone + PartialEq + 'static>(
    overlays: &Overlays,
    ctl: &Rc<Control<V>>,
    start: Option<usize>,
    cx: &mut App,
) -> Option<OverlayId> {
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
    // The host stores this closure: it holds the select's state, never the host.
    let pick = Rc::clone(ctl);
    overlays.open_listbox(
        AnchorTarget::Rect(trigger),
        spec,
        move |index, window, cx| pick.picked(index, window, cx),
        cx,
    )
}

/// Forgets an overlay list that closed (a pick, Escape, B, Tab, a press outside, a replacing
/// menu), and closes an open one when the select is disabled.
pub(super) fn sync(
    state: &Entity<SelectState>,
    overlays: Option<&Overlays>,
    disabled: bool,
    cx: &mut App,
) {
    let Some(id) = state.read(cx).overlay else {
        return;
    };
    match overlays {
        Some(overlays) if overlays.is_open(id, cx) => {
            if !disabled {
                return;
            }
            overlays.close(id, cx);
        }
        _ => {}
    }
    state.update(cx, |s, _| s.overlay = None);
}

/// The trigger's capture-phase press handler: notes whether the press starts while the overlay
/// list is open. The list closes on that press (outside it), so the click must not reopen it.
pub(super) fn press_guard(
    state: &Entity<SelectState>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |_, _, cx| {
        state.update(cx, |s, _| s.swallow_click = s.overlay.is_some());
    }
}
