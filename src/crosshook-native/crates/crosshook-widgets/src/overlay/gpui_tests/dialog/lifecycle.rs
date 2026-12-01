//! Confirmation outcomes, arming repaint and touch input.

use super::*;
use crate::theme::ThemeOptions;

#[gpui::test]
fn outcomes_distinguish_cancel_escape_back_and_programmatic_close(cx: &mut TestAppContext) {
    use crate::overlay::{DialogOutcome, DismissReason};

    let (window, view) = shell(cx);
    let answer = Rc::new(Cell::new(None));
    let slot = answer.clone();
    update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .confirm_then_with_reason(destructive(), cx, move |outcome, _, _| {
                slot.set(Some(outcome));
            })
            .unwrap();
    });
    keys(window, cx, "enter");
    assert_eq!(
        answer.get(),
        Some(DialogOutcome {
            answer: false,
            reason: DismissReason::Cancel
        })
    );

    for reason in [
        DismissReason::Escape,
        DismissReason::Back,
        DismissReason::Programmatic,
    ] {
        let alert = update(&view, window, cx, |shell, _, cx| {
            shell.overlays.alert(AlertSpec::new("Saved", "Done"), cx)
        });
        let outcome = Rc::new(Cell::new(None));
        let slot = outcome.clone();
        cx.spawn(async move |_| slot.set(Some(alert.with_reason().await)))
            .detach();
        match reason {
            DismissReason::Escape => keys(window, cx, "escape"),
            DismissReason::Back => update(&view, window, cx, |_, window, cx| {
                window.dispatch_action(Box::new(DismissOverlayBack), cx);
            }),
            DismissReason::Programmatic => update(&view, window, cx, |shell, _, cx| {
                assert!(shell.overlays.dismiss_top(reason, cx));
            }),
            _ => unreachable!(),
        }
        assert_eq!(
            outcome.get(),
            Some(DialogOutcome {
                answer: false,
                reason
            })
        );
    }
}

#[gpui::test]
fn confirm_repaints_when_it_arms_even_without_motion_or_input(cx: &mut TestAppContext) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            theme: ThemeOptions {
                reduced_motion: true,
                ..ThemeOptions::default()
            },
            ..HarnessOpts::default()
        },
    );
    let answer = spawn_confirm(&view, window, cx, destructive());
    let render_count = |cx: &mut TestAppContext| view.read_with(cx, |shell, _| shell.renders.get());
    let before = render_count(cx);
    advance(cx, ARM - Duration::from_millis(1));
    assert_eq!(render_count(cx), before);
    advance(cx, Duration::from_millis(1));
    assert_eq!(render_count(cx), before + 1);
    assert_eq!(answer.get(), None);
    advance(cx, ARM);
    assert_eq!(render_count(cx), before + 1);
}

#[gpui::test]
fn a_touch_started_before_arming_is_rejected_on_release(cx: &mut TestAppContext) {
    use gpui::{TouchEvent, TouchId, TouchPhase};

    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));
    let rect = rect_of(&view, cx, confirm).unwrap();
    let position = point(px(rect.x + rect.width / 2.), px(rect.y + rect.height / 2.));
    let touch = TouchEvent {
        id: TouchId(1),
        phase: TouchPhase::Started,
        position,
        force: None,
        predicted_position: None,
    };
    visual(window, cx).simulate_event(touch.clone());
    advance(cx, ARM);
    visual(window, cx).simulate_event(TouchEvent {
        phase: TouchPhase::Ended,
        ..touch
    });
    cx.run_until_parked();
    assert_eq!(answer.get(), None);

    // Tap away from the first point so GPUI treats it as an independent gesture.
    let touch = TouchEvent {
        id: TouchId(2),
        position: point(px(rect.x + rect.width - 6.), position.y),
        ..touch
    };
    visual(window, cx).simulate_event(touch.clone());
    visual(window, cx).simulate_event(TouchEvent {
        phase: TouchPhase::Ended,
        ..touch
    });
    cx.run_until_parked();
    assert_closed_with(true, &answer, window, &view, cx);
}
