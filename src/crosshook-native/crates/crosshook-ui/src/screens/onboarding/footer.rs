//! The wizard footer (Classic `OnboardingWizardFooter.tsx`): Back (hidden on the first stage),
//! Run Checks with the last check time, and Next or Save Profile.
//!
//! Save Profile is disabled until every required field is filled; its accessible description
//! then names the first missing field (Classic's `aria-describedby`). The view model decides
//! each button's state; this only draws it.

use std::rc::Rc;

use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use crate::screens::profiles::dialogs;

/// Button suffixes (`overlay.<id>.<suffix>`).
pub const BACK: &str = "back";
pub const RUN_CHECKS: &str = "run-checks";
pub const NEXT: &str = "next";
pub const SAVE: &str = "save";

/// Longest "last checked" label drawn.
const MAX_STAMP: usize = 80;

/// The primary action at the right of the footer.
pub(super) enum Primary {
    /// Next, on the four editing stages.
    Next,
    /// Save Profile on the review stage.
    Save {
        /// The VM's `save_enabled`.
        enabled: bool,
        /// `Save Profile` or `Saving...`.
        label: &'static str,
        /// Why Save is disabled: the first missing required field.
        missing: Option<&'static str>,
    },
}

/// What the footer shows.
pub(super) struct State {
    /// The editor is still loading the stage: nothing can take focus yet, so the modal does not
    /// open focused on a button.
    pub locked: bool,
    pub can_back: bool,
    pub running: bool,
    pub run_checks_label: &'static str,
    /// `Last checked at ...`, once a probe has answered and none is running.
    pub last_checked: Option<String>,
    pub primary: Primary,
}

/// What the footer's buttons do.
pub(super) struct Actions {
    pub back: Rc<dyn Fn(&mut Window, &mut App)>,
    pub run_checks: Rc<dyn Fn(&mut Window, &mut App)>,
    pub next: Rc<dyn Fn(&mut Window, &mut App)>,
    pub save: Rc<dyn Fn(&mut Window, &mut App)>,
}

pub(super) fn footer(
    state: &State,
    actions: &Actions,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut left = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0));
    if state.can_back {
        let back = actions.back.clone();
        left = left.child(dialogs::button(
            mcx,
            focus,
            BACK,
            "Back",
            ButtonVariant::Secondary,
            !state.locked,
            move |window, cx| back(window, cx),
            window,
            cx,
        ));
    }
    let run = actions.run_checks.clone();
    left = left.child(dialogs::button(
        mcx,
        focus,
        RUN_CHECKS,
        state.run_checks_label,
        ButtonVariant::Secondary,
        !state.running && !state.locked,
        move |window, cx| run(window, cx),
        window,
        cx,
    ));
    if let Some(stamp) = &state.last_checked {
        left = left.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .debug_selector(|| "onboarding.last-checked".into())
                .child(one_line(stamp, MAX_STAMP)),
        );
    }
    let primary = match &state.primary {
        Primary::Next => {
            let next = actions.next.clone();
            dialogs::button(
                mcx,
                focus,
                NEXT,
                "Next",
                ButtonVariant::Primary,
                !state.locked,
                move |window, cx| next(window, cx),
                window,
                cx,
            )
        }
        Primary::Save {
            enabled,
            label,
            missing,
        } => save_button(
            actions, *enabled, label, *missing, theme, mcx, focus, window, cx,
        ),
    };
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(theme.spacing(8.0))
        .child(left)
        .child(primary)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn save_button(
    actions: &Actions,
    enabled: bool,
    label: &'static str,
    missing: Option<&'static str>,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let save = actions.save.clone();
    let face = styles::button(theme, ButtonVariant::Primary, styles::ButtonSize::Regular)
        .apply(div().flex().items_center().justify_center());
    let face = if enabled { face } else { face.opacity(0.5) }.child(label);
    let mut focusable = mcx
        .focusable(SAVE, A11y::new(Role::Button, label), face)
        .disabled(!enabled)
        .on_activate(move |window, cx| save(window, cx));
    if let Some(field) = missing.filter(|_| !enabled) {
        focusable = focusable.description(format!("Missing required field: {field}").into());
    }
    focusable.build(focus, window, cx)
}
