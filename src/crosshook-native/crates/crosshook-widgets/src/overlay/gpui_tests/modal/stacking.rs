//! Stacking, the focus trap and clicks behind a modal.

use super::*;

#[gpui::test]
fn a_modal_opened_from_a_modal_stacks_above_it_and_takes_the_click(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_a_then_b(&view, window, cx, &probe);

    assert_eq!(depth(&view, cx), 2, "B opened on top of A");
    assert_eq!(probe.a_next.get(), 1, "Enter ran a.next once");
    let b_ok = probe.in_b("b.ok");
    assert_focus(&view, window, cx, &b_ok, "focus moved into the top modal");

    let a_rect = rect_of(&view, cx, probe.in_a("a.next")).expect("a.next is still registered");
    let b_rect = rect_of(&view, cx, b_ok.clone()).expect("b.ok registered a rect");
    assert!(
        overlaps(a_rect, b_rect),
        "B's button sits over A's, so the click below tells the layers apart"
    );

    click(window, cx, b_rect);
    assert_eq!(probe.b_ok.get(), 1, "the click ran B's action");
    assert_eq!(
        probe.a_next.get(),
        1,
        "the click never reached A's button under it"
    );
    assert_eq!(
        depth(&view, cx),
        2,
        "A's action would have opened a third modal"
    );
    assert_focus(&view, window, cx, &b_ok, "the click kept focus in B");
}

#[gpui::test]
fn tab_shift_tab_and_f6_cycle_only_inside_the_top_modal(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_a_then_b(&view, window, cx, &probe);
    let (ok, close) = (probe.in_b("b.ok"), probe.in_b("b.close"));
    assert_focus(&view, window, cx, &ok, "B opens on its initial control");

    let steps = [
        ("tab", &close),
        ("tab", &ok),
        ("shift-tab", &close),
        ("shift-tab", &ok),
        ("shift-tab", &close),
        ("f6", &close),
        ("f6", &close),
    ];
    for (key, expected) in steps {
        keys(window, cx, key);
        assert_focus(&view, window, cx, expected, &format!("after {key}"));
    }
    assert_eq!(depth(&view, cx), 2, "no key closed a modal");
}

#[gpui::test]
fn focus_moved_behind_the_top_modal_is_pulled_back(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    let probe = Probe::default();
    open_modal_a(&view, window, cx, &probe);
    let next = probe.in_a("a.next");
    assert_focus(&view, window, cx, &next, "A opens on its initial control");

    focus_directly(window, cx, "base.other");
    assert_focus(&view, window, cx, &next, "base.other is pulled back into A");

    keys(window, cx, "enter");
    let b_ok = probe.in_b("b.ok");
    assert_focus(&view, window, cx, &b_ok, "B opens on its initial control");
    focus_directly(window, cx, probe.in_a("a.close"));
    assert_focus(
        &view,
        window,
        cx,
        &b_ok,
        "A's own button is behind B and pulled back",
    );
    focus_directly(window, cx, "base.open");
    assert_focus(
        &view,
        window,
        cx,
        &b_ok,
        "the base UI is pulled back into B",
    );
}

#[gpui::test]
fn a_click_on_a_base_control_behind_a_modal_does_not_reach_it(cx: &mut TestAppContext) {
    let (window, view) = focus_start(cx);
    // The harness's base controls have no action of their own, and gpui's focus listeners never
    // fire in this harness, so "ran" is read as "took focus": a press that reaches `base.open`
    // focuses it, and a press that an overlay blocks leaves focus where it was.
    let other = rect_of(&view, cx, "base.other").expect("base.other registered");
    let open_rect = rect_of(&view, cx, "base.open").expect("base.open registered");
    let reached = |view: &Entity<Shell>, window, cx: &mut TestAppContext| {
        focused(view, cx).as_deref() == Some("base.open") && gpui_focused(window, cx, "base.open")
    };
    click(window, cx, other);
    assert!(
        !reached(&view, window, cx),
        "control: base.other took the first click"
    );
    click(window, cx, open_rect);
    assert!(
        reached(&view, window, cx),
        "control: with no modal open, a click reaches base.open"
    );

    // An alert-style policy keeps the modal open on an outside click, so what the click did can
    // be told apart from the backdrop closing the modal.
    let probe = Probe::default();
    update(&view, window, cx, |shell, _, cx| {
        let overlays = shell.overlays.clone();
        let id = overlays.open_modal(
            ModalSpec::new("Sticky")
                .dismiss(DismissPolicy::DIALOG)
                .initial_focus("ok"),
            |ids, focus, window, cx| {
                ids.focusable(
                    "ok",
                    A11y::new(Role::Button, "OK"),
                    div().w(px(80.)).h(px(30.)),
                )
                .build(focus, window, cx)
            },
            cx,
        );
        probe.a.set(id);
    });
    let ok = probe.in_a("ok");
    assert_focus(&view, window, cx, &ok, "the modal took focus");

    click(window, cx, open_rect);
    assert!(
        !reached(&view, window, cx),
        "the click behind the modal did not reach base.open"
    );
    assert_eq!(depth(&view, cx), 1, "the click did not close the modal");
    assert_focus(&view, window, cx, &ok, "focus stayed in the modal");
}

#[gpui::test]
fn a_confirm_on_a_full_stack_answers_false_and_confirm_then_opens_nothing(cx: &mut TestAppContext) {
    use crate::overlay::model::MAX_DEPTH;
    use crate::overlay::ConfirmSpec;

    let (window, view) = focus_start(cx);
    for _ in 0..MAX_DEPTH {
        update(&view, window, cx, |shell, _, cx| {
            shell.overlays.open_modal(
                ModalSpec::new("Fill"),
                |_, _, _, _| gpui::IntoElement::into_any_element(gpui::div()),
                cx,
            )
        })
        .expect("the stack has room");
    }
    assert_eq!(depth(&view, cx), MAX_DEPTH);

    let answer = crate::overlay::gpui_tests::harness::spawn_confirm(
        &view,
        window,
        cx,
        ConfirmSpec::new("Delete", "Sure?"),
    );
    assert_eq!(
        answer.get(),
        Some(false),
        "a confirm that cannot open answers false"
    );
    let opened = update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .confirm_then(ConfirmSpec::new("Delete", "Sure?"), cx, |_, _, _| {
                panic!("then never runs when nothing opened")
            })
    });
    assert_eq!(opened, None);
    assert_eq!(depth(&view, cx), MAX_DEPTH, "nothing opened above the cap");
}
