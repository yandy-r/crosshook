//! The launch section Hero Detail draws on its Launch options tab: the platform status, the
//! nested-gamescope notice and the launch nags (YAN-904, from the shell's nag board), the launch
//! buttons, Dry-run, the diagnostic report button, the warnings of the latest launch (a list the
//! user confirms), the launch panel, and the pipeline detail with its focusable toggle and Copy
//! buttons.

use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::LaunchAction;
use crosshook_view_model::nags::Surface;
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
use super::pipeline::detail;
use super::LaunchPanel;
use crate::widgets::{nags, platform_banner};

/// Focus ids of the launch controls.
pub const LAUNCH_GAME_ID: &str = "launch.game";
pub const LAUNCH_TRAINER_ID: &str = "launch.trainer";
pub const RESET_ID: &str = "launch.reset";
pub const CONFIRM_WARNINGS_ID: &str = "launch.warnings.confirm";
pub const PREVIEW_ID: &str = "launch.preview";
pub const DIAGNOSTIC_ID: &str = "launch.diagnostic";

/// Builds the launch section and registers its controls with `focus`, in Tab order.
pub fn build(
    flow: &Entity<LaunchFlow>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // Built first, so its controls register before the launch buttons.
    let banners = banners(flow, theme, focus, window, cx);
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
    let (can_preview, preview_loading, has_diagnostic) = {
        let f = flow.read(cx);
        (
            f.can_preview(),
            f.preview_loading(),
            f.diagnostic().is_some(),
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
    buttons = buttons.child(button(
        theme,
        PREVIEW_ID,
        if preview_loading {
            "Building…"
        } else {
            "Dry-run"
        },
        None,
        ButtonVariant::Secondary,
        // Registered while building too: the preview modal opens once the
        // dry-run answers, and a disabled control has left the focus layer by
        // then, so the modal's scope would not save this button as its opener
        // and closing it would strand focus. `request_preview` ignores a
        // second request while one is in flight.
        can_preview || preview_loading,
        {
            let flow = flow.clone();
            move |_, cx| flow.update(cx, super::flow::LaunchFlow::request_preview)
        },
        focus,
        window,
        cx,
    ));
    if has_diagnostic {
        buttons = buttons.child(button(
            theme,
            DIAGNOSTIC_ID,
            "View diagnostic report",
            None,
            ButtonVariant::Secondary,
            true,
            {
                let flow = flow.clone();
                move |_, cx| flow.update(cx, super::flow::LaunchFlow::open_diagnostic)
            },
            focus,
            window,
            cx,
        ));
    }
    let warnings = warnings(flow, theme, focus, window, cx);
    let panel = flow.read(cx).panel().clone();
    let detail = detail_section(&panel, theme, focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .debug_selector(|| "launch.section".into())
        .children(banners)
        .child(buttons)
        .children(warnings)
        .child(panel)
        .child(detail)
        .into_any_element()
}

/// The banners above the launch buttons, in show order: the platform status strip, the
/// nested-gamescope notice, then the launch nags for the panel's resolved method (the umu
/// nag only for a `proton_run` launch; nothing method-dependent until the target loaded, so
/// a `steam_applaunch` profile never flashes the umu nag while it loads). Their controls
/// register here, so Tab reaches the gamescope Dismiss and the nag actions before Launch
/// Game. Without a board the section renders exactly as before. Read-only: the board owns
/// every call.
fn banners(
    flow: &Entity<LaunchFlow>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let Some(board) = flow.read(cx).nags().cloned() else {
        return Vec::new();
    };
    let inputs = flow.read(cx).panel().read(cx).inputs();
    let method = inputs.profile.as_ref().map(|_| inputs.method);
    let mut banners = Vec::new();
    banners.extend(platform_banner::platform(&board, theme, focus, window, cx));
    banners.extend(platform_banner::gamescope(&board, theme, focus, window, cx));
    banners.extend(nags::stack(
        &board,
        Surface::Launch,
        method,
        theme,
        focus,
        window,
        cx,
    ));
    banners
}

/// The pipeline detail toggle and, when open, the panel, with focusable controls.
fn detail_section(
    panel: &Entity<LaunchPanel>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (model, open, status) = {
        let p = panel.read(cx);
        (
            p.detail().cloned(),
            p.detail_open(),
            p.copy_status().map(str::to_owned),
        )
    };
    let toggle = detail::toggle(theme, model.as_ref(), open, |face, enabled| {
        let panel = panel.clone();
        Focusable::new(
            FocusId::from(detail::TOGGLE_ID),
            Zone::Content,
            A11y::new(Role::Button, "Pipeline details").expanded(open),
            face,
        )
        .disabled(!enabled)
        .on_activate(move |_, cx| panel.update(cx, LaunchPanel::toggle_detail))
        .build(focus, window, cx)
    });
    let mut section = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(16.0))
        .child(toggle);
    if let (true, Some(model)) = (open, model.as_ref()) {
        section = section.child(detail::panel(
            theme,
            model,
            status.as_deref(),
            |index, face| {
                let panel = panel.clone();
                let label = model
                    .groups
                    .get(index)
                    .map_or_else(String::new, |g| format!("Copy {} variables", g.label));
                Focusable::new(
                    FocusId::new(format!("{}.{index}", detail::COPY_PREFIX)),
                    Zone::Content,
                    A11y::new(Role::Button, label),
                    face,
                )
                .on_activate(move |_, cx| panel.update(cx, |p, cx| p.copy_group(index, cx)))
                .build(focus, window, cx)
            },
        ));
    }
    section.into_any_element()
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
        .apply(div().id("button-face"), enabled)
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
    // Launch Game disables itself while the game runs; focus stays on it (YAN-2806).
    .keep_focus_while_disabled()
    .on_activate(on_activate)
    .build(focus, window, cx)
}
