//! The panel's buttons centre their labels and the repair action keeps its
//! content width (YAN-3038: the pixel snapshots showed top-aligned labels and
//! a repair button stretched across the panel).

use crosshook_view_model::launch::{RepairStatus, RestoreState};
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext};

use super::open;

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} was not painted"))
}

fn assert_centred(cx: &mut VisualTestContext, face: &'static str, label: &'static str) {
    let face = drawn(cx, face);
    let label = drawn(cx, label);
    let offset = (face.center().y - label.center().y).abs();
    assert!(
        offset <= Pixels::from(1.0),
        "{face:?} centres its label {label:?} vertically (off by {offset:?})"
    );
    let offset = (face.center().x - label.center().x).abs();
    assert!(
        offset <= Pixels::from(1.0),
        "{face:?} centres its label {label:?} horizontally (off by {offset:?})"
    );
}

#[gpui::test]
fn buttons_centre_their_labels_and_the_repair_button_keeps_its_width(cx: &mut TestAppContext) {
    let (_host, fake, cx) = open(cx);
    let activity = fake
        .activity
        .borrow()
        .clone()
        .expect("prefix activity subscribed");
    fake.snapshot.borrow_mut().repair = Some(RepairStatus {
        required: true,
        state: Some(RestoreState::Failed),
        in_progress: false,
        last_error: None,
        repair_proton: None,
    });
    activity.send(()).unwrap();
    cx.run_until_parked();

    assert_centred(cx, "prefix-deps.repair", "prefix-deps.repair.label");
    assert_centred(cx, "prefix-deps.refresh", "prefix-deps.refresh.label");
    let panel = drawn(cx, "prefix-deps");
    let repair = drawn(cx, "prefix-deps.repair");
    let label = drawn(cx, "prefix-deps.repair.label");
    assert!(
        repair.size.width < label.size.width * 2.0 && repair.size.width < panel.size.width / 2.0,
        "the repair button {repair:?} hugs its label {label:?} instead of filling the panel {panel:?}"
    );
}
