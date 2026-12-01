//! The launch section Hero Detail draws on its Launch options tab: the launch buttons, the
//! warnings of the latest launch (a list the user confirms), and the launch panel.

use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::LaunchAction;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, Styled as _, Window,
};

use super::flow::LaunchFlow;

/// Focus ids of the launch controls.
pub const LAUNCH_GAME_ID: &str = "launch.game";
pub const LAUNCH_TRAINER_ID: &str = "launch.trainer";
pub const RESET_ID: &str = "launch.reset";
pub const CONFIRM_WARNINGS_ID: &str = "launch.warnings.confirm";

/// Builds the launch section and registers its controls with `focus`, in Tab order.
pub fn build(
    flow: &Entity<LaunchFlow>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (can_game, can_trainer, two_step, has_profile, busy) = {
        let f = flow.read(cx);
        let state = f.panel().read(cx).state();
        (
            f.can_launch_game(cx),
            f.can_launch_trainer(cx),
            state.context().is_two_step(),
            f.profile().is_some(),
            state.is_busy(),
        )
    };
    let mut buttons = div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(button(
            theme,
            LAUNCH_GAME_ID,
            "Launch Game",
            Some(Icon::Play),
            ButtonVariant::Primary,
            can_game,
            {
                let flow = flow.clone();
                move |_, cx| flow.update(cx, |f, cx| f.request_launch(LaunchAction::Game, cx))
            },
            focus,
            window,
            cx,
        ));
    if two_step {
        buttons = buttons.child(button(
            theme,
            LAUNCH_TRAINER_ID,
            "Launch Trainer",
            None,
            ButtonVariant::Secondary,
            can_trainer,
            {
                let flow = flow.clone();
                move |_, cx| flow.update(cx, |f, cx| f.request_launch(LaunchAction::Trainer, cx))
            },
            focus,
            window,
            cx,
        ));
    }
    buttons = buttons.child(button(
        theme,
        RESET_ID,
        "Reset",
        None,
        ButtonVariant::Ghost,
        has_profile && !busy,
        {
            let flow = flow.clone();
            move |_, cx| flow.update(cx, super::flow::LaunchFlow::request_reset)
        },
        focus,
        window,
        cx,
    ));
    let warnings = warnings(flow, theme, focus, window, cx);
    let panel = flow.read(cx).panel().clone();
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .debug_selector(|| "launch.section".into())
        .child(buttons)
        .children(warnings)
        .child(panel)
        .into_any_element()
}

fn warnings(
    flow: &Entity<LaunchFlow>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let shown = flow.read(cx).warnings().shown().to_vec();
    if shown.is_empty() {
        return None;
    }
    let rows = shown.iter().map(|warning| {
        let tone = match warning.severity {
            Severity::Fatal => ColorToken::Danger,
            Severity::Warning => ColorToken::Warning,
            Severity::Info => ColorToken::TextMuted,
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(2.0))
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .text_color(theme.color(tone))
                    .child(one_line(&warning.message, 240)),
            )
            .when(!warning.help.trim().is_empty(), |row| {
                row.child(
                    styles::text(theme, TextRole::Muted)
                        .apply(div())
                        .child(one_line(&warning.help, 240)),
                )
            })
    });
    let confirm = button(
        theme,
        CONFIRM_WARNINGS_ID,
        "Got it",
        None,
        ButtonVariant::Secondary,
        true,
        {
            let flow = flow.clone();
            move |_, cx| flow.update(cx, super::flow::LaunchFlow::confirm_warnings)
        },
        focus,
        window,
        cx,
    );
    Some(
        styles::surface(theme, styles::SurfaceKind::Inset)
            .apply(div())
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .debug_selector(|| "launch.warnings".into())
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(format!("Launch warnings ({})", shown.len())),
            )
            .children(rows)
            .child(div().flex().child(confirm))
            .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)] // A builder would only rename these.
fn button(
    theme: &Theme,
    id: &'static str,
    label: &'static str,
    icon: Option<Icon>,
    variant: ButtonVariant,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = styles::button(theme, variant, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .gap(theme.spacing(6.0))
        .when(!enabled, |face| face.opacity(0.5))
        .children(icon.map(|icon| styles::icon(theme, icon, IconSize::Sm, ColorToken::Text)))
        .child(SharedString::from(label));
    Focusable::new(
        FocusId::from(id),
        Zone::Content,
        A11y::new(Role::Button, label),
        face,
    )
    .disabled(!enabled)
    .on_activate(on_activate)
    .build(focus, window, cx)
}
