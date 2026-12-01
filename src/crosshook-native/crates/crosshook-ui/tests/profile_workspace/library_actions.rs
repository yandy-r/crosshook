//! The Library lifecycle entry point supports an unopened profile and the shell overlay.

use crosshook_ui::screens::profiles::workspace::ProfileAction;

use super::*;

#[gpui::test]
fn a_library_delete_names_the_target_and_cancel_leaves_the_profile_on_disk(
    cx: &mut TestAppContext,
) {
    let h = workspace(cx, true);
    h.view.update(cx, |view, cx| {
        view.request_for_profile(PROFILE.to_owned(), ProfileAction::Delete, cx);
    });
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert_eq!(
        h.view.read_with(cx, |view, cx| view
            .editor()
            .read(cx)
            .editor()
            .saved_name()
            .map(str::to_owned)),
        Some(PROFILE.to_owned()),
    );
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |view, cx| {
        view.busy().is_none() && view.overlays().depth(cx) == 0
    });
    assert!(h.dir().join(format!("{PROFILE}.toml")).exists());
}
