//! Reusable status badge for profile umu coverage.

use crosshook_view_model::settings::runtime_services::Coverage;
use crosshook_widgets::theme::styles::{self, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, IntoElement as _, ParentElement as _, Styled as _};

/// Compact status badge for per-profile umu coverage.
pub(crate) fn badge(theme: &Theme, status: Coverage) -> AnyElement {
    let (label, tone) = match status {
        Coverage::Found => ("Covered", Tone::Success),
        Coverage::Missing => ("Missing", Tone::Warning),
        Coverage::Unknown => ("Unknown", Tone::Neutral),
    };
    styles::tone(theme, tone)
        .apply(div().rounded_md().px(theme.spacing(8.0)))
        .child(label)
        .into_any_element()
}
