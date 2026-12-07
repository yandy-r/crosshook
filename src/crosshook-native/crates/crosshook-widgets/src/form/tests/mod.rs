//! Simulator tests for the form primitives: a headless `TestAppContext` window driven by real
//! keystrokes through the real keymap (focus layer + form bindings + GPUI Kit's input keys).
//!
//! Each primitive has its own module; `form_flow` covers validation display after a failed
//! submit and focus traversal across every primitive.

use gpui::{
    Context, Entity, EntityInputHandler, Render, TestAppContext, VisualTestContext, Window,
};

use crate::focus::FocusLayer;
use crate::theme::Theme;

mod autosave;
mod combobox;
mod description;
mod field;
mod form_flow;
mod gallery;
mod key_value;
mod number;
mod option_group;
mod secret_input;
mod select;
mod select_overlay;
mod suggestions;
mod tab_scroll;
mod tabs;
mod text_input;

/// Installs GPUI Kit, the theme and every key binding the app installs.
pub(crate) fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crate::focus::bind_keys(cx);
        super::bind_keys(cx);
    });
}

/// Opens a window whose root view `build` makes, after [`init`].
pub(crate) fn open<V: Render + 'static>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (Entity<V>, &mut VisualTestContext) {
    init(cx);
    let (view, vcx) = cx.add_window_view(build);
    vcx.run_until_parked();
    (view, vcx)
}

/// Sends `keys` (space-separated keystrokes, e.g. `"tab down enter"`) and settles.
pub(crate) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// Types `text` into whatever has focus (IME-style input, as a keyboard layout would) and settles.
pub(crate) fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// Starts or updates an IME composition in `input`: marks `preedit` as uncommitted text at the
/// caret, as ibus or fcitx5 do through Wayland `text_input_v3` or XIM preedit callbacks.
pub(crate) fn compose<T: EntityInputHandler>(
    input: &Entity<T>,
    cx: &mut VisualTestContext,
    preedit: &str,
) {
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, preedit, None, window, cx);
    });
    cx.run_until_parked();
}

/// The focus layer's focused id.
pub(crate) fn focused<V: 'static>(
    view: &Entity<V>,
    cx: &mut VisualTestContext,
    layer: fn(&V) -> &FocusLayer,
) -> Option<String> {
    view.read_with(cx, |v, _| {
        layer(v).zones().focused().map(|id| id.as_str().to_owned())
    })
}

/// Whether the last frame drew an element with debug selector `selector`.
pub(crate) fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// Redraws after a state change made outside a key event.
pub(crate) fn redraw<V: 'static>(view: &Entity<V>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}
