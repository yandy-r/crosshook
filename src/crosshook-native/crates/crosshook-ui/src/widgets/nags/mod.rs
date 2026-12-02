//! Readiness nag banners (YAN-904, M3-12): the umu install guidance, the
//! Steam Deck caveats and the per-tool reminders, drawn from the shell's
//! [`NagBoard`](crate::screens::nag_board::NagBoard).

use crosshook_view_model as _;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::nags::Surface;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, App, Entity, Window};

use crate::screens::nag_board::NagBoard;

/// Focus-id prefix of every nag banner and its controls.
pub const NAG_PREFIX: &str = "nag.";

/// The active nags of `surface` as banners in show order.
pub(crate) fn stack(
    board: &Entity<NagBoard>,
    surface: Surface,
    method: Option<LaunchMethod>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let _ = (board, surface, method, theme, focus, window, cx);
    Vec::new()
}
