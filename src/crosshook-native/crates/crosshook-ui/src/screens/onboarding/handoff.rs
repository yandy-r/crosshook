//! The Host Tools handoff of the Runtime and Review stages (YAN-2817; Classic
//! `HostToolDashboardHandoff`): "Open Host Tool Dashboard" closes the wizard
//! without finishing or skipping setup (`dismiss_onboarding` is not called,
//! so `onboarding_completed` is unchanged) and shows the Host Tools page.
//! Drawn only when the shell gave the wizard the way there
//! ([`OnboardingWizardView::with_host_tools`]).

use std::rc::Rc;

use crosshook_view_model::onboarding::OnboardingStage;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Context, Entity, IntoElement as _, ParentElement as _, Styled as _,
    Window,
};

use super::OnboardingWizardView;
use crate::screens::profiles::dialogs;

/// Shows the Host Tools page (the shell navigates there).
pub type OpenHostTools = Rc<dyn Fn(&mut Window, &mut App)>;

/// The button's suffix (`overlay.<id>.<suffix>`).
pub const OPEN_HOST_TOOLS: &str = "host-tools";
/// The button's label (Classic's).
pub const OPEN_HOST_TOOLS_LABEL: &str = "Open Host Tool Dashboard";

/// Classic's description of the handoff on `stage`, or `None` where it is
/// not drawn.
fn description(stage: OnboardingStage) -> Option<&'static str> {
    match stage {
        OnboardingStage::Runtime => Some(
            "Need the full host tool details while setting up runtime paths? Open the Host Tools page without finishing onboarding.",
        ),
        OnboardingStage::Review => Some(
            "Want the full host readiness dashboard before saving? Open the Host Tools page and return to onboarding later.",
        ),
        _ => None,
    }
}

impl OnboardingWizardView {
    /// Gives the wizard the way to the Host Tools page; without it the
    /// handoff is not drawn.
    #[must_use]
    pub fn with_host_tools(mut self, open: OpenHostTools) -> Self {
        self.host_tools = Some(open);
        self
    }

    /// Closes the wizard as a plain close (no profile, no skip) and then
    /// shows the Host Tools page. The draft is kept in the view-model. Does
    /// nothing while a save or a dismissal runs (the button is disabled
    /// then): the wizard must stay open until it reports how that ended.
    pub(super) fn open_host_tools(&mut self, cx: &mut Context<Self>) {
        if self.vm.is_busy() || self.save_pending {
            return;
        }
        let (Some(open), Some(window)) = (self.host_tools.clone(), self.window) else {
            return;
        };
        self.close(None, cx);
        cx.defer(move |cx| {
            window.update(cx, |_, window, cx| open(window, cx)).ok();
        });
    }
}

/// The handoff panel for `stage`, when the wizard can open Host Tools.
pub(super) fn section(
    stage: OnboardingStage,
    wizard: &Entity<OnboardingWizardView>,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let text = description(stage)?;
    let busy = {
        let wizard = wizard.read(cx);
        wizard.host_tools.as_ref()?;
        wizard.vm.is_busy() || wizard.save_pending
    };
    let theme = Theme::global(cx).clone();
    let target = wizard.downgrade();
    let button = dialogs::button(
        mcx,
        focus,
        OPEN_HOST_TOOLS,
        OPEN_HOST_TOOLS_LABEL,
        ButtonVariant::Secondary,
        !busy,
        move |_, cx| {
            target
                .update(cx, OnboardingWizardView::open_host_tools)
                .ok();
        },
        window,
        cx,
    );
    Some(
        styles::surface(&theme, SurfaceKind::Inset)
            .apply(div())
            .mt(theme.spacing(12.0))
            .p(theme.spacing(12.0))
            .flex()
            .flex_col()
            .items_start()
            .gap(theme.spacing(8.0))
            .child(
                styles::text(&theme, TextRole::Muted)
                    .apply(div())
                    .child(text),
            )
            .child(button)
            .into_any_element(),
    )
}
