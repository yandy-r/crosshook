//! The Review stage's reminders through the shared nag board (YAN-2814): Dismiss reminder
//! hides the section at once and writes through the board, a failed write brings it back with
//! the board's toast, and a dismissal the board already has keeps the section hidden.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use crosshook_view_model::nags::{NagId, NagInputs};
use gpui::TestAppContext;

use super::support::{native, rig_with_nags, snapshot_with_guidance, Rig};
use crate::screens::nag_board::fake::{inputs, Script};

fn board(persisted: &[&str]) -> Rc<RefCell<Script>> {
    Rc::new(RefCell::new(Script {
        inputs: NagInputs {
            persisted_dismissals: persisted
                .iter()
                .map(|key| (*key).to_owned())
                .collect::<BTreeSet<_>>(),
            ..inputs()
        },
        ..Script::default()
    }))
}

fn at_review(cx: &mut TestAppContext, script: Rc<RefCell<Script>>) -> Rig {
    let rig = rig_with_nags(cx, script, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot_with_guidance(
            Some("pipx install umu-launcher"),
            2,
        )));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig
}

#[gpui::test]
fn dismiss_reminder_hides_the_section_and_writes_through_the_board(cx: &mut TestAppContext) {
    let script = board(&[]);
    let rig = at_review(cx, script.clone());
    assert!(rig.drawn(cx, "onboarding.umu"));
    assert!(rig.drawn(cx, "onboarding.deck"));
    let dismiss = rig.id(cx, "umu.dismiss");
    assert!(rig.focus(cx, &dismiss), "Dismiss reminder is offered");
    rig.press(cx, "umu.dismiss");
    assert!(!rig.drawn(cx, "onboarding.umu"), "hidden at once");
    assert!(rig.drawn(cx, "onboarding.deck"), "the other reminder stays");
    assert_eq!(script.borrow().dismissed, [NagId::UmuInstall]);
    assert!(
        !rig.said
            .borrow()
            .iter()
            .any(|said| said == "Tip not dismissed"),
        "a saved dismissal is silent"
    );
}

#[gpui::test]
fn a_failed_dismissal_brings_the_reminder_back_with_the_boards_toast(cx: &mut TestAppContext) {
    let script = board(&[]);
    script.borrow_mut().fail_writes = true;
    let rig = at_review(cx, script.clone());
    rig.press(cx, "deck.dismiss");
    assert_eq!(script.borrow().dismissed, [NagId::SteamDeckCaveats]);
    assert!(rig.drawn(cx, "onboarding.deck"), "the write failed");
    assert!(
        rig.said
            .borrow()
            .iter()
            .any(|said| said == "Tip not dismissed"),
        "{:?}",
        rig.said.borrow()
    );
}

#[gpui::test]
fn a_reminder_the_board_has_dismissed_stays_hidden(cx: &mut TestAppContext) {
    let rig = at_review(cx, board(&["umu_run"]));
    assert!(!rig.drawn(cx, "onboarding.umu"), "persisted dismissal");
    assert!(rig.drawn(cx, "onboarding.deck"));
}
