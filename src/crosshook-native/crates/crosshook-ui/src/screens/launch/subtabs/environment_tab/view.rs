//! The Environment sub-tab's body (see `super`): the custom environment
//! variables section with the key/value table, its per-row alerts, and the
//! Trainer tab's inline conflict choice when the host attached no overlays.
//!
//! Parity oracle: React `EnvironmentTabContent.tsx` and
//! `CustomEnvironmentVariablesSection.tsx`. The ProtonDB guidance panel is
//! deferred to part 2 of YAN-885.

use crosshook_view_model::launch::options::{EnvRowError, EnvVarRow};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{CellErrors, KeyValueBlur, KeyValueRow, KeyValueTable};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window,
};

use super::EnvironmentTab;
use crate::screens::launch::subtabs::section::{alert_line, status_line, text_line, Section};

/// Focus id prefix of the Environment tab's controls; the table is
/// `launch.options.environment.vars` (its cells `…vars.<row>.key` / `.value`).
pub const PREFIX: &str = "launch.options.environment";
const TABLE_ID: &str = "launch.options.environment.vars";

/// Classic's help text above the table.
pub const HELP: &str =
    "Custom variables override built-in launch optimization variables when keys conflict.";

/// The rows of `draft` as the table draws them.
pub(crate) fn table_rows(rows: &[EnvVarRow]) -> Vec<KeyValueRow> {
    rows.iter()
        .map(|row| KeyValueRow::new(row.key.clone(), row.value.clone()))
        .collect()
}

/// Classic's `aria-invalid` and its one alert per row: every row error marks
/// the key input, except a NUL in the value, which marks the value input.
pub(crate) fn cell_errors(errors: &[Option<EnvRowError>]) -> Vec<CellErrors> {
    errors
        .iter()
        .map(|error| match error {
            None => CellErrors::default(),
            Some(EnvRowError::ValueNul) => CellErrors {
                key: None,
                value: Some(EnvRowError::ValueNul.message().to_owned().into()),
            },
            Some(error) => CellErrors {
                key: Some(error.message().to_owned().into()),
                value: None,
            },
        })
        .collect()
}

/// The Environment tab's section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<EnvironmentTab>,
    chip: Option<AnyElement>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let table = tab.update(cx, |tab, cx| tab.table_state(window, cx));
    let (rows, errors, has_draft, loading, load_error, conflict, has_overlays) = {
        let state = tab.read(cx);
        let (rows, errors) = match state.draft() {
            Some(draft) => (table_rows(&draft.rows), cell_errors(&draft.row_errors())),
            None => (Vec::new(), Vec::new()),
        };
        (
            rows,
            errors,
            state.draft().is_some(),
            state.is_loading(),
            state.load_error().map(str::to_owned),
            state.conflict(),
            state.has_overlays(),
        )
    };
    let weak = tab.downgrade();
    let mut section = Section::new(
        "launch.options.environment.section",
        "Environment",
        "Custom Environment Variables",
    )
    .actions(chip)
    .body(text_line(theme, TextRole::Muted, HELP).into_any_element());
    if let Some(error) = &load_error {
        section = section.body(alert_line(
            theme,
            "launch.options.environment.error",
            &format!("Custom environment variables could not be loaded: {error}"),
        ));
    }
    if has_draft {
        if rows.is_empty() {
            section = section.body(
                text_line(
                    theme,
                    TextRole::Muted,
                    "No custom variables configured for this profile.",
                )
                .into_any_element(),
            );
        }
        // Classic always offers "Add variable", also under the empty message.
        {
            let on_change = {
                let weak = weak.clone();
                move |rows: Vec<KeyValueRow>, _: &mut Window, cx: &mut App| {
                    weak.update(cx, |tab, cx| tab.rows_changed(rows, cx)).ok();
                }
            };
            let on_blur = {
                let weak = weak.clone();
                move |blur: KeyValueBlur, _: &mut Window, cx: &mut App| {
                    weak.update(cx, |tab, cx| tab.cell_blurred(blur, cx)).ok();
                }
            };
            section = section.body(
                KeyValueTable::new(TABLE_ID, &table, &rows)
                    .label("Custom environment variables")
                    .key_placeholder("DXVK_HUD")
                    .value_placeholder("1")
                    .key_label("Key")
                    .value_label("Value")
                    .remove_label("Remove this environment variable row")
                    .cell_errors(errors)
                    .on_change(on_change)
                    .on_blur(on_blur)
                    .zone(Zone::Content)
                    .build(focus, window, cx),
            );
        }
    } else if loading {
        section = section.body(status_line(
            theme,
            "launch.options.environment.loading",
            "Loading environment variables…",
        ));
    }
    if conflict && !has_overlays {
        section = section.body(inline_conflict(theme, &weak, focus, window, cx));
    }
    section.build(theme)
}

/// The Trainer tab's conflict choice, for a host without overlays.
fn inline_conflict(
    theme: &Theme,
    weak: &gpui::WeakEntity<EnvironmentTab>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let keep = {
        let weak = weak.clone();
        button(
            theme,
            FocusId::new(format!("{PREFIX}.conflict.keep")),
            "Keep my changes",
            ButtonVariant::Primary,
            move |_, cx| {
                weak.update(cx, |tab, cx| tab.resolve_conflict(true, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        )
    };
    let reload = {
        let weak = weak.clone();
        button(
            theme,
            FocusId::new(format!("{PREFIX}.conflict.reload")),
            "Reload from disk",
            ButtonVariant::Secondary,
            move |_, cx| {
                weak.update(cx, |tab, cx| tab.resolve_conflict(false, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .debug_selector(|| "launch.options.environment.conflict".into())
        .child(text_line(theme, TextRole::Heading, "Profile changed on disk"))
        .child(text_line(
            theme,
            TextRole::Muted,
            "This profile changed outside CrossHook while you edited its environment variables. Keep your changes or reload the file.",
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .child(keep)
                .child(reload),
        )
        .into_any_element()
}

/// A compact button registered with the focus layer.
fn button(
    theme: &Theme,
    id: FocusId,
    label: &str,
    variant: ButtonVariant,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = styles::button(theme, variant, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .child(label.to_owned());
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label.to_owned()),
        face,
    )
    .on_activate(on_activate)
    .build(focus, window, cx)
}
