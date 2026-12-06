//! Selection rows for the Lutris modal: importable checkboxes, Select All,
//! diagnostics and the non-importable list.

use crosshook_view_model::install::{
    LutrisImportEntry, LutrisImportIntent, LutrisImportModel, LutrisSelection,
};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, WeakEntity, Window,
};

use super::lutris_modal::SELECT_ALL;
use super::InstallScreen;

pub(super) fn selection(
    weak: &WeakEntity<InstallScreen>,
    model: &LutrisImportModel,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let mut out = div().flex().flex_col().gap(theme.spacing(10.0));
    if let Some(error) = model.error() {
        let error = one_line(error, 240);
        out = out.child(
            Region::Alert.named(
                div().id("install.lutris.import-error").child(
                    styles::text(&theme, TextRole::Body)
                        .apply(div())
                        .text_color(theme.color(ColorToken::Danger))
                        .child(error.clone()),
                ),
                error,
                cx,
            ),
        );
    }
    for diagnostic in model.diagnostics() {
        out = out.child(
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(one_line(diagnostic, 240)),
        );
    }
    if model.importable_count() > 0 {
        let selection = model.selection();
        let select_all = checkbox(
            weak,
            mcx,
            focus,
            window,
            cx,
            SELECT_ALL,
            "Select all importable Lutris games".to_owned(),
            selection == LutrisSelection::All,
            selection == LutrisSelection::Partial,
            true,
            LutrisImportIntent::ToggleSelectAll,
        );
        out = out.child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(select_all)
                .child(format!("Select All ({})", model.importable_count())),
        );
        for &index in model.importable_indices() {
            let Some(entry) = model.entries().get(index) else {
                continue;
            };
            out = out.child(importable_row(
                weak, model, index, entry, mcx, focus, window, cx,
            ));
        }
    }
    if !model.skipped_indices().is_empty() {
        out = out.child(
            styles::text(&theme, TextRole::Heading)
                .apply(div())
                .child(format!(
                    "Not importable ({})",
                    model.skipped_indices().len()
                )),
        );
        for &index in model.skipped_indices() {
            let Some(entry) = model.entries().get(index) else {
                continue;
            };
            out = out.child(skipped_row(&theme, entry));
        }
    }
    if let Some(empty) = model.empty_list_message() {
        out = out.child(
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(empty),
        );
    }
    out.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn importable_row(
    weak: &WeakEntity<InstallScreen>,
    model: &LutrisImportModel,
    index: usize,
    entry: &LutrisImportEntry,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let checked = model.is_selected(index);
    let enabled = model.can_toggle(index);
    let checkbox = checkbox(
        weak,
        mcx,
        focus,
        window,
        cx,
        &format!("row.{index}"),
        format!("Import {}", entry.game_name),
        checked,
        false,
        enabled,
        LutrisImportIntent::SetRowChecked {
            index,
            checked: !checked,
        },
    );
    let mut details = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(one_line(&entry.game_name, 120)),
        )
        .child(
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(one_line(&entry.subtitle(), 200)),
        )
        .child(
            styles::text(&theme, TextRole::Caption)
                .apply(div())
                .child(one_line(&entry.mapped_summary(), 260)),
        );
    if !entry.warnings.is_empty() {
        details = details.child(
            styles::text(&theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(ColorToken::Warning))
                .child(one_line(&entry.warnings_text(), 260)),
        );
    }
    div()
        .flex()
        .items_start()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(checkbox)
        .child(details)
        .into_any_element()
}

fn skipped_row(theme: &Theme, entry: &LutrisImportEntry) -> AnyElement {
    let mut row = div().flex().flex_col().gap(theme.spacing(4.0)).child(
        div()
            .flex()
            .gap(theme.spacing(8.0))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(one_line(&entry.game_name, 120)),
            )
            .child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child(one_line(&entry.runner, 80)),
            ),
    );
    if !entry.warnings.is_empty() {
        row = row.child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(ColorToken::Warning))
                .child(one_line(&entry.warnings_text(), 260)),
        );
    }
    row.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn checkbox(
    weak: &WeakEntity<InstallScreen>,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    suffix: &str,
    name: String,
    checked: bool,
    partial: bool,
    enabled: bool,
    intent: LutrisImportIntent,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let mark = if checked {
        "✓"
    } else if partial {
        "−"
    } else {
        ""
    };
    let face = div()
        .flex()
        .items_center()
        .justify_center()
        .size(theme.length(LengthToken::TouchTargetMin))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(theme.scaled(20.0))
                .rounded(theme.scaled(4.0))
                .border(theme.scaled(2.0))
                .border_color(theme.color(ColorToken::BorderStrong))
                .when(checked || partial, |face| {
                    face.bg(theme.color(ColorToken::Accent))
                        .border_color(theme.color(ColorToken::Accent))
                })
                .child(mark),
        );
    let weak = weak.clone();
    let mut a11y = A11y::new(Role::Checkbox, name).checked(checked);
    if partial {
        a11y = a11y.description("Some importable games are selected");
    }
    mcx.focusable(suffix, a11y, face)
        .disabled(!enabled)
        .on_activate(move |_, cx| {
            weak.update(cx, |screen, cx| {
                screen.send_lutris(intent.clone(), cx);
            })
            .ok();
        })
        .build(focus, window, cx)
}
