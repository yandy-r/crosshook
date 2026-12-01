//! Focus restore, Escape and Back, the empty stack and closing a lower modal.

use super::*;

#[gpui::test]
fn closing_a_modal_restores_focus_to_the_control_that_opened_it(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    assert_focus(
        &view,
        window,
        cx,
        "base.open",
        "the test starts on base.open",
    );

    let probe = Probe::default();
    open_modal_a(&view, window, cx, &probe);
    assert_focus(
        &view,
        window,
        cx,
        &probe.in_a("a.next"),
        "the modal took focus",
    );
    keys(window, cx, "escape");
    assert_eq!(depth(&view, cx), 0, "Escape closed the modal");
    assert_focus(&view, window, cx, "base.open", "restored after Escape");

    open_modal_a(&view, window, cx, &probe);
    let a = probe.a();
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.close(a, cx);
    });
    assert_eq!(depth(&view, cx), 0, "close() closed the modal");
    assert_focus(&view, window, cx, "base.open", "restored after close()");

    open_modal_a(&view, window, cx, &probe);
    keys(window, cx, "tab enter");
    assert_eq!(depth(&view, cx), 0, "a.close closed the modal");
    assert_focus(
        &view,
        window,
        cx,
        "base.open",
        "restored after a button closed it",
    );
}

#[gpui::test]
fn nested_modals_restore_focus_one_opener_at_a_time(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_a_then_b(&view, window, cx, &probe);
    assert_eq!(depth(&view, cx), 2);

    keys(window, cx, "escape");
    assert_eq!(depth(&view, cx), 1, "the first Escape closed B only");
    assert_focus(
        &view,
        window,
        cx,
        &probe.in_a("a.next"),
        "focus returned to the button of A that opened B",
    );

    keys(window, cx, "escape");
    assert_eq!(depth(&view, cx), 0, "the second Escape closed A");
    assert_focus(
        &view,
        window,
        cx,
        "base.open",
        "focus returned to base.open",
    );
    assert_eq!(
        *probe.closed.borrow(),
        [
            (probe.b(), crate::overlay::DismissReason::Escape),
            (probe.a(), crate::overlay::DismissReason::Escape)
        ],
        "the modals closed top first"
    );
}

#[gpui::test]
fn escape_closes_only_the_top_modal(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_a_then_b(&view, window, cx, &probe);

    keys(window, cx, "escape");
    let (a, b) = view.read_with(cx, |shell, cx| {
        (
            shell.overlays.is_open(probe.a(), cx),
            shell.overlays.is_open(probe.b(), cx),
        )
    });
    assert!(
        (a, b) == (true, false),
        "A stays open and B closes (A open: {a}, B open: {b})"
    );
    assert_eq!(depth(&view, cx), 1);
    assert_eq!(escaped(&view, cx), 0, "a handled Escape does not propagate");
}

#[gpui::test]
fn the_back_action_closes_only_the_top_modal(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_a_then_b(&view, window, cx, &probe);

    cx.dispatch_action(window.into(), DismissOverlayBack);
    cx.run_until_parked();
    let (a, b) = view.read_with(cx, |shell, cx| {
        (
            shell.overlays.is_open(probe.a(), cx),
            shell.overlays.is_open(probe.b(), cx),
        )
    });
    assert!(
        (a, b) == (true, false),
        "A stays open and B closes (A open: {a}, B open: {b})"
    );
    assert_focus(
        &view,
        window,
        cx,
        &probe.in_a("a.next"),
        "Back restored focus to A's opener button",
    );

    cx.dispatch_action(window.into(), DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "a second Back closes A");
    assert_focus(
        &view,
        window,
        cx,
        "base.open",
        "focus returned to base.open",
    );
}

#[gpui::test]
fn escape_with_no_modal_open_propagates_past_the_overlay_root(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    assert_eq!(escaped(&view, cx), 0);

    keys(window, cx, "escape");
    assert_eq!(
        escaped(&view, cx),
        1,
        "Escape on an empty stack reaches the outer handler"
    );

    let probe = Probe::default();
    open_modal_a(&view, window, cx, &probe);
    keys(window, cx, "escape");
    assert_eq!(depth(&view, cx), 0, "Escape closed the modal");
    assert_eq!(
        escaped(&view, cx),
        1,
        "the Escape that closed a modal did not propagate"
    );

    keys(window, cx, "escape");
    assert_eq!(
        escaped(&view, cx),
        2,
        "Escape propagates again once the stack is empty"
    );
}

#[gpui::test]
fn closing_a_lower_modal_closes_the_ones_above_it_and_resolves_a_confirm_false(
    cx: &mut TestAppContext,
) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_a_then_b(&view, window, cx, &probe);
    let answer = spawn_confirm(
        &view,
        window,
        cx,
        ConfirmSpec::destructive("Delete", "Sure?", "Delete"),
    );
    assert_eq!(depth(&view, cx), 3, "a confirm opened on top of B");
    assert_eq!(answer.get(), None, "the confirm is still waiting");

    let a = probe.a();
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.close(a, cx);
    });
    assert_eq!(
        depth(&view, cx),
        0,
        "closing the lowest modal emptied the stack"
    );
    assert_eq!(
        answer.get(),
        Some(false),
        "the confirm on top resolved false"
    );
    assert_eq!(
        *probe.closed.borrow(),
        [
            (probe.b(), crate::overlay::DismissReason::Programmatic),
            (probe.a(), crate::overlay::DismissReason::Programmatic)
        ],
        "the upper modal closed before the lower one"
    );
    assert_focus(
        &view,
        window,
        cx,
        "base.open",
        "focus returned to the opener of the lower modal",
    );
}
