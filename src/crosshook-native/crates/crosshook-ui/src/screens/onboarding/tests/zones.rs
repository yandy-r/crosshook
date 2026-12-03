//! LB/RB zone cycling inside the wizard modal (YAN-2820): RB moves header → body → footer →
//! header and LB reverses, focus never leaves the modal, B/Escape keep working, and a confirm
//! over the wizard keeps cycling inert until it closes.

use crosshook_view_model::profile::editor::ProfileField;
use gpui::TestAppContext;

use super::support::{rig, stage};
use super::OnboardingStage;
use crate::screens::onboarding::modal;
use crate::screens::profiles::editor::field_focus_id;

fn section(rig: &super::support::Rig, cx: &TestAppContext) -> Option<String> {
    rig.host.read_with(cx, |h, _| {
        h.focus
            .zones()
            .modal_section()
            .map(|s| s.as_str().to_owned())
    })
}

fn inside_wizard(focused: &str) -> bool {
    focused.starts_with("profile-editor.") || focused.starts_with("overlay.")
}

#[gpui::test]
fn rb_cycles_header_body_footer_and_lb_reverses(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    let first = field_focus_id(ProfileField::ProfileName);
    assert_eq!(
        rig.focused(cx).as_deref(),
        Some(first.as_str()),
        "opens in the body"
    );
    assert_eq!(section(&rig, cx).as_deref(), Some("body"));

    // RB: body → footer, footer → header (Skip), header → body. The probe is still running,
    // so Run Checks is disabled and the footer's first reachable button is Next.
    rig.sim.tap_key(cx, "f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("footer"),
        "RB body → footer"
    );
    assert_eq!(
        rig.focused(cx),
        Some(rig.id(cx, "next").as_str().to_owned()),
        "the footer lands on its first reachable button"
    );
    rig.sim.tap_key(cx, "f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("header"),
        "RB footer → header"
    );
    assert_eq!(
        rig.focused(cx),
        Some(rig.id(cx, "skip").as_str().to_owned())
    );
    rig.sim.tap_key(cx, "f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("body"),
        "RB header → body wraps"
    );
    assert_eq!(rig.focused(cx).as_deref(), Some(first.as_str()));

    // LB reverses: body → header → footer → body.
    rig.sim.tap_key(cx, "shift-f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("header"),
        "LB body → header"
    );
    rig.sim.tap_key(cx, "shift-f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("footer"),
        "LB header → footer"
    );
    rig.sim.tap_key(cx, "shift-f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("body"),
        "LB footer → body"
    );

    assert_eq!(rig.depth(cx), 1, "cycling never closes the modal");
    for _ in 0..6 {
        rig.sim.tap_key(cx, "f6");
        let focused = rig.focused(cx).expect("focus stays in the modal");
        assert!(inside_wizard(&focused), "{focused} is inside the wizard");
        assert_eq!(rig.depth(cx), 1);
    }
    // The declared order is the cycling order, not Tab order.
    assert_eq!(modal::SECTIONS, [modal::HEADER, modal::BODY, modal::FOOTER]);
}

#[gpui::test]
fn cycling_remembers_each_sections_control(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    // Move inside the footer to Next, cycle away and back: Next is remembered.
    assert!(rig.focus(cx, &rig.id(cx, "next")));
    rig.sim.tap_key(cx, "f6");
    assert_eq!(section(&rig, cx).as_deref(), Some("header"));
    rig.sim.tap_key(cx, "shift-f6");
    assert_eq!(
        rig.focused(cx),
        Some(rig.id(cx, "next").as_str().to_owned()),
        "the footer remembers Next"
    );
}

#[gpui::test]
fn escape_and_gamepad_b_still_work_after_cycling(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "next");
    assert_eq!(stage(&rig, cx), OnboardingStage::Runtime);
    // Next kept focus in the footer across the stage change; RB moves footer → header.
    rig.sim.tap_key(cx, "f6");
    assert_eq!(section(&rig, cx).as_deref(), Some("header"));
    rig.sim.tap_key(cx, "escape");
    assert_eq!(
        stage(&rig, cx),
        OnboardingStage::IdentityGame,
        "Escape goes back"
    );
    assert_eq!(rig.depth(cx), 1, "the modal stays open");

    rig.press(cx, "next");
    rig.sim.tap_key(cx, "f6");
    rig.window(cx, |_, window, cx| {
        window.dispatch_action(Box::new(crosshook_widgets::overlay::DismissOverlayBack), cx);
    });
    rig.sim.render(cx);
    assert_eq!(
        stage(&rig, cx),
        OnboardingStage::IdentityGame,
        "B goes back like Escape"
    );
    assert_eq!(rig.depth(cx), 1);
}

#[gpui::test]
fn a_confirm_over_the_wizard_keeps_cycling_inert_until_it_closes(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.fill(cx, ProfileField::GameName, "Half typed");
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.depth(cx), 2, "a confirm opened over the wizard");
    let before = rig.focused(cx);
    rig.sim.tap_key(cx, "f6");
    rig.sim.tap_key(cx, "shift-f6");
    assert_eq!(
        rig.focused(cx),
        before,
        "the confirm has no sections: F6 does nothing"
    );
    assert_eq!(rig.depth(cx), 2, "cycling never closes the confirm");
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.depth(cx), 1, "declining keeps the wizard");
    rig.sim.tap_key(cx, "f6");
    assert_eq!(
        section(&rig, cx).as_deref(),
        Some("footer"),
        "wizard cycling works again once the confirm closes"
    );
}

#[gpui::test]
fn closing_and_reopening_lands_in_the_body_again(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.sim.tap_key(cx, "f6");
    assert_eq!(section(&rig, cx).as_deref(), Some("footer"));
    rig.press(cx, "skip");
    assert_eq!(rig.depth(cx), 0, "Skip closes the wizard");
    rig.open(cx, None);
    let first = field_focus_id(ProfileField::ProfileName);
    assert_eq!(rig.focused(cx).as_deref(), Some(first.as_str()));
    assert_eq!(section(&rig, cx).as_deref(), Some("body"));
}
