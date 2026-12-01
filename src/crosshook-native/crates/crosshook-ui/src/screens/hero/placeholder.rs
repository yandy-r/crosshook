//! The "Open in Classic" card shown by the tabs later issues port: Launch options (M3-08),
//! Trainer (M2-10), History (M4-13) and Compatibility (M4-14).
//!
//! Its button uses the coexistence handoff: the native UI exits and Classic takes over the
//! single instance, so the two UIs never hold the launch session registry at the same time.

use crosshook_view_model::hero::{HeroIntent, HeroTab};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::{button, muted, HeroContext, HeroScreen};

/// Focus id of the placeholder's handoff button.
pub const OPEN_CLASSIC_ID: &str = "hero.open-classic";

/// The issue that ports `tab`, as the card names it.
pub fn owning_issue(tab: HeroTab) -> Option<&'static str> {
    match tab {
        HeroTab::LaunchOptions => Some("M3-08 (YAN-878)"),
        HeroTab::Trainer => Some("M2-10 (YAN-827)"),
        HeroTab::History => Some("M4-13 (YAN-852)"),
        HeroTab::Compatibility => Some("M4-14 (YAN-858)"),
        HeroTab::Overview | HeroTab::Profiles => None,
    }
}

/// What the tab holds in Classic.
fn summary(tab: HeroTab) -> &'static str {
    match tab {
        HeroTab::LaunchOptions => {
            "Launch options, the launch command preview, pre/post hooks and launching itself."
        }
        HeroTab::Trainer => "The trainer setup, loaded hooks, injection and the injection log.",
        HeroTab::History => "Recent launches of this profile.",
        HeroTab::Compatibility => "ProtonDB and community compatibility reports for this game.",
        HeroTab::Overview | HeroTab::Profiles => "",
    }
}

pub(super) fn build(
    screen: &Entity<HeroScreen>,
    tab: HeroTab,
    ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let owner = owning_issue(tab).unwrap_or_default();
    let label = if ctx.handoff_pending {
        "Opening Classic UI…"
    } else {
        "Switch to Classic"
    };
    let open = {
        let screen = screen.clone();
        // Stays enabled while pending so focus does not jump away; the shell ignores repeats.
        button(
            theme,
            OPEN_CLASSIC_ID,
            label,
            Some(Icon::ExternalLink),
            ButtonVariant::Primary,
            move |_, cx| {
                screen.update(cx, |s, cx| s.send(HeroIntent::OpenInClassic, cx));
            },
        )
        .build(focus, window, cx)
    };
    let mut card = styles::surface(theme, styles::SurfaceKind::Inset)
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
        .child(muted(
            theme,
            "Switching closes the native preview and restarts CrossHook in the Classic UI, \
             which keeps your data. Classic opens on its Library; open this game there.",
        ))
        .child(div().flex().child(open));
    if let Some(error) = &ctx.handoff_error {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(styles::icon(
                    theme,
                    Icon::TriangleAlert,
                    IconSize::Sm,
                    ColorToken::Warning,
                ))
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .child(error.clone()),
                ),
        );
    }
    card.into_any_element()
}
