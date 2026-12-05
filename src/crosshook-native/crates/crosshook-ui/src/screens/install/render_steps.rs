//! The Install form's step sub-tabs (Classic `InstallGamePanel`): the strip
//! over [`InstallStep`], the selected step's header (`Step N`, title,
//! summary) and its fields. Only the selected step is drawn; steps never
//! gate each other, and the status card and actions stay below the steps.

use crosshook_view_model::install::{InstallField, InstallStep};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::parts::text_line;
use crosshook_widgets::theme::styles::TextRole;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Context, Entity, IntoElement as _, ParentElement as _, Styled as _,
    Window,
};

use super::render::section;
use super::render_install::{field, identity, runtime};
use super::InstallScreen;

/// Focus id prefix of the step strip (tabs `install.game.steps.<index>`).
pub(super) const STEPS_PREFIX: &str = "install.game.steps";

impl InstallScreen {
    /// The selected step, after the native fallback.
    pub fn install_step(&self) -> InstallStep {
        self.install.step.shown(&self.visible_steps())
    }

    /// Selects a step (runtime-only, no history entry).
    pub fn select_install_step(&mut self, step: InstallStep, cx: &mut Context<Self>) {
        if self.install.step != step {
            self.install.step = step;
            cx.notify();
        }
    }

    /// Fields that currently show a validation error, in form order.
    pub(super) fn install_field_errors(&self) -> Vec<InstallField> {
        InstallField::ALL
            .into_iter()
            .filter(|field| self.install.model.field_error(*field).is_some())
            .collect()
    }

    /// Selects the step of the first field error that `before` did not
    /// have, so an error on a hidden step is never invisible.
    pub(super) fn reveal_new_field_error(&mut self, before: &[InstallField]) {
        if let Some(field) = self
            .install_field_errors()
            .into_iter()
            .find(|field| !before.contains(field))
        {
            self.install.step = InstallStep::of(field);
        }
    }

    /// The required-field hint, naming the step that holds the first
    /// missing field when another step is shown.
    pub fn required_hint(&self) -> String {
        let required = self.install.model.required_fields();
        let mut hint = required.hint();
        if let Some(missing) = required.first_missing() {
            let step = InstallStep::of(missing.field);
            if step != self.install_step() {
                hint.push_str(&format!(" It is in the {} step.", step.label()));
            }
        }
        hint
    }

    fn visible_steps(&self) -> Vec<InstallStep> {
        InstallStep::visible(self.install.model.form().launch_method() == LaunchMethod::Native)
    }
}

/// The strip, then the selected step's header and fields.
pub(super) fn steps(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (visible, selected, method) = {
        let screen = screen.read(cx);
        (
            screen.visible_steps(),
            screen.install_step(),
            screen.install_model().form().launch_method(),
        )
    };
    let weak = screen.downgrade();
    let strip = TabStrip::new(
        STEPS_PREFIX,
        visible
            .iter()
            .map(|step| Tab::new(*step, step.label()))
            .collect(),
        selected,
    )
    .label("Install flow sections")
    .on_select(move |step: &InstallStep, _, cx| {
        weak.update(cx, |screen, cx| screen.select_install_step(*step, cx))
            .ok();
    })
    .build(focus, window, cx);
    let body = step_body(screen, selected, method, theme, focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .child(strip)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(10.0))
                .child(text_line(
                    theme,
                    TextRole::Eyebrow,
                    &selected.eyebrow(&visible),
                ))
                .child(text_line(theme, TextRole::Heading, selected.label()))
                .child(text_line(theme, TextRole::Muted, selected.summary()))
                .child(body),
        )
        .into_any_element()
}

fn step_body(
    screen: &Entity<InstallScreen>,
    step: InstallStep,
    method: LaunchMethod,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    match step {
        InstallStep::Identity => rows.push(identity(screen, focus, window, cx)),
        InstallStep::Runtime => {
            rows.push(runtime(screen, method, focus, window, cx));
            // Classic's Runtime section holds the working directory override.
            rows.push(field(
                screen,
                InstallField::WorkingDirectory,
                focus,
                window,
                cx,
            ));
        }
        InstallStep::Trainer => {
            rows.push(field(screen, InstallField::TrainerPath, focus, window, cx));
        }
        InstallStep::Media => {
            for each in [
                InstallField::CustomCoverArtPath,
                InstallField::CustomPortraitArtPath,
                InstallField::CustomBackgroundArtPath,
                InstallField::LauncherIconPath,
            ] {
                rows.push(field(screen, each, focus, window, cx));
            }
        }
        InstallStep::InstallerReview => {
            rows.push(section(
                theme,
                "Installer Media",
                field(screen, InstallField::InstallerPath, focus, window, cx),
            ));
            rows.extend(super::launch_rows::sections(
                screen, theme, focus, window, cx,
            ));
            // The final executable the review confirms (Classic's review
            // summary sits in this step).
            rows.push(field(
                screen,
                InstallField::InstalledGameExecutablePath,
                focus,
                window,
                cx,
            ));
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .children(rows)
        .into_any_element()
}
