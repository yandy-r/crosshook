//! The Proton tab. Its versions panel arrives with the next change of YAN-776; until then the
//! tab says where Proton versions are managed.

use crosshook_widgets::parts::{status_line, text_line};
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, IntoElement as _, ParentElement as _, Styled as _};

/// The placeholder body of the Proton tab.
pub(super) fn panel(theme: &Theme) -> AnyElement {
    styles::surface(theme, SurfaceKind::Panel)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(text_line(theme, TextRole::Heading, "Proton versions"))
        .child(status_line(
            theme,
            "compatibility.proton.pending",
            "The Proton versions list is not in the native preview yet. Install and manage Proton versions in the Proton Manager.",
        ))
        .into_any_element()
}
