use super::*;
use crosshook_ui::screens::profiles::workspace::launcher_dialog::SAVE_SCRIPT;

#[gpui::test]
fn cancelling_the_save_picker_keeps_focus_on_save_script(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, "proton_run");
    h.sim
        .click(cx, format!("profile-workspace.{LAUNCHER_ACTION}"));
    h.idle(cx);
    let prefix = h.dialog_prefix(cx);
    h.sim.click(cx, format!("{prefix}{PREVIEW}"));
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 2);
    // The preview opens on Close. Shift+Tab twice to Save Script.
    h.sim.tap_key(cx, "shift-tab");
    h.sim.tap_key(cx, "shift-tab");
    let focus = |cx: &mut TestAppContext| {
        h.sim
            .focus_path(cx)
            .and_then(|path| path.last().map(ToString::to_string))
    };
    let save = focus(cx)
        .filter(|id| id.ends_with(SAVE_SCRIPT))
        .expect("Save Script is focused");
    let (answer, pending) = tokio::sync::oneshot::channel();
    *h.dialogs.pending.borrow_mut() = Some(pending);
    h.sim.tap_key(cx, "enter");
    assert_eq!(h.dialogs.requests.borrow().len(), 1);
    assert_eq!(focus(cx).as_deref(), Some(save.as_str()));
    h.sim.tap_key(cx, "enter");
    assert_eq!(h.dialogs.requests.borrow().len(), 1, "no second picker");

    answer.send(PickOutcome::Cancelled).unwrap();
    h.settle(cx, |view, _| {
        view.launcher_model().is_some_and(|m| m.busy().is_none())
    });
    assert_eq!(focus(cx), Some(save));
}
