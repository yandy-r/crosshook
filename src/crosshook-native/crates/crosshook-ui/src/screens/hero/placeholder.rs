//! The "not in the native preview yet" card for Compatibility (M4-14).

use crosshook_view_model::hero::HeroTab;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
};

use super::muted;

/// The issue that ports `tab`, as the card names it.
pub fn owning_issue(tab: HeroTab) -> Option<&'static str> {
    match tab {
        HeroTab::Compatibility => Some("M4-14 (YAN-858)"),
        HeroTab::Overview
        | HeroTab::Profiles
        | HeroTab::LaunchOptions
        | HeroTab::Trainer
        | HeroTab::History => None,
    }
}

/// What the tab will hold.
fn summary(tab: HeroTab) -> &'static str {
    match tab {
        HeroTab::Compatibility => "ProtonDB and community compatibility reports for this game.",
        HeroTab::Overview
        | HeroTab::Profiles
        | HeroTab::LaunchOptions
        | HeroTab::Trainer
        | HeroTab::History => "",
    }
}

pub(super) fn build(tab: HeroTab, theme: &Theme) -> AnyElement {
    let owner = owning_issue(tab).unwrap_or_default();
    styles::surface(theme, styles::SurfaceKind::Inset)
        .apply(div())
        .debug_selector(|| "hero.placeholder".into())
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(format!("{} is not in the native preview yet", tab.label())),
        )
        .child(muted(theme, summary(tab)))
        .child(muted(theme, format!("Ported by {owner}.")))
        .into_any_element()
}
