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

/// Opens a modal whose `on_dismiss_request` hook records each reason; `on_dismiss` records closes.
fn open_with_hook(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    policy: DismissPolicy,
) -> (
    ModalId,
    Rc<RefCell<Vec<crate::overlay::DismissReason>>>,
    Rc<RefCell<Vec<crate::overlay::DismissReason>>>,
) {
    let requested = Rc::new(RefCell::new(Vec::new()));
    let closed = Rc::new(RefCell::new(Vec::new()));
    let (on_request, on_close) = (requested.clone(), closed.clone());
    let id = update(view, window, cx, |shell, _, cx| {
        shell.overlays.open_modal(
            ModalSpec::new("Hooked")
                .dismiss(policy)
                .initial_focus("hooked.ok")
                .on_dismiss_request(move |reason, _, _| on_request.borrow_mut().push(reason))
                .on_dismiss(move |_, reason, _, _| on_close.borrow_mut().push(reason)),
            |ids, focus, window, cx| modal_button(ids, "hooked.ok", |_, _| {}, focus, window, cx),
            cx,
        )
    })
    .expect("the stack has room");
    (id, requested, closed)
}

fn is_open(view: &Entity<Shell>, cx: &mut TestAppContext, id: ModalId) -> bool {
    view.read_with(cx, |shell, cx| shell.overlays.is_open(id, cx))
}

#[gpui::test]
fn the_dismiss_request_hook_takes_escape_and_back_and_the_modal_stays_open(
    cx: &mut TestAppContext,
) {
    use crate::overlay::DismissReason::{Back, Escape};

    let (window, view) = focus_start(cx);
    let (id, requested, closed) = open_with_hook(&view, window, cx, DismissPolicy::MODAL);

    keys(window, cx, "escape");
    assert_eq!(*requested.borrow(), [Escape], "Escape reached the hook");
    assert!(is_open(&view, cx, id), "the modal stayed open after Escape");

    cx.dispatch_action(window.into(), DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(*requested.borrow(), [Escape, Back], "Back reached the hook");
    assert!(is_open(&view, cx, id), "the modal stayed open after Back");
    assert!(closed.borrow().is_empty(), "on_dismiss did not run");
    assert_eq!(escaped(&view, cx), 0, "a taken Escape does not propagate");

    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.close(id, cx);
    });
    assert!(!is_open(&view, cx, id), "the owner closed it");
    assert_eq!(
        *closed.borrow(),
        [crate::overlay::DismissReason::Programmatic],
        "closing programmatically ran on_dismiss without calling the hook again"
    );
    assert_eq!(requested.borrow().len(), 2);
}

#[gpui::test]
fn the_dismiss_request_hook_only_sees_dismissals_the_policy_honours(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let (id, requested, _) = open_with_hook(
        &view,
        window,
        cx,
        DismissPolicy {
            escape: false,
            outside_click: true,
        },
    );
    keys(window, cx, "escape");
    assert!(requested.borrow().is_empty(), "Escape is not honoured");
    assert!(is_open(&view, cx, id), "and the modal is still open");

    let dismissed = update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .dismiss_top(crate::overlay::DismissReason::OutsideClick, cx)
    });
    cx.run_until_parked();
    assert!(!dismissed, "the hook took the outside click");
    assert_eq!(
        *requested.borrow(),
        [crate::overlay::DismissReason::OutsideClick]
    );
    assert!(is_open(&view, cx, id));
}

#[gpui::test]
fn programmatic_action_and_cancel_dismissals_bypass_the_hook(cx: &mut TestAppContext) {
    use crate::overlay::DismissReason::{Action, Cancel, Programmatic};

    for reason in [Programmatic, Action, Cancel] {
        let (window, view) = focus_start(cx);
        let (id, requested, closed) = open_with_hook(&view, window, cx, DismissPolicy::MODAL);
        let dismissed = update(&view, window, cx, |shell, _, cx| {
            shell.overlays.dismiss_top(reason, cx)
        });
        assert!(dismissed, "{reason:?} closes the modal");
        assert!(!is_open(&view, cx, id));
        assert!(requested.borrow().is_empty(), "{reason:?} skips the hook");
        assert_eq!(*closed.borrow(), [reason]);
    }
}

#[gpui::test]
fn a_modal_without_the_hook_still_closes_on_escape_and_back(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_modal_a(&view, window, cx, &probe);
    let first = probe.a();
    keys(window, cx, "escape");
    assert_eq!(depth(&view, cx), 0, "Escape closed it");

    open_modal_a(&view, window, cx, &probe);
    let second = probe.a();
    cx.dispatch_action(window.into(), DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "Back closed it");
    assert_eq!(
        *probe.closed.borrow(),
        [
            (first, crate::overlay::DismissReason::Escape),
            (second, crate::overlay::DismissReason::Back)
        ]
    );
}

#[gpui::test]
fn two_escapes_before_the_deferred_run_call_the_hook_once(cx: &mut TestAppContext) {
    use crate::overlay::DismissReason::{Back, Escape};

    let (window, view) = focus_start(cx);
    let (id, requested, _) = open_with_hook(&view, window, cx, DismissPolicy::MODAL);

    // Both requests happen in one update, so neither deferred run has happened yet.
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.dismiss_top(Escape, cx);
        shell.overlays.dismiss_top(Back, cx);
    });
    assert_eq!(
        *requested.borrow(),
        [Escape],
        "the second request coalesced"
    );
    assert!(is_open(&view, cx, id));

    keys(window, cx, "escape");
    assert_eq!(
        *requested.borrow(),
        [Escape, Escape],
        "once the queued call ran, a new request is queued again"
    );
}

#[gpui::test]
fn a_queued_hook_call_is_skipped_when_its_modal_closed_first(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let (id, requested, closed) = open_with_hook(&view, window, cx, DismissPolicy::MODAL);

    update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .dismiss_top(crate::overlay::DismissReason::Escape, cx);
        shell.overlays.close(id, cx);
    });
    assert!(!is_open(&view, cx, id), "the owner closed it");
    assert!(
        requested.borrow().is_empty(),
        "the stale request was skipped"
    );
    assert_eq!(
        *closed.borrow(),
        [crate::overlay::DismissReason::Programmatic]
    );
}
