//! Busy actions keep keyboard focus (YAN-3042): Re-check All disables itself while the batch
//! runs, and focus must stay on it instead of jumping to the shell's Back button, where the
//! next Enter would leave the page.

use crosshook_widgets::focus::FocusId;

use super::*;

fn focused_id(o: &Opened, cx: &mut TestAppContext) -> Option<String> {
    o.harness.read_with(cx, |h, _| {
        h.focus.zones().focused().map(|id| id.as_str().to_owned())
    })
}

#[gpui::test]
fn recheck_all_keeps_focus_while_it_runs(cx: &mut TestAppContext) {
    let o = open(cx, startup(vec![report("a", Status::Broken, 1)]));
    cx.update_window(o.sim.window(), |_, window, cx| {
        o.harness.update(cx, |h, cx| {
            assert!(h.focus.focus(&FocusId::from(RECHECK_ALL_ID), window, cx));
        });
    })
    .unwrap();
    o.sim.tap_key(cx, "enter");
    assert!(model(&o, cx, HealthDashboard::loading), "the batch runs");
    o.sim.render(cx);
    assert_eq!(focused_id(&o, cx).as_deref(), Some(RECHECK_ALL_ID));

    let tx = o.backend.borrow_mut().batches.pop_back().expect("batch");
    tx.send(Ok(summary(vec![report("a", Status::Healthy, 0)])))
        .unwrap();
    cx.run_until_parked();
    o.sim.render(cx);
    assert!(!model(&o, cx, HealthDashboard::loading));
    assert_eq!(focused_id(&o, cx).as_deref(), Some(RECHECK_ALL_ID));
}
