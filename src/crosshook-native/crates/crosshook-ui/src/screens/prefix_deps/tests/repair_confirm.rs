//! The Windows-version repair confirmation: Escape and the controller's B
//! close it without starting the repair, and focus returns to its button.

use crosshook_view_model::launch::RepairPrompt;
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::a11y::{focused, needs_repair};
use super::{accept, activate, open, Fake, Harness};

fn depth(host: &Entity<Harness>, cx: &mut VisualTestContext) -> usize {
    host.read_with(cx, |view, cx| view.overlay.depth(cx))
}

/// Dismisses the open repair confirm with `dismiss`, then checks nothing ran
/// and the same confirm still starts the repair once accepted.
fn dismissing_does_not_repair(
    host: &Entity<Harness>,
    fake: &Fake,
    cx: &mut VisualTestContext,
    dismiss: impl Fn(&mut VisualTestContext),
) {
    needs_repair(host, fake, cx);
    activate(host, cx, "prefix-deps.repair");
    assert_eq!(depth(host, cx), 1, "the repair asks first");
    dismiss(cx);
    cx.run_until_parked();
    assert_eq!(depth(host, cx), 0);
    assert_eq!(fake.repairs.get(), 0, "dismissing never repairs");
    assert_eq!(
        host.read_with(cx, |view, cx| view.panel.read(cx).model.repair_prompt()),
        Some(RepairPrompt::Retry)
    );
    assert_eq!(focused(host, cx).as_deref(), Some("prefix-deps.repair"));

    activate(host, cx, "prefix-deps.repair");
    accept(cx);
    assert_eq!(fake.repairs.get(), 1);
}

#[gpui::test]
fn escape_closes_the_repair_confirm_without_repairing(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    dismissing_does_not_repair(&host, &fake, cx, |cx| cx.simulate_keystrokes("escape"));
}

#[gpui::test]
fn gamepad_b_closes_the_repair_confirm_without_repairing(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    dismissing_does_not_repair(&host, &fake, cx, |cx| {
        cx.update(|window, cx| window.dispatch_action(Box::new(DismissOverlayBack), cx));
    });
}
