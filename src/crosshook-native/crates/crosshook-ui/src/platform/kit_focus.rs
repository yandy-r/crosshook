//! Focus keys for GPUI Kit widgets inside the crosshook focus layer.
//!
//! A closed GPUI Kit `Select` binds Up and Down to open its menu. Inside the layer that breaks
//! D-pad navigation: Down on a focused Select would open the menu and also move focus on (the
//! Select's action propagates), leaving the menu open behind the next control. Here Up and Down
//! on a closed Select move focus instead, the same rule as radio groups: passing a control with
//! the D-pad never changes or opens it. Enter and Space (the Deck's A button) open the menu, and
//! the open menu's list keeps Up and Down for its items because it sits deeper in the key context
//! path.

use crosshook_widgets::focus::{FocusDown, FocusUp, KEY_CONTEXT};
use gpui::{App, KeyBinding};

/// GPUI Kit's key context for a `Select` trigger.
const KIT_SELECT_CONTEXT: &str = "Select";

/// Binds the focus layer's keys ([`crosshook_widgets::focus::bind_keys`]) and the GPUI Kit
/// overrides above. Call once, after `gpui_kit::init`: a binding at the same context depth as
/// Kit's wins only when it is bound later.
pub fn bind_keys(cx: &mut App) {
    crosshook_widgets::focus::bind_keys(cx);
    let closed_select = format!("{KEY_CONTEXT} > {KIT_SELECT_CONTEXT}");
    cx.bind_keys([
        KeyBinding::new("up", FocusUp, Some(closed_select.as_str())),
        KeyBinding::new("down", FocusDown, Some(closed_select.as_str())),
    ]);
}
