//! The active-node pulse, gated by the motion preference.
//!
//! The pulse is the shared animation layer's [`MotionPreset::LaunchPulse`]
//! (Classic's `crosshook-pulse`: opacity 1 → 0.45 → 1 over 2 s), so the
//! reduced-motion gate and the timing live in one place.

use crosshook_widgets::motion::{preset_animation, MotionPreset};
use crosshook_widgets::theme::Theme;
use gpui::{Animation, App};

/// The repeating pulse for the active node, or `None` when nothing animates.
/// Its easing yields the opacity directly, so callers apply it with
/// `Styled::opacity`.
///
/// `launching` is true only while a launch step is in flight (validating or
/// starting the game or trainer): the active node of a running game or
/// trainer is drawn static, so a running game costs no UI wakeups. It is also
/// `None` under the theme's reduced motion or gpui's own `reduce_motion`.
/// Callers draw the static state when it is `None`, and no animation frame is
/// requested.
pub fn pulse(theme: &Theme, launching: bool, cx: &App) -> Option<Animation> {
    if !launching {
        return None;
    }
    preset_animation(MotionPreset::LaunchPulse, theme, cx)
}
