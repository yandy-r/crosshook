//! The Install form's launch rows: the launch preset picker (Classic
//! `WizardPresetPicker`) and the custom environment variables table
//! (Classic `CustomEnvironmentVariablesSection`, `idPrefix="install-env"`).
//! Both edit [`LaunchDraftModel`]; the review stamps its launch fields on
//! the saved profile. The rows are the shared [`launch_draft_rows`].

use crosshook_view_model::profile::launch_draft::{
    LaunchDraftEffect, LaunchDraftIntent, LaunchDraftModel, PRESET_SECTION_TITLE,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{KeyValueRow, KeyValueTableState};
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, App, Context, Entity, Window};

use super::render::section;
use super::InstallScreen;
use crate::bridge::call;
pub(super) use crate::screens::launch_draft_rows::ENV_TITLE;
use crate::screens::launch_draft_rows::{self, edit_intents};

/// Focus id of the preset select.
pub(super) const PRESET_ID: &str = "install.game.preset";
/// Focus id of the env table (cells `…env.<row>.key|value|remove`, `…env.add`).
pub(super) const ENV_ID: &str = "install.game.env";

impl InstallScreen {
    /// Reduces a launch-draft intent and runs its effects.
    pub(super) fn send_launch(&mut self, intent: LaunchDraftIntent, cx: &mut Context<Self>) {
        let before = self.install.launch.launch().clone();
        let effects = self.install.launch.reduce(intent);
        if *self.install.launch.launch() != before {
            self.install
                .review
                .launch_edited(self.install.launch.launch());
        }
        for effect in effects {
            match effect {
                LaunchDraftEffect::LoadBundledPresets => {
                    let work = self.host.install.bundled_presets();
                    call(cx, work, |screen, result, cx| {
                        screen.send_launch(LaunchDraftIntent::BundledLoaded(result), cx);
                    })
                    .detach();
                }
            }
        }
        cx.notify();
    }

    /// The launch draft (tests and the review).
    pub fn install_launch(&self) -> &LaunchDraftModel {
        &self.install.launch
    }

    fn env_rows_changed(&mut self, rows: Vec<KeyValueRow>, cx: &mut Context<Self>) {
        let intents = edit_intents(self.install.launch.env(), &rows);
        for intent in intents {
            self.send_launch(LaunchDraftIntent::Env(intent), cx);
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
    let weak = screen.downgrade();
    launch_draft_rows::preset_field(
        PRESET_ID,
        &state,
        &menu,
        help,
        menu.is_empty(),
        move |value, _, cx| {
            weak.update(cx, |screen, cx| {
                screen.send_launch(LaunchDraftIntent::ChoosePreset(value), cx);
            })
            .ok();
        },
        focus,
        window,
        cx,
    )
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
    let env = screen.read(cx).install.launch.env().clone();
    let weak = screen.downgrade();
    launch_draft_rows::env_table(
        id,
        state,
        &env,
        zone,
        false,
        move |rows: Vec<KeyValueRow>, _: &mut Window, cx: &mut App| {
            weak.update(cx, |screen, cx| screen.env_rows_changed(rows, cx))
                .ok();
        },
        theme,
        focus,
        window,
        cx,
    )
}
