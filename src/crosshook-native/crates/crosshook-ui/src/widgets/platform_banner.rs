//! The platform status strip and the nested-gamescope notice (YAN-904,
//! M3-12), drawn from the shell's [`NagBoard`](crate::screens::nag_board::NagBoard).

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, App, Entity, Window};

use crate::screens::nag_board::NagBoard;

/// Focus id of the platform status strip.
pub const PLATFORM_STATUS_ID: &str = "platform.status";
/// Focus id of the nested-gamescope notice.
pub const GAMESCOPE_ID: &str = "platform.gamescope";

/// The platform status strip.
pub(crate) fn platform(
    board: &Entity<NagBoard>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let _ = (board, theme, focus, window, cx);
    None
}

/// The nested-gamescope notice.
pub(crate) fn gamescope(
    board: &Entity<NagBoard>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let _ = (board, theme, focus, window, cx);
    None
}
