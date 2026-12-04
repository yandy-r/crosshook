//! IME composition guard for GPUI Kit text fields.
//!
//! While an input method composes text (preedit, the underlined text an ibus or fcitx5 engine
//! shows before the user picks a candidate), Enter and Escape belong to the composition. Input
//! methods normally consume both keys themselves, but some paths deliver them to the app with
//! the preedit still marked: xkb dead-key and compose sequences on Wayland, an XIM server that
//! does not filter the key, or an engine that forwards it. GPUI Kit then treats them as plain
//! keys: Enter emits `PressEnter` and propagates (a form submits, a dialog confirms) and Escape
//! keeps the preedit as committed text and propagates (the dialog closes).
//!
//! [`guard_composition`] wraps the element around a Kit input and takes both keys in the
//! capture phase while text is marked:
//!
//! - Enter commits the composition as it stands and stops there, so it never submits; a second
//!   Enter, with nothing marked, submits as usual.
//! - Escape cancels the composition (the preedit is removed, the text before it is kept) and
//!   stops there, so it never closes the dialog the field is in.
//!
//! With nothing marked both keys pass through untouched.

use gpui::{App, Entity, EntityInputHandler, InteractiveElement, Window};
use gpui_component::input::{Enter, Escape};

/// Makes Enter commit and Escape cancel an IME composition in `input` instead of reaching the
/// field's submit handler or the dialog around it. Wrap the element that contains the Kit
/// `Input` or `Textarea` for `input`.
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
                // With text marked and no range given, the replacement covers the marked range.
                on_escape.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "", window, cx);
                });
                cx.stop_propagation();
            }
        })
}

/// Whether an IME composition (marked preedit text) is in progress in `input`.
pub fn is_composing<T: EntityInputHandler>(
    input: &Entity<T>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    input.update(cx, |input, cx| {
        input.marked_text_range(window, cx).is_some()
    })
}
