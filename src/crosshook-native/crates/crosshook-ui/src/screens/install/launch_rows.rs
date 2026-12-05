//! The Install form's launch rows: the launch preset picker (Classic
//! `WizardPresetPicker`) and the custom environment variables table
//! (Classic `CustomEnvironmentVariablesSection`, `idPrefix="install-env"`).
//! Both edit [`InstallLaunchModel`]; the review stamps its launch fields on
//! the saved profile. The env table reuses the Launch page's table glue.

use crosshook_view_model::install::launch_draft::{
    InstallLaunchEffect, InstallLaunchIntent, InstallLaunchModel, PRESET_LABEL,
    PRESET_SECTION_TITLE,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{
    Field, KeyValueRow, KeyValueTable, KeyValueTableState, Select, SelectOption,
};
use crosshook_widgets::parts::text_line;
use crosshook_widgets::theme::styles::TextRole;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Context, Entity, IntoElement as _, ParentElement as _, Styled as _,
    Window,
};

use super::render::section;
use super::InstallScreen;
use crate::bridge::call;
use crate::screens::env_rows::{cell_errors, diff_intents, table_rows};

/// Focus id of the preset select.
pub(super) const PRESET_ID: &str = "install.game.preset";
/// Focus id of the env table (cells `…env.<row>.key|value|remove`, `…env.add`).
pub(super) const ENV_ID: &str = "install.game.env";
/// Classic's env section title.
pub(super) const ENV_TITLE: &str = "Custom Environment Variables";
/// Classic's precedence note above the table.
const ENV_HELP: &str =
    "Custom variables override built-in launch optimization variables when keys conflict.";

impl InstallScreen {
    /// Reduces a launch-draft intent and runs its effects.
    pub(super) fn send_launch(&mut self, intent: InstallLaunchIntent, cx: &mut Context<Self>) {
        let before = self.install.launch.launch().clone();
        let effects = self.install.launch.reduce(intent);
        if *self.install.launch.launch() != before {
            self.install
                .review
                .launch_edited(self.install.launch.launch());
        }
        for effect in effects {
            match effect {
                InstallLaunchEffect::LoadBundledPresets => {
                    let work = self.host.install.bundled_presets();
                    call(cx, work, |screen, result, cx| {
                        screen.send_launch(InstallLaunchIntent::BundledLoaded(result), cx);
                    })
                    .detach();
                }
            }
        }
        cx.notify();
    }

    /// The launch draft (tests and the review).
    pub fn install_launch(&self) -> &InstallLaunchModel {
        &self.install.launch
    }

    fn env_rows_changed(&mut self, rows: Vec<KeyValueRow>, cx: &mut Context<Self>) {
        let intents = diff_intents(&self.install.launch.env().rows, &rows);
        for intent in intents {
            self.send_launch(InstallLaunchIntent::Env(intent), cx);
        }
    }
}

/// The "Launch Preset" and "Custom Environment Variables" sections.
pub(super) fn sections(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> [AnyElement; 2] {
    [
        section(
            theme,
            PRESET_SECTION_TITLE,
            preset(screen, focus, window, cx),
        ),
        section(
            theme,
            ENV_TITLE,
            env_table(screen, theme, focus, window, cx),
        ),
    ]
}

/// The preset select with its help (Classic's "Launch Preset" block). The
/// select is disabled when no preset is listed.
fn preset(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (menu, help, state) = {
        let screen = screen.read(cx);
        let launch = &screen.install.launch;
        (
            launch.preset_menu(),
            launch.preset_help(),
            screen.install.preset_select.clone(),
        )
    };
    let options: Vec<SelectOption<String>> = menu
        .flat_options()
        .into_iter()
        .map(|(value, label)| SelectOption::new(value, label))
        .collect();
    let weak = screen.downgrade();
    let select = Select::new(PRESET_ID, &state, options, menu.value.as_ref())
        .label(PRESET_LABEL)
        .disabled(menu.is_empty())
        .on_change(move |value: &String, _, cx| {
            let value = value.clone();
            weak.update(cx, |screen, cx| {
                screen.send_launch(InstallLaunchIntent::ChoosePreset(value), cx);
            })
            .ok();
        })
        .build(focus, window, cx);
    Field::new(PRESET_ID, PRESET_LABEL)
        .help(help)
        .child(select)
        .into_any_element()
}

/// The custom environment variables table with Classic's per-row errors.
fn env_table(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = screen.read(cx).install.env_table.clone();
    env_table_with(
        screen,
        ENV_ID,
        &state,
        Zone::Content,
        theme,
        focus,
        window,
        cx,
    )
}

/// The launch draft's environment table under focus id `id`, drawn with
/// its own widget `state` (the page and the review each draw one table over
/// the same draft).
#[allow(clippy::too_many_arguments)]
pub(super) fn env_table_with(
    screen: &Entity<InstallScreen>,
    id: &str,
    state: &Entity<KeyValueTableState>,
    zone: Zone,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (rows, errors) = {
        let env = screen.read(cx).install.launch.env();
        (env.rows.clone(), env.row_errors())
    };
    let weak = screen.downgrade();
    let table = KeyValueTable::new(id.to_owned(), state, &table_rows(&rows))
        .label(ENV_TITLE)
        .key_placeholder("DXVK_HUD")
        .value_placeholder("1")
        .key_label("Key")
        .value_label("Value")
        .remove_label("Remove this environment variable row")
        .cell_errors(cell_errors(&rows, &errors))
        .on_change(
            move |rows: Vec<KeyValueRow>, _: &mut Window, cx: &mut App| {
                weak.update(cx, |screen, cx| screen.env_rows_changed(rows, cx))
                    .ok();
            },
        )
        .zone(zone)
        .build(focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(text_line(theme, TextRole::Muted, ENV_HELP))
        .child(table)
        .into_any_element()
}
