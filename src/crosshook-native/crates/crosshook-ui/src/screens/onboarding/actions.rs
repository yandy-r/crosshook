//! The modal's callbacks: what each button does and what the review stage's actions reach.

use std::rc::Rc;

use crosshook_view_model::onboarding::{all_satisfied, required_fields, OnboardingIntent};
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
    review::Env {
        overlays,
        clipboard: view.clipboard.clone(),
        links: view.links.clone(),
        retry: Rc::new(move |_, cx| {
            retry.update(cx, |wizard, cx| {
                wizard.send(OnboardingIntent::RunChecks, cx);
            });
        }),
        toggle_help: Rc::new(move |tool, _, cx| {
            toggle.update(cx, |wizard, cx| wizard.toggle_help(tool, cx));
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
        skip: on(|wizard, cx| wizard.send(OnboardingIntent::Skip, cx)),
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

    fn toggle_help(&mut self, tool: String, cx: &mut Context<Self>) {
        self.expanded_tool = (self.expanded_tool.as_deref() != Some(tool.as_str())).then_some(tool);
        self.repaint(cx);
    }
}
