//! IME composition guard for GPUI Kit text fields.
//!
//! While an input method composes text (preedit, the underlined text an ibus or fcitx5 engine
//! shows before the user picks a candidate), Enter and Escape belong to the composition. Input
//! methods normally consume both keys themselves. When an engine or an XIM server forwards one
//! to the app instead, the preedit is still marked, and GPUI Kit treats the key as a plain one:
//! Enter emits `PressEnter` and propagates (a form submits, a dialog confirms, a combobox picks
//! an option) and Escape keeps the preedit as committed text and propagates (the dialog
//! closes).
//!
//! [`guard_composition`] wraps the element around a Kit input and takes both keys in the
//! capture phase while text is marked:
//!
//! - Enter commits the composition as it stands and stops there, so it never submits; a second
//!   Enter, with nothing marked, submits as usual.
//! - Escape removes the preedit and stops there, so it never closes the dialog the field is in.
//!   Text the composition replaced (a selection) is not restored, as in Kit's own cancel path.
//!
//! With nothing marked both keys pass through untouched. xkb dead-key and compose sequences are
//! outside the guard: gpui commits their pending text before it dispatches the key, so nothing
//! is marked by then. gpui has no API to reset the platform IME, so an engine that keeps
//! composing after forwarding the key is not told about the commit or cancel.

use gpui::{App, Entity, EntityInputHandler, InteractiveElement, Window};
use gpui_component::input::{Enter, Escape};

/// Makes Enter commit and Escape cancel an IME composition in `input` instead of reaching the
/// field's submit handler or the dialog around it. Wrap the element that contains the Kit
/// `Input` or `Textarea` for `input`, outside any capture handler of its own for these keys.
pub fn guard_composition<E, T>(element: E, input: &Entity<T>) -> E
where
    E: InteractiveElement,
    T: EntityInputHandler,
{
    let on_enter = input.clone();
    let on_escape = input.clone();
    element
        .capture_action(move |_: &Enter, window, cx| {
            if is_composing(&on_enter, window, cx) {
                on_enter.update(cx, |input, cx| input.unmark_text(window, cx));
                cx.stop_propagation();
            }
        })
        .capture_action(move |_: &Escape, window, cx| {
            if is_composing(&on_escape, window, cx) {
                // An empty marked text is Kit's cancel: it drops the preedit and the mark and
                // reports no change, as the preedit itself was never reported.
                on_escape.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(None, "", None, window, cx);
                });
                if is_composing(&on_escape, window, cx) {
                    // The input refused the edit: keep the text and let the next Escape through.
                    on_escape.update(cx, |input, cx| input.unmark_text(window, cx));
                }
                cx.stop_propagation();
            }
        })
}

/// Whether an IME composition (marked preedit text) is in progress in `input`.
fn is_composing<T: EntityInputHandler>(
    input: &Entity<T>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    input.update(cx, |input, cx| {
        input.marked_text_range(window, cx).is_some()
    })
}
