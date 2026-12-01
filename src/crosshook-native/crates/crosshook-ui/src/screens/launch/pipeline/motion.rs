//! The active-node pulse, gated by the motion preference.
//!
//! Seam for the shared animation layer (YAN-841): until it lands, this is the
//! one place that decides whether the pipeline animates, with the same gate
//! as the overlay enter (`crosshook_widgets::overlay::motion`).

use std::time::Duration;

use crosshook_widgets::theme::Theme;
use gpui::{Animation, App};

/// One pulse cycle.
pub const PULSE_PERIOD: Duration = Duration::from_millis(1400);

/// The repeating pulse for the active node, or `None` when nothing animates.
///
/// `launching` is true only while a launch step is in flight (validating or
/// starting the game or trainer): the active node of a running game or
/// trainer is drawn static, so a running game costs no UI wakeups. It is also
/// `None` under the theme's reduced motion or gpui's own `reduce_motion`.
/// Callers draw the static state when it is `None`, and no animation frame is
/// requested.
pub fn pulse(theme: &Theme, launching: bool, cx: &App) -> Option<Animation> {
    if !launching || !theme.animates() || cx.reduce_motion() {
        return None;
    }
    Some(Animation::new(PULSE_PERIOD).repeat())
}
