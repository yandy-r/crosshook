//! The modal's callbacks: what each button does and what the review stage's actions reach.

use std::rc::Rc;

use crosshook_view_model::onboarding::{
    all_satisfied, required_fields, OnboardingIntent, OnboardingStage,
};
use crosshook_view_model::profile::editor::{OpenTarget, ProfileField};
use crosshook_widgets::overlay::Overlays;
use gpui::{App, Context, Entity, Window};

use super::footer;
use super::review;
use super::OnboardingWizardView;

/// The review stage's services and callbacks.
pub(super) fn env(
    wizard: &Entity<OnboardingWizardView>,
    overlays: Overlays,
    cx: &App,
) -> review::Env {
    let view = wizard.read(cx);
    let retry = wizard.clone();
    let toggle = wizard.clone();
    let show = wizard.clone();
    let reload = wizard.clone();
    let dismiss = wizard.clone();
    let launch = wizard.clone();
    let env_rows = wizard.clone();
    review::Env {
        overlays,
        clipboard: view.clipboard.clone(),
        links: view.links.clone(),
        retry: Rc::new(move |_, cx| {
            retry.update(cx, |wizard, cx| {
                wizard.send(OnboardingIntent::RunChecks, cx);
            });
        }),
        toggle_help: Rc::new(move |index, id, _, cx| {
            toggle.update(cx, |wizard, cx| wizard.toggle_help(index, id, cx));
        }),
        retry_load: Rc::new(move |_, cx| {
            reload.update(cx, OnboardingWizardView::retry_load);
        }),
        show_field: Rc::new(move |field, _, cx| {
            show.update(cx, |wizard, cx| wizard.show_field(field, cx));
        }),
        dismiss: Rc::new(move |id, _, cx| {
            dismiss.update(cx, |wizard, cx| wizard.dismiss_reminder(id, cx));
        }),
        launch: Rc::new(move |intent, _, cx| {
            launch.update(cx, |wizard, cx| wizard.send_launch(intent, cx));
        }),
        env_rows: Rc::new(move |rows, _, cx| {
            env_rows.update(cx, |wizard, cx| wizard.env_rows_changed(rows, cx));
        }),
    }
}

/// What the buttons outside the footer's own state do.
pub(super) struct Actions {
    pub(super) skip: Rc<dyn Fn(&mut Window, &mut App)>,
    pub(super) footer: footer::Actions,
}

pub(super) fn actions(wizard: &Entity<OnboardingWizardView>) -> Actions {
    let on = |f: fn(&mut OnboardingWizardView, &mut Context<OnboardingWizardView>)| {
        let wizard = wizard.clone();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            wizard.update(cx, f);
        }) as Rc<dyn Fn(&mut Window, &mut App)>
    };
    Actions {
        skip: on(OnboardingWizardView::skip_requested),
        footer: footer::Actions {
            back: on(|wizard, cx| {
                let method = wizard.method(cx);
                wizard.send(OnboardingIntent::Back { method }, cx);
            }),
            run_checks: on(|wizard, cx| wizard.send(OnboardingIntent::RunChecks, cx)),
            next: on(|wizard, cx| {
                let method = wizard.method(cx);
                wizard.send(OnboardingIntent::Next { method }, cx);
            }),
            save: on(OnboardingWizardView::save_requested),
        },
    }
}

impl OnboardingWizardView {
    /// Save Profile: the view-model checks the name, the required fields and the busy state.
    pub(super) fn save_requested(&mut self, cx: &mut Context<Self>) {
        let model = self.model(cx);
        let ready = all_satisfied(&required_fields(model.draft(), model.method()));
        let intent = OnboardingIntent::Save {
            name: model.draft().identity.name.clone(),
            existing_names: model.profile_name_suggestions().to_vec(),
            ready,
        };
        self.send(intent, cx);
    }

    /// Opens the Install help of the tool drawn at `index`, or closes it when it is open.
    fn toggle_help(&mut self, index: usize, id: String, cx: &mut Context<Self>) {
        let open = self
            .expanded_tool
            .as_ref()
            .is_some_and(|(i, t)| *i == index && *t == id);
        self.expanded_tool = (!open).then_some((index, id));
        self.repaint(cx);
    }

    /// Opens the new profile in the editor again after it failed to open.
    pub(super) fn retry_load(&mut self, cx: &mut Context<Self>) {
        self.baseline = None;
        self.landing_pending = true;
        self.editor
            .update(cx, |editor, cx| editor.open(OpenTarget::New, cx));
        self.repaint(cx);
    }

    /// Shows `field`: moves to the stage that owns it and has the modal's next frame ask the
    /// layer to focus it once drawn. Does nothing when that stage cannot be shown (a save is
    /// running, or the field is a trainer field of a native launch).
    pub(super) fn show_field(&mut self, field: ProfileField, cx: &mut Context<Self>) {
        let stage = OnboardingStage::for_field(field);
        if self.vm.stage() != stage {
            let method = self.method(cx);
            self.send(OnboardingIntent::GoToStage { stage, method }, cx);
        }
        if self.vm.stage() == stage {
            self.wanted_focus = Some(field);
            self.repaint(cx);
        }
    }
}
