//! The wizard's modal: one dialog under a stable name that moves between stages in place, drawn
//! from the [`OnboardingWizardView`] entity every frame (the gate modal's pattern).
//!
//! Layout: the heading block (step, stage title, Skip Setup), the error banner, the scrolling
//! stage body, the Steam keyboard hint under editing stages, and the footer. Controls register in
//! tree order, and Skip Setup is the last child (drawn top right), so the modal opens focused on
//! the stage's first field and Skip Setup is the last stop in Tab order.

use crosshook_view_model::onboarding::OnboardingIntent;
use crosshook_widgets::focus::{FocusLayer, ModalZone};
use crosshook_widgets::overlay::{
    ConfirmSpec, DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec, Overlays,
};
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::actions::{actions, env};
use super::footer;
use super::frame::Frame;
use super::review;
use super::{OnboardingWizardView, MODAL_LABEL, STEAM_KEYBOARD_HINT};
use crate::screens::profiles::dialogs;

/// The Skip Setup button's suffix (`overlay.<id>.<suffix>`).
pub const SKIP: &str = "skip";

/// Classic's wizard width (`onboarding-wizard.css`); the theme's modal width is for dialogs.
const WIDTH: f32 = 660.0;
/// The modal's inner padding.
const PADDING: f32 = 20.0;
/// Width reserved at the right of the heading for the Skip Setup button.
const SKIP_ROOM: f32 = 140.0;
/// Room kept for the heading block, the footer and the surface's padding when the body is
/// sized to the window.
const CHROME_HEIGHT: f32 = 280.0;
/// The shortest the body gets, however small the window.
const MIN_BODY_HEIGHT: f32 = 200.0;

/// Opens the modal over `wizard`; `None` when the overlay stack is full. The wizard may be
/// mid-update, so nothing here reads it until the modal draws.
pub(super) fn open(
    wizard: &Entity<OnboardingWizardView>,
    overlays: &Overlays,
    cx: &mut App,
) -> Option<ModalId> {
    // Weak: the host stores the hook for as long as the modal is open, and the wizard owns the
    // overlay handle.
    let owner = wizard.downgrade();
    let spec = ModalSpec::new(MODAL_LABEL)
        .role(DialogRole::Dialog)
        // Escape and the gamepad's B only: a click outside never ends setup.
        .dismiss(DismissPolicy::DIALOG)
        .width(WIDTH)
        .on_dismiss_request(move |_, _, cx| {
            owner
                .update(cx, OnboardingWizardView::dismiss_requested)
                .ok();
        });
    let wizard = wizard.clone();
    overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| content(&wizard, mcx, focus, window, cx),
        cx,
    )
}

impl OnboardingWizardView {
    /// Escape or gamepad B: back on the later stages; on the first, skip setup, asking first when
    /// the draft holds input. A full overlay stack counts as "not confirmed".
    pub(super) fn dismiss_requested(&mut self, cx: &mut Context<Self>) {
        if self.vm.stage().has_back() {
            let method = self.method(cx);
            self.send(OnboardingIntent::Back { method }, cx);
            return;
        }
        if !self.has_input(cx) {
            self.send(OnboardingIntent::Skip, cx);
            return;
        }
        let Some(overlays) = self.overlays.clone() else {
            return;
        };
        let wizard = cx.weak_entity();
        let spec = ConfirmSpec::destructive(
            "Skip setup?",
            "Your entries will be discarded.",
            "Skip setup",
        );
        let _opened = overlays.confirm_then(spec, cx, move |confirmed, _, cx| {
            if confirmed {
                wizard
                    .update(cx, |wizard, cx| wizard.send(OnboardingIntent::Skip, cx))
                    .ok();
            }
        });
    }
}

fn content(
    wizard: &Entity<OnboardingWizardView>,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(overlays) = wizard.read(cx).overlays.clone() else {
        return div().into_any_element();
    };
    let theme = Theme::global(cx).clone();
    let frame = wizard.read(cx).frame(cx);
    let actions = actions(wizard);

    // Registration order is Tab order: the body, then Skip Setup, then the footer.
    let body = body(&frame, &env(wizard, overlays, cx), mcx, focus, window, cx);
    let skip = {
        let skip = actions.skip.clone();
        dialogs::button(
            mcx,
            focus,
            SKIP,
            "Skip Setup",
            ButtonVariant::Ghost,
            frame.skip_enabled,
            move |window, cx| skip(window, cx),
            window,
            cx,
        )
    };
    let footer = footer::footer(
        &frame.footer,
        &actions.footer,
        &theme,
        mcx,
        focus,
        window,
        cx,
    );
    land_on_first_field(&frame, wizard, window, cx);

    // Skip Setup sits top right but is the last child, so it registers last: focus lands on the
    // body's first field and Skip is the last stop in Tab order.
    let header = div().pr(theme.spacing(SKIP_ROOM)).child(
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(
                styles::text(&theme, TextRole::Eyebrow)
                    .apply(div())
                    .debug_selector(|| "onboarding.eyebrow".into())
                    .child(frame.eyebrow.clone()),
            )
            .child(
                styles::text(&theme, TextRole::Heading)
                    .apply(div())
                    .debug_selector(|| "onboarding.title".into())
                    .child(frame.title),
            ),
    );
    let skip = div()
        .absolute()
        .top(theme.spacing(PADDING))
        .right(theme.spacing(PADDING))
        .child(skip);
    let hint = frame.steam_hint.then(|| {
        styles::text(&theme, TextRole::Muted)
            .apply(div())
            .debug_selector(|| "onboarding.steam-hint".into())
            .child(STEAM_KEYBOARD_HINT)
    });
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .p(theme.spacing(PADDING))
        .child(header)
        .children(frame.banner.as_deref().map(|text| banner(&theme, text)))
        .child(body)
        .children(hint)
        .child(footer)
        .child(skip)
        .into_any_element()
}

/// The layer lands a new modal's focus on its first control, working from the previous frame's
/// controls. The editor's form may not exist in the frame the modal opened in, so when the first
/// frame that has it is drawn, ask for one more: the layer then lands on the form's first field
/// (the body registers before Skip Setup and the footer).
fn land_on_first_field(
    frame: &Frame,
    wizard: &Entity<OnboardingWizardView>,
    window: &mut Window,
    cx: &mut App,
) {
    if frame.landing {
        wizard.update(cx, |wizard, _| wizard.landing_pending = false);
        window.refresh();
    }
}

/// The error banner (Classic `role="alert"`).
fn banner(theme: &Theme, text: &str) -> AnyElement {
    styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .id("onboarding.banner")
        .role(gpui::Role::Alert)
        .debug_selector(|| "onboarding.banner".into())
        .p(theme.spacing(12.0))
        .text_color(theme.color(ColorToken::Danger))
        .child(crosshook_widgets::text::one_line(text, 400))
        .into_any_element()
}

/// The stage body in its own scroller, tracked for focus reveals on the modal's layer.
fn body(
    frame: &Frame,
    env: &review::Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let stage: AnyElement = match (frame.stage.editor_section(), &frame.review) {
        (Some(section), _) => {
            // The editor's controls are page controls: register them in this modal's scope.
            focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| {
                frame.editor.update(cx, |editor, ecx| {
                    editor.build_section(section, focus, window, ecx)
                })
            })
        }
        (None, Some(data)) => {
            let editor = frame.editor.read(cx);
            let announcer = editor.announcer().view();
            let review = review::review(data, env, mcx, focus, window, cx);
            div().child(review).child(announcer).into_any_element()
        }
        (None, None) => div().into_any_element(),
    };
    let chrome = [
        SKIP,
        footer::BACK,
        footer::RUN_CHECKS,
        footer::NEXT,
        footer::SAVE,
    ]
    .map(|suffix| mcx.focus_id(suffix));
    focus.track_scroll_on_layer(&frame.scroll, mcx.layer, move |id| !chrome.contains(id));
    div()
        .id("onboarding.body")
        .max_h(body_height(&theme, window))
        .overflow_y_scroll()
        .track_scroll(&frame.scroll)
        .child(stage)
        .into_any_element()
}

fn body_height(theme: &Theme, window: &Window) -> Pixels {
    let room = window.viewport_size().height - theme.scaled(CHROME_HEIGHT);
    room.max(theme.scaled(MIN_BODY_HEIGHT))
}
