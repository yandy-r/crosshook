//! Screen tests: the real wizard and the real editor on a headless window, over scripted ports
//! (see `support`). These cover the stages, the seed, the Steam hint and Escape / gamepad B;
//! `readiness` covers the review's checks, copy and docs, and `save` the save flow.

mod a11y;
mod frame_budget;
mod launch;
mod lifecycle;
mod nags;
mod races;
mod readiness;
mod save;
mod support;
mod zones;

use std::time::Duration;

use crosshook_view_model::onboarding::{OnboardingStage, OnboardingWizard, ProfileCreateSeed};
use crosshook_view_model::profile::editor::ProfileField;
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;
use support::{native, rig, snapshot, stage, Rig};

use super::STEAM_KEYBOARD_HINT;
use crate::screens::profiles::editor::field_focus_id;

fn eyebrow(rig: &Rig, cx: &TestAppContext) -> String {
    rig.read(cx, |wizard, app| wizard.vm.eyebrow(wizard.method(app)))
}

#[gpui::test]
fn opening_shows_one_modal_on_step_one_of_five(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    assert_eq!(rig.depth(cx), 1, "one modal");
    assert!(rig.read(cx, |wizard, _| wizard.is_open()));
    assert_eq!(eyebrow(&rig, cx), "Step 1 of 5");
    assert_eq!(rig.vm(cx, OnboardingWizard::title), "Identity & Game");
    for selector in [
        "onboarding.eyebrow",
        "onboarding.title",
        "profile-editor.stage",
    ] {
        assert!(rig.drawn(cx, selector), "{selector} is drawn");
    }
    assert_eq!(
        rig.port.probes.get(),
        1,
        "the probe starts when the wizard opens"
    );
    let again = rig.window(cx, |h, window, cx| {
        let overlays = h.overlays.clone();
        h.wizard.update(cx, |wizard, wcx| {
            wizard.open(&overlays, None, |_, _, _| {}, window, wcx)
        })
    });
    assert!(!again, "an open wizard does not open a second modal");
    assert_eq!(rig.depth(cx), 1);
}

#[gpui::test]
fn the_modal_opens_on_the_first_field_and_tab_stays_inside_it(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    let first = field_focus_id(ProfileField::ProfileName);
    assert_eq!(rig.focused(cx).as_deref(), Some(first.as_str()));
    for _ in 0..30 {
        rig.sim.tap_key(cx, "tab");
        let focused = rig.focused(cx).expect("focus stays in the modal");
        assert!(
            focused.starts_with("profile-editor.") || focused.starts_with("overlay."),
            "{focused} is inside the wizard"
        );
    }
}

#[gpui::test]
fn editor_stages_draw_one_section_and_no_tab_strip(cx: &mut TestAppContext) {
    // The control: the editor's own form does draw its tab strip.
    let (editor, _view) =
        crate::testing::open(cx, crate::testing::fixture_editor()).expect("the editor opens");
    editor.render(cx);
    assert!(editor.drawn(cx, "tab:profile-editor.section.0").is_some());

    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    assert!(rig.drawn(cx, "profile-editor.stage"));
    assert!(
        !rig.drawn(cx, "tab:profile-editor.section.0"),
        "no tab strip"
    );
    assert!(
        !rig.focus(cx, &FocusId::new("profile-editor.save")),
        "no Save footer"
    );
}

#[gpui::test]
fn native_shows_four_steps_and_skips_the_trainer(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    assert_eq!(eyebrow(&rig, cx), "Step 1 of 4");
    rig.press(cx, "next");
    assert_eq!(
        (stage(&rig, cx), eyebrow(&rig, cx)),
        (OnboardingStage::Runtime, "Step 2 of 4".into())
    );
    rig.press(cx, "next");
    assert_eq!(
        (stage(&rig, cx), eyebrow(&rig, cx)),
        (OnboardingStage::Media, "Step 3 of 4".into())
    );
    rig.press(cx, "next");
    assert_eq!(
        (stage(&rig, cx), eyebrow(&rig, cx)),
        (OnboardingStage::Review, "Step 4 of 4".into())
    );
    rig.press(cx, "back");
    assert_eq!(stage(&rig, cx), OnboardingStage::Media);
}

#[gpui::test]
fn escape_on_a_later_stage_goes_back(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "next");
    assert_eq!(stage(&rig, cx), OnboardingStage::Runtime);
    rig.sim.tap_key(cx, "escape");
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    assert_eq!(rig.depth(cx), 1, "the modal stays open");
    assert_eq!(rig.port.dismisses.get(), 0);
}

#[gpui::test]
fn escape_on_the_first_stage_with_an_empty_draft_skips_setup(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.port.dismisses.get(), 1, "onboarding is dismissed");
    assert_eq!(*rig.closed.borrow(), [None]);
    assert_eq!(rig.depth(cx), 0);
}

#[gpui::test]
fn escape_with_input_asks_before_discarding_it(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.fill(cx, ProfileField::GameName, "Half typed");
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.depth(cx), 2, "a confirm opened over the wizard");
    assert_eq!(rig.port.dismisses.get(), 0);
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.depth(cx), 1, "declining keeps the wizard");
    assert!(rig.closed.borrow().is_empty());

    rig.sim.tap_key(cx, "escape");
    cx.executor().advance_clock(Duration::from_millis(400));
    rig.sim.render(cx);
    rig.sim.tap_key(cx, "tab");
    rig.sim.tap_key(cx, "enter");
    assert_eq!(rig.port.dismisses.get(), 1, "confirming skips setup");
    assert_eq!(*rig.closed.borrow(), [None]);
    assert_eq!(rig.depth(cx), 0);
}

#[gpui::test]
fn a_seeded_wizard_fills_the_draft_once_and_the_seed_is_not_typed_input(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    let seed = ProfileCreateSeed {
        suggested_name: "Hades".to_owned(),
        game_name: "Hades".to_owned(),
        executable_path: "/games/hades.exe".to_owned(),
        steam_app_id: Some("1145360".to_owned()),
        ..ProfileCreateSeed::default()
    };
    rig.open(cx, Some(seed));
    for (field, value) in [
        (ProfileField::ProfileName, "Hades"),
        (ProfileField::GameName, "Hades"),
        (ProfileField::ExecutablePath, "/games/hades.exe"),
        (ProfileField::SteamAppId, "1145360"),
    ] {
        assert_eq!(rig.text(cx, field), value, "{field:?} is seeded");
    }
    rig.fill(cx, ProfileField::GameName, "Hades II");
    rig.sim.render(cx);
    assert_eq!(
        rig.text(cx, ProfileField::GameName),
        "Hades II",
        "the seed is applied once"
    );
    rig.fill(cx, ProfileField::GameName, "Hades");
    rig.sim.tap_key(cx, "escape");
    assert_eq!(
        *rig.closed.borrow(),
        [None],
        "the untouched seed is not input to confirm"
    );
}

#[gpui::test]
fn the_steam_keyboard_hint_shows_on_a_deck_under_editing_stages_only(cx: &mut TestAppContext) {
    assert_eq!(
        STEAM_KEYBOARD_HINT,
        "In Game Mode, press Steam+X to open the on-screen keyboard."
    );
    let rig = rig(cx, true, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    assert!(rig.drawn(cx, "onboarding.steam-hint"));
    rig.press(cx, "next");
    assert!(
        rig.drawn(cx, "onboarding.steam-hint"),
        "also on the Runtime stage"
    );
    rig.to_review(cx);
    assert!(
        !rig.drawn(cx, "onboarding.steam-hint"),
        "no text fields on Review"
    );
}

#[gpui::test]
fn without_a_deck_there_is_no_keyboard_hint(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    assert!(!rig.drawn(cx, "onboarding.steam-hint"));
}

#[gpui::test]
fn gamepad_b_goes_back_like_escape(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "next");
    rig.window(cx, |_, window, cx| {
        window.dispatch_action(Box::new(crosshook_widgets::overlay::DismissOverlayBack), cx);
    });
    rig.sim.render(cx);
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    assert_eq!(rig.depth(cx), 1);
}

#[gpui::test]
fn a_closed_wizard_opens_again_on_a_blank_first_stage(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "next");
    rig.fill(cx, ProfileField::GameName, "Left over");
    rig.press(cx, "skip");
    assert_eq!(rig.depth(cx), 2, "typed input is confirmed first");
    assert!(rig.closed.borrow().is_empty());
    cx.executor().advance_clock(Duration::from_millis(400));
    rig.sim.render(cx);
    rig.sim.tap_key(cx, "tab");
    rig.sim.tap_key(cx, "enter");
    assert_eq!(rig.depth(cx), 0);
    assert_eq!(*rig.closed.borrow(), [None]);

    rig.open(cx, None);
    assert_eq!(rig.depth(cx), 1);
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    assert_eq!(
        rig.text(cx, ProfileField::GameName),
        "",
        "the draft starts blank"
    );
    assert_eq!(rig.port.probes.get(), 2, "each opening probes once");
    rig.sim.tap_key(cx, "escape");
    assert_eq!(*rig.closed.borrow(), [None, None]);
}

#[gpui::test]
fn the_skip_button_asks_like_escape_when_something_was_typed_and_not_otherwise(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "skip");
    assert_eq!(rig.depth(cx), 0, "an untouched draft skips at once");
    assert_eq!(*rig.closed.borrow(), [None]);

    rig.open(cx, None);
    rig.fill(cx, ProfileField::GameName, "Half typed");
    rig.press(cx, "skip");
    assert_eq!(rig.depth(cx), 2, "a confirm opened over the wizard");
    assert_eq!(rig.port.dismisses.get(), 1, "only the first skip dismissed");
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.depth(cx), 1, "declining keeps the wizard");
    assert_eq!(rig.text(cx, ProfileField::GameName), "Half typed");
}
