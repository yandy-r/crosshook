//! The page renderer: the tab strip above a scroller that shows the selected
//! tab's content. The Run EXE/MSI page is `build_run` (PR 1); the Install and
//! Update pages live in `render_install` and `render_update`. All dynamic text
//! comes from the pure models or the sanitized service stream; no app/core
//! types cross into the view.

use crosshook_view_model::install::{InstallTab, RunField, RunIntent, RunStage};
use crosshook_view_model::launch::{derive_pipeline, LaunchMethod, PipelineNodeId};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::r#virtual::LogView;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{fields, tabs, InstallScreen, FOCUS_PREFIX};
use crate::screens::launch::pipeline::{self, detail};

const HERO_COPY: &str = "Run a one-off .exe or .msi through Proton without saving a profile. Useful for trying trainers, running installers, or one-off maintenance binaries.";
const PREFIX_PREVIEW_HINT: &str = "Prefix will be auto-created under _run-adhoc/ at run time — the preview shows the prefix step as not configured because the slug is resolved server-side.";
const CANCEL_STOP_WARNING: &str = "Cancel sends SIGTERM so the executable can clean up. Stop force-kills the wrapper PID and sweeps every Wine helper that references the active prefix — use it only if the executable is wedged.";

/// Builds the page: the tab strip, then the selected tab inside the page
/// scroller (which the focus layer reveals into).
pub(super) fn build(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let strip = tabs::strip(screen, focus, window, cx);
    let content = match screen.read(cx).tab() {
        InstallTab::Install => super::render_install::build(screen, focus, window, cx),
        InstallTab::Update => super::render_update::build(screen, focus, window, cx),
        InstallTab::RunExecutable => build_run(screen, focus, window, cx),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .p(theme.spacing(20.0))
                .pb(theme.spacing(0.0))
                .child(strip),
        )
        .child(div().flex_1().min_h(gpui::px(0.0)).child(content))
        .into_any_element()
}

/// The page scroller every tab's content sits in.
pub(super) fn scroll_body(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    children: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let scroll = screen.read(cx).scroll.clone();
    div()
        .id("install.scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .flex()
        .flex_col()
        .gap(theme.spacing(20.0))
        .p(theme.spacing(20.0))
        .children(children)
        .into_any_element()
}

/// The Run EXE/MSI page (PR 1).
fn build_run(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let scroll = screen.read(cx).scroll.clone();
    let executable = fields::path_field(screen, RunField::ExecutablePath, focus, window, cx);
    let proton_select = fields::proton_field(screen, focus, window, cx);
    let proton_path = fields::path_field(screen, RunField::ProtonPath, focus, window, cx);
    let prefix = fields::path_field(screen, RunField::PrefixPath, focus, window, cx);
    let working = fields::path_field(screen, RunField::WorkingDirectory, focus, window, cx);
    let pipeline = pipeline_section(screen, &theme, focus, window, cx);
    let review = review_section(screen, &theme, focus, window, cx);
    let actions = action_row(screen, &theme, focus, window, cx);

    div()
        .id("install.scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .flex()
        .flex_col()
        .gap(theme.spacing(20.0))
        .p(theme.spacing(20.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(6.0))
                .child(
                    styles::text(&theme, TextRole::Eyebrow)
                        .apply(div())
                        .child("Run EXE/MSI"),
                )
                .child(
                    styles::text(&theme, TextRole::Muted)
                        .apply(div())
                        .child(HERO_COPY),
                ),
        )
        .child(section(&theme, "Executable", executable))
        .child(section(
            &theme,
            "Runtime",
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(14.0))
                .child(proton_select)
                .child(proton_path)
                .child(prefix)
                .child(working)
                .into_any_element(),
        ))
        .child(pipeline)
        .child(review)
        .child(actions)
        .into_any_element()
}

pub(super) fn section(theme: &Theme, title: &'static str, content: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .child(content)
        .into_any_element()
}

fn pipeline_section(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (nodes, preview, detail_open, copy_status, prefix_unset, launching, overlays) = {
        let screen = screen.read(cx);
        let model = &screen.model;
        (
            derive_pipeline(
                LaunchMethod::ProtonRun,
                None,
                model.preview(),
                model.pipeline_phase(),
                &[PipelineNodeId::Trainer, PipelineNodeId::Optimizations],
            ),
            model.preview().map(detail::DetailModel::new),
            screen.detail_open,
            screen.copy_status.clone(),
            model.form().prefix_path.trim().is_empty(),
            model.is_running(),
            screen.overlays.clone(),
        )
    };
    let pulse = pipeline::motion::pulse(theme, launching, cx);
    let diagram = pipeline::pipeline_recorded(theme, &nodes, pulse, Some(&overlays), None, cx);
    let weak = screen.downgrade();
    let toggle = detail::toggle(theme, preview.as_ref(), detail_open, |face, enabled| {
        Focusable::new(
            format!("{FOCUS_PREFIX}pipeline.detail"),
            Zone::Content,
            A11y::new(Role::Button, "Pipeline details").expanded(detail_open),
            face,
        )
        .disabled(!enabled)
        .on_activate(move |_, cx| {
            weak.update(cx, InstallScreen::toggle_detail).ok();
        })
        .build(focus, window, cx)
    });
    let mut body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(diagram)
        .children(prefix_unset.then(|| {
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(PREFIX_PREVIEW_HINT)
        }))
        .child(toggle);
    if detail_open {
        if let Some(preview) = preview.as_ref() {
            body = body.child(detail::panel(
                theme,
                preview,
                copy_status.as_deref(),
                |index, face| {
                    let weak = screen.downgrade();
                    Focusable::new(
                        format!("{FOCUS_PREFIX}pipeline.copy.{index}"),
                        Zone::Content,
                        A11y::new(
                            Role::Button,
                            format!("Copy environment group {}", index + 1),
                        ),
                        face,
                    )
                    .on_activate(move |_, cx| {
                        weak.update(cx, |screen, cx| screen.copy_group(index, cx))
                            .ok();
                    })
                    .build(focus, window, cx)
                },
            ));
        }
    }
    section(theme, "Launch pipeline", body.into_any_element())
}

fn review_section(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (
        error,
        general_error,
        status,
        hint,
        log_path,
        resolved_prefix,
        log_visible,
        has_output,
        can_cancel,
    ) = {
        let model = &screen.read(cx).model;
        (
            model.error().map(str::to_owned),
            model.general_error().map(str::to_owned),
            model.status_text(),
            model.hint_text(),
            model.log_path().map(str::to_owned),
            model.resolved_prefix_path().map(str::to_owned),
            model.log_visible(),
            model.has_output(),
            model.can_cancel(),
        )
    };
    let mut body = div().flex().flex_col().gap(theme.spacing(10.0));
    for (index, message) in [error, general_error].into_iter().flatten().enumerate() {
        let id = format!("install.run-error.{index}");
        body = body.child(
            Region::Alert.named(
                styles::text(theme, TextRole::Body)
                    .apply(div().id(id))
                    .text_color(theme.color(ColorToken::Danger))
                    .child(message.clone()),
                message,
                cx,
            ),
        );
    }
    if !status.is_empty() {
        body = body.child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(status),
        );
    }
    if !hint.is_empty() {
        body = body.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(hint),
        );
    }
    for (label, value) in [
        ("Run log path", log_path),
        ("Resolved prefix path", resolved_prefix),
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.spacing(12.0))
                    .child(
                        styles::text(theme, TextRole::Caption)
                            .apply(div())
                            .min_w(theme.spacing(150.0))
                            .child(label),
                    )
                    .child(
                        styles::text(theme, TextRole::Mono)
                            .apply(div())
                            .child(one_line(&value, 300)),
                    ),
            );
        }
    }
    if log_visible {
        let log = screen.read(cx).log.clone();
        let clipboard = screen.read(cx).host.clipboard.clone();
        let mut output = div().flex().flex_col().gap(theme.spacing(6.0)).child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child("Run output"),
        );
        if !has_output {
            output = output.child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child("Waiting for output..."),
            );
        }
        output = output.child(
            div().h(theme.spacing(320.0)).child(
                LogView::new(format!("{FOCUS_PREFIX}run.log"), "Run output", &log)
                    .on_copy(move |text, _, cx| clipboard.write_text(&text, cx))
                    .build(focus, window, cx),
            ),
        );
        body = body.child(output);
    }
    if can_cancel {
        body = body.child(
            Region::Status.named(
                styles::text(theme, TextRole::Muted)
                    .apply(div().id("install.running-warning"))
                    .child(CANCEL_STOP_WARNING),
                CANCEL_STOP_WARNING,
                cx,
            ),
        );
    }
    styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .p(theme.spacing(16.0))
        .child(body)
        .into_any_element()
}

fn action_button(
    screen: &Entity<InstallScreen>,
    id: &'static str,
    label: String,
    variant: ButtonVariant,
    enabled: bool,
    intent: RunIntent,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let face = styles::button(&theme, variant, ButtonSize::Regular)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.clone());
    let weak = screen.downgrade();
    let a11y = A11y::new(Role::Button, label);
    let a11y = if enabled && matches!(&intent, RunIntent::Cancel | RunIntent::Stop) {
        a11y.description(CANCEL_STOP_WARNING)
    } else {
        a11y
    };
    Focusable::new(format!("{FOCUS_PREFIX}{id}"), Zone::Content, a11y, face)
        .disabled(!enabled)
        .on_activate(move |_, cx| {
            weak.update(cx, |screen, cx| screen.send(intent.clone(), cx))
                .ok();
        })
        .build(focus, window, cx)
}

fn action_row(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (action_label, can_start, can_cancel, can_stop, stage, stage_label) = {
        let model = &screen.read(cx).model;
        (
            model.action_label(),
            model.can_start(),
            model.can_cancel(),
            model.can_stop(),
            model.stage(),
            model.stage_label(),
        )
    };
    let run = action_button(
        screen,
        "run",
        action_label.to_owned(),
        ButtonVariant::Primary,
        can_start,
        RunIntent::RunPressed,
        focus,
        window,
        cx,
    );
    let cancel = action_button(
        screen,
        "cancel",
        "Cancel".to_owned(),
        ButtonVariant::Secondary,
        can_cancel,
        RunIntent::Cancel,
        focus,
        window,
        cx,
    );
    let stop = action_button(
        screen,
        "stop",
        "Stop".to_owned(),
        ButtonVariant::Danger,
        can_stop,
        RunIntent::Stop,
        focus,
        window,
        cx,
    );
    let reset = action_button(
        screen,
        "reset",
        "Reset".to_owned(),
        ButtonVariant::Secondary,
        true,
        RunIntent::Reset,
        focus,
        window,
        cx,
    );
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(run)
        .child(cancel)
        .child(stop)
        .child(reset)
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(if stage == RunStage::Failed {
                    theme.color(ColorToken::Danger)
                } else {
                    theme.color(ColorToken::TextSubtle)
                })
                .child(stage_label),
        )
        .into_any_element()
}
