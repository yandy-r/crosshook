//! Lutris selection/progress/results modal (Classic `LutrisImportModal`).
//! Focus is trapped by the overlay layer; Close is one model intent and is
//! ignored while the uncancellable batch runs.

use crosshook_view_model::install::{
    LutrisImportIntent, LutrisImportModel, LutrisImportStage, LutrisProgressBar,
};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalCx, ModalSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, relative, AnyElement, App, Context, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};

use super::lutris_rows;
use super::InstallScreen;
use crate::screens::profiles::dialogs;

/// Dialog title.
pub const TITLE: &str = "Import from Lutris";
/// Select-all checkbox focus suffix.
pub const SELECT_ALL: &str = "select-all";
/// Confirm-import focus suffix.
pub const CONFIRM: &str = "import";
/// Cancel/Close focus suffix.
pub const CLOSE: &str = "close";

impl InstallScreen {
    /// Keeps the actual overlay aligned with the model after every intent,
    /// including a dismissal initiated by the overlay host itself.
    pub(super) fn sync_lutris_modal(&mut self, cx: &mut Context<Self>) {
        let open = self.lutris.model.modal_open();
        match (open, self.lutris.modal) {
            (true, None) => self.open_lutris_modal(cx),
            (false, Some(id)) => {
                self.lutris.modal = None;
                let overlays = self.overlays.clone();
                cx.defer(move |cx| overlays.close(id, cx));
            }
            _ => {}
        }
    }

    fn open_lutris_modal(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let dismiss = weak.clone();
        let request = weak.clone();
        let initial = match self.lutris.model.stage() {
            LutrisImportStage::Selecting if self.lutris.model.importable_count() > 0 => SELECT_ALL,
            _ => CLOSE,
        };
        let spec = ModalSpec::new(TITLE)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .width(820.0)
            .initial_focus(initial)
            .on_dismiss_request(move |_, _window, cx| {
                request
                    .update(cx, |screen, cx| {
                        screen.send_lutris(LutrisImportIntent::Close, cx);
                    })
                    .ok();
            })
            .on_dismiss(move |_, _, _, cx| {
                dismiss
                    .update(cx, |screen, cx| {
                        screen.lutris.modal = None;
                        screen.send_lutris(LutrisImportIntent::Close, cx);
                    })
                    .ok();
            });
        let opened = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| content(&weak, mcx, focus, window, cx),
            cx,
        );
        match opened {
            Some(id) => self.lutris.modal = Some(id),
            None if self.lutris.model.can_close() => {
                let weak = cx.weak_entity();
                cx.defer(move |cx| {
                    weak.update(cx, |screen, cx| {
                        screen.send_lutris(LutrisImportIntent::Close, cx);
                    })
                    .ok();
                });
            }
            None => {
                tracing::warn!(
                    "Lutris import modal could not reopen; the uncancellable batch is still running"
                );
            }
        }
    }
}

fn content(
    weak: &WeakEntity<InstallScreen>,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(screen) = weak.upgrade() else {
        return div().into_any_element();
    };
    let (model, scroll, focus_retry) = screen.read_with(cx, |screen, _| {
        (
            screen.lutris.model.clone(),
            screen.lutris.scroll.clone(),
            screen.lutris.results_focus_retry.clone(),
        )
    });
    let theme = Theme::global(cx).clone();
    let prefix = mcx.focus_id("").as_str().to_owned();
    focus.track_scroll_on_layer(&scroll, mcx.layer, move |id| {
        id.as_str().starts_with(&prefix)
    });
    let body = match model.stage() {
        LutrisImportStage::Importing => importing(&theme, &model, cx),
        LutrisImportStage::Results => results(&theme, &model, cx),
        _ => lutris_rows::selection(weak, &model, mcx, focus, window, cx),
    };
    let body = div()
        .id("install.lutris.rows")
        .max_h(theme.scaled(440.0))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .child(body);
    let close_label = if model.stage() == LutrisImportStage::Results {
        "Close"
    } else {
        "Cancel"
    };
    let close_weak = weak.clone();
    let close = dialogs::button(
        mcx,
        focus,
        CLOSE,
        close_label,
        ButtonVariant::Secondary,
        model.can_close(),
        move |_, cx| {
            close_weak
                .update(cx, |screen, cx| {
                    screen.send_lutris(LutrisImportIntent::Close, cx);
                })
                .ok();
        },
        window,
        cx,
    );
    let import_weak = weak.clone();
    let import = dialogs::button(
        mcx,
        focus,
        CONFIRM,
        &model.import_button_label(),
        ButtonVariant::Primary,
        model.can_import(),
        move |_, cx| {
            import_weak
                .update(cx, |screen, cx| {
                    screen.send_lutris(LutrisImportIntent::ConfirmImport, cx);
                })
                .ok();
        },
        window,
        cx,
    );
    let buttons = if model.stage() == LutrisImportStage::Results {
        vec![close]
    } else {
        vec![close, import]
    };
    if model.stage() == LutrisImportStage::Results && focus.zones().focused().is_none() {
        // Importing disables both footer buttons. Once Results draws Close,
        // explicitly leave that focusless state; ordinary frame repair does
        // not choose a replacement when the modal had no focused item.
        if !focus.focus(&mcx.focus_id(CLOSE), window, cx) && !focus_retry.replace(true) {
            // One deferred frame is enough for Close to join the registry.
            // Never refresh indefinitely if another modal blocks focus.
            window.defer(cx, |window, _| window.refresh());
        }
    }
    let mut title = TITLE.to_owned();
    if let Some(suffix) = model.title_suffix() {
        title.push(' ');
        title.push_str(&suffix);
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(&theme, TextRole::Eyebrow)
                .apply(div())
                .child("Migration"),
        )
        .child(
            styles::text(&theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .children(model.source_text().map(|source| {
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(one_line(&source, 240))
        }))
        .child(body)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}

fn importing(theme: &Theme, model: &LutrisImportModel, cx: &App) -> AnyElement {
    let progress = model.progress();
    let message = progress
        .and_then(|progress| progress.message.as_deref())
        .unwrap_or("Preparing the selected profiles…");
    let bar = model.progress_bar();
    let percent = match bar {
        LutrisProgressBar::Determinate(percent) => Some(percent),
        _ => None,
    };
    let fill = match bar {
        LutrisProgressBar::Hidden => 0.0,
        LutrisProgressBar::Indeterminate => 0.35,
        LutrisProgressBar::Determinate(percent) => f32::from(percent) / 100.0,
    };
    let importing = model.importing_text();
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .child(
            Region::Status.named(
                div()
                    .id("install.lutris.importing")
                    .child(importing.clone()),
                importing,
                cx,
            ),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(one_line(message, 200)),
        )
        .children((bar != LutrisProgressBar::Hidden).then(|| {
            div()
                .id("install.lutris.progress")
                .role(gpui::Role::ProgressIndicator)
                .aria_label("Importing profiles")
                .aria_value(
                    percent.map_or_else(|| "In progress".to_owned(), |value| format!("{value}%")),
                )
                .h(theme.scaled(8.0))
                .w_full()
                .rounded(theme.length(LengthToken::RadiusMd))
                .bg(theme.color(ColorToken::BorderMuted))
                .child(
                    div()
                        .h_full()
                        .w(relative(fill))
                        .rounded(theme.length(LengthToken::RadiusMd))
                        .bg(theme.color(ColorToken::Accent)),
                )
        }))
        .into_any_element()
}

fn failure_alert_id(index: usize) -> ElementId {
    ElementId::Name(format!("install.lutris.failure.{index}").into())
}

fn results(theme: &Theme, model: &LutrisImportModel, cx: &App) -> AnyElement {
    let Some(summary) = model.summary().cloned() else {
        return div().into_any_element();
    };
    let headline = format!("✓ {}", summary.headline);
    let result_label = [
        Some(headline.as_str()),
        summary.failed.as_deref(),
        summary.skipped.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(". ");
    let result = div()
        .id("install.lutris.results")
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(theme.color(ColorToken::Success))
                .child(headline),
        )
        .children(summary.failed.map(|failed| {
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(theme.color(ColorToken::Danger))
                .child(failed)
        }))
        .children(summary.skipped.map(|skipped| {
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(skipped)
        }));
    let mut out = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(Region::Status.named(result, result_label, cx));
    for (index, failure) in summary.failures.into_iter().enumerate() {
        let failure_text = one_line(&format!("{}: {}", failure.game_name, failure.error), 240);
        out = out.child(
            Region::Alert.named(
                div().id(failure_alert_id(index)).child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .text_color(theme.color(ColorToken::Danger))
                        .child(failure_text.clone()),
                ),
                failure_text,
                cx,
            ),
        );
    }
    out.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::failure_alert_id;

    #[test]
    fn every_failure_alert_has_a_distinct_element_id() {
        assert_ne!(failure_alert_id(0), failure_alert_id(1));
    }
}
