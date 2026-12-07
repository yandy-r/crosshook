//! The two launch rows of a profile's first save (Classic `WizardPresetPicker` and
//! `CustomEnvironmentVariablesSection`), drawn over a
//! [`LaunchDraftModel`](crosshook_view_model::profile::launch_draft::LaunchDraftModel) by every
//! host that edits one: the Install form, its review, and the onboarding wizard's Review stage.
//! Each host keeps its own widget states and sends the edits to its own model; the rows only
//! take plain data and report intent.

use crosshook_view_model::launch::options::{
    EnvDraftIntent, EnvVarRow, EnvironmentDraft, PresetMenu,
};
use crosshook_view_model::profile::launch_draft::PRESET_LABEL;
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{
    Field, KeyValueRow, KeyValueTable, KeyValueTableState, Select, SelectOption, SelectState,
};
use crosshook_widgets::parts::text_line;
use crosshook_widgets::theme::styles::TextRole;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use crate::screens::env_rows::{cell_errors, diff_intents, table_rows};

/// Classic's env section title.
pub(crate) const ENV_TITLE: &str = "Custom Environment Variables";
/// Classic's precedence note above the table (also the inputs' description).
pub(crate) const ENV_HELP: &str =
    "Custom variables override built-in launch optimization variables when keys conflict.";

/// The preset select under its "Preset" label and `help`, which also describes the select to a
/// screen reader (Classic's `aria-labelledby` help). `disabled` locks it (nothing listed, or
/// the host is busy); `on_choose` gets the picked select value.
#[allow(clippy::too_many_arguments)]
pub(crate) fn preset_field(
    id: &str,
    state: &Entity<SelectState>,
    menu: &PresetMenu,
    help: &'static str,
    disabled: bool,
    on_choose: impl Fn(String, &mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let options: Vec<SelectOption<String>> = menu
        .flat_options()
        .into_iter()
        .map(|(value, label)| SelectOption::new(value, label))
        .collect();
    let select = Select::new(id.to_owned(), state, options, menu.value.as_ref())
        .label(PRESET_LABEL)
        .description(help)
        .disabled(disabled)
        .on_change(move |value: &String, window, cx| on_choose(value.clone(), window, cx))
        .build(focus, window, cx);
    Field::new(id.to_owned(), PRESET_LABEL)
        .help(help)
        .child(select)
        .into_any_element()
}

/// The custom environment variables table under Classic's precedence note, with Classic's
/// per-row errors. `on_rows` gets the table's rows after each edit; the host turns them into
/// its draft's intents against the rows it holds then ([`edit_intents`]), not the rows drawn.
/// `disabled` locks every cell (the host is busy saving), so typing is never dropped.
#[allow(clippy::too_many_arguments)]
pub(crate) fn env_table(
    id: &str,
    state: &Entity<KeyValueTableState>,
    env: &EnvironmentDraft,
    zone: Zone,
    disabled: bool,
    on_rows: impl Fn(Vec<KeyValueRow>, &mut Window, &mut App) + 'static,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let rows: &[EnvVarRow] = &env.rows;
    let errors = env.row_errors();
    let table = KeyValueTable::new(id.to_owned(), state, &table_rows(rows))
        .label(ENV_TITLE)
        .description(ENV_HELP)
        .key_placeholder("DXVK_HUD")
        .value_placeholder("1")
        .key_label("Key")
        .value_label("Value")
        .remove_label("Remove this environment variable row")
        .cell_errors(cell_errors(rows, &errors))
        .on_change(
            move |after: Vec<KeyValueRow>, window: &mut Window, cx: &mut App| {
                on_rows(after, window, cx);
            },
        )
        .zone(zone)
        .disabled(disabled)
        .build(focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(text_line(theme, TextRole::Muted, ENV_HELP))
        .child(table)
        .into_any_element()
}

/// The draft intents that turn `env`'s rows into the table's reported `rows`.
pub(crate) fn edit_intents(env: &EnvironmentDraft, rows: &[KeyValueRow]) -> Vec<EnvDraftIntent> {
    diff_intents(&env.rows, rows)
}
