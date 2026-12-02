//! Compact background protection status for Settings and launch surfaces.

use crosshook_view_model::settings::runtime_services::BackgroundProtection;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _,
};

use BackgroundProtection::{Denied, Granted, NotApplicable, Pending, Unavailable};

pub(crate) fn explanation(state: BackgroundProtection) -> &'static str {
    match state {
        Pending => "CrossHook is waiting for the desktop to answer its background permission request.",
        Granted => "The desktop allows CrossHook to keep supervising launches in the background.",
        Denied => "The desktop denied background protection. Running games may stop when CrossHook closes.",
        Unavailable => "The desktop background portal is unavailable. Running games may stop when CrossHook closes.",
        NotApplicable => "Background permission is only needed for Flatpak installations.",
    }
}

/// Builds a labelled, compact status independent of the Settings screen.
pub(crate) fn indicator(
    id: impl Into<ElementId>,
    state: BackgroundProtection,
    theme: &Theme,
) -> AnyElement {
    let (label, icon, color) = match state {
        Pending => ("Pending", Icon::Info, ColorToken::TextMuted),
        Granted => ("Granted", Icon::ShieldCheck, ColorToken::Success),
        Denied => ("Denied", Icon::TriangleAlert, ColorToken::Warning),
        Unavailable => ("Unavailable", Icon::TriangleAlert, ColorToken::Warning),
        NotApplicable => ("Not applicable", Icon::Info, ColorToken::TextMuted),
    };
    let status = div()
        .id(id)
        .role(gpui::Role::Status)
        .aria_label(format!("Background protection: {label}"))
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(theme, icon, IconSize::Sm, color))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(label),
        );
    #[cfg(any(test, feature = "test-support"))]
    let status = {
        use gpui_kit::TestSupportExt as _;
        status.test_support()
    };
    status.into_any_element()
}
