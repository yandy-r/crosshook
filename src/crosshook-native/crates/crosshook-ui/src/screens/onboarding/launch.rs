//! The Review stage's launch rows (YAN-2816): the bundled preset picker and the custom
//! environment variables, edited on the unsaved profile as Classic's create mode does
//! (`OnboardingReviewStageBody.tsx`: `WizardPresetPicker`, then
//! `CustomEnvironmentVariablesSection` with `idPrefix="onboarding-wizard"`).
//!
//! The state is the view-model's launch draft (`OnboardingWizard::launch`); the rows are the
//! shared [`launch_draft_rows`] the Install form draws too, registered in the modal's scope so
//! they sit under its focus trap and in its body section for LB/RB. The picker is locked while
//! nothing is listed or a save runs. Save hands the draft to the editor
//! (`EditorIntent::SaveWithLaunch`), which stamps it on the new profile before
//! `ProfileWriter::create`.

use std::rc::Rc;

use crosshook_view_model::launch::options::{EnvironmentDraft, PresetMenu};
use crosshook_view_model::onboarding::OnboardingIntent;
use crosshook_view_model::profile::launch_draft::{LaunchDraftIntent, PRESET_SECTION_TITLE};
use crosshook_widgets::focus::{FocusLayer, ModalZone, Zone};
use crosshook_widgets::form::{KeyValueRow, KeyValueTableState, SelectState};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::OnboardingWizardView;
use crate::screens::launch_draft_rows::{self, edit_intents, ENV_TITLE};

/// Focus id of the preset select.
pub const PRESET_ID: &str = "onboarding.preset";
/// Focus id of the environment table (cells `…env.<row>.key|value|remove`, `…env.add`).
pub const ENV_ID: &str = "onboarding.env";

/// Sends a launch-draft edit to the wizard.
pub(super) type LaunchFn = Rc<dyn Fn(LaunchDraftIntent, &mut Window, &mut App)>;
/// Reports the environment table's rows after an edit.
pub(super) type EnvRowsFn = Rc<dyn Fn(Vec<KeyValueRow>, &mut Window, &mut App)>;

/// What the launch rows draw this frame, copied out of the wizard.
pub(super) struct Rows {
    pub menu: PresetMenu,
    pub help: &'static str,
    pub locked: bool,
    /// A save or dismiss runs: the table is locked too (its edits would be dropped).
    pub busy: bool,
    pub env: EnvironmentDraft,
    pub preset_state: Entity<SelectState>,
    pub env_state: Entity<KeyValueTableState>,
}

/// The widget states the launch rows keep across frames.
pub(super) struct WidgetStates {
    pub preset: Entity<SelectState>,
    pub env: Entity<KeyValueTableState>,
}

impl WidgetStates {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            preset: cx.new(|_| SelectState::new()),
            env: cx.new(|cx| KeyValueTableState::new(window, cx)),
        }
    }
}

impl OnboardingWizardView {
    /// This frame's launch rows.
    pub(super) fn launch_rows(&self) -> Rows {
        let launch = self.vm.launch();
        Rows {
            menu: launch.preset_menu(),
            help: launch.preset_help(),
            locked: self.vm.preset_locked(),
            busy: self.vm.is_busy(),
            env: launch.env().clone(),
            preset_state: self.launch_widgets.preset.clone(),
            env_state: self.launch_widgets.env.clone(),
        }
    }

    /// Reduces a launch-draft edit through the wizard.
    pub(super) fn send_launch(&mut self, intent: LaunchDraftIntent, cx: &mut Context<Self>) {
        self.send(OnboardingIntent::Launch(intent), cx);
    }

    /// The environment table reported its rows after an edit: one intent per changed cell,
    /// against the rows the draft holds now.
    pub(super) fn env_rows_changed(&mut self, rows: Vec<KeyValueRow>, cx: &mut Context<Self>) {
        for intent in edit_intents(self.vm.launch().env(), &rows) {
            self.send_launch(LaunchDraftIntent::Env(intent), cx);
        }
    }
}

/// The "Launch Preset" and "Custom Environment Variables" sections.
#[allow(clippy::too_many_arguments)]
pub(super) fn sections(
    rows: &Rows,
    on_launch: &LaunchFn,
    on_env_rows: &EnvRowsFn,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // The rows are page widgets: register them in this modal's scope, like the editor's form.
    focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| {
        let choose = on_launch.clone();
        let preset = launch_draft_rows::preset_field(
            PRESET_ID,
            &rows.preset_state,
            &rows.menu,
            rows.help,
            rows.locked,
            move |value, window, cx| choose(LaunchDraftIntent::ChoosePreset(value), window, cx),
            focus,
            window,
            cx,
        );
        let edited = on_env_rows.clone();
        let env = launch_draft_rows::env_table(
            ENV_ID,
            &rows.env_state,
            &rows.env,
            Zone::Content,
            rows.busy,
            move |rows, window, cx| edited(rows, window, cx),
            theme,
            focus,
            window,
            cx,
        );
        div()
            .debug_selector(|| "onboarding.launch".into())
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .child(section(theme, PRESET_SECTION_TITLE, preset))
            .child(section(theme, ENV_TITLE, env))
            .into_any_element()
    })
}

fn section(theme: &Theme, title: &'static str, body: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .child(body)
        .into_any_element()
}
