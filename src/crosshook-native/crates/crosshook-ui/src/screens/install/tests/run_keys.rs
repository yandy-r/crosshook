//! Run executable from the keyboard and the controller (YAN-905): Escape and B on the Run
//! confirmation start nothing, and Tab reaches every enabled control of the form.

use crosshook_view_model::install::{RunField, RunIntent, RunStage};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::TestAppContext;

use super::{open, Opened};
use crate::screens::install::RUN_PREFIX;
use crate::shell::Route;

/// Opens the confirmation, dismisses it with `dismiss` and checks nothing started.
fn dismissing_starts_nothing(o: &mut Opened<'_>, dismiss: impl Fn(&mut Opened<'_>)) {
    o.send(RunIntent::RunPressed);
    assert_eq!(o.overlay_depth(), 1, "Run asks for confirmation");
    // Dismissing still answers no once Confirm has armed.
    o.cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    o.cx.run_until_parked();
    dismiss(o);
    o.cx.run_until_parked();
    assert_eq!(o.overlay_depth(), 0);
    assert_ne!(o.stage(), RunStage::Running);
    assert_eq!(o.run_tasks(), 0, "no run was started");
    assert!(
        !o.fake.calls().iter().any(|call| call.starts_with("start")),
        "{:?}",
        o.fake.calls()
    );
    let route = o.shell.read_with(o.cx, |shell, _| shell.route());
    assert_eq!(route, Route::Install, "the dialog closed, not the page");
}

#[gpui::test]
fn escape_and_gamepad_b_on_the_run_confirm_start_nothing(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fill();
    dismissing_starts_nothing(&mut o, |o| o.cx.simulate_keystrokes("escape"));
    dismissing_starts_nothing(&mut o, |o| o.cx.dispatch_action(DismissOverlayBack));

    // The same confirmation still starts the run once accepted.
    o.start();
    assert_eq!(o.run_tasks(), 1);
}

#[gpui::test]
fn tab_walks_every_run_executable_control(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fill();
    let mut expected = Vec::new();
    for field in [
        RunField::ExecutablePath,
        RunField::ProtonPath,
        RunField::PrefixPath,
        RunField::WorkingDirectory,
    ] {
        let input = format!("{RUN_PREFIX}{}", field.id());
        expected.push(format!("{input}.browse"));
        expected.push(input);
    }
    for control in ["proton_path.reload", "run", "reset"] {
        expected.push(format!("{RUN_PREFIX}{control}"));
    }

    let first = FocusId::from(format!("{RUN_PREFIX}{}", RunField::ExecutablePath.id()));
    let reached = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&first, window, cx)
    });
    assert!(reached, "the executable field is drawn");
    o.cx.run_until_parked();
    let focused = |o: &Opened<'_>| {
        o.shell.read_with(o.cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
    };
    let mut walk: Vec<String> = focused(&o).into_iter().collect();
    for _ in 0..expected.len() + 4 {
        o.cx.simulate_keystrokes("tab");
        o.cx.run_until_parked();
        walk.extend(focused(&o));
    }
    for control in &expected {
        assert!(walk.contains(control), "{control} not reached: {walk:?}");
    }
    for idle in ["cancel", "stop"] {
        let id = format!("{RUN_PREFIX}{idle}");
        assert!(
            !walk.contains(&id),
            "{id} is disabled while nothing runs: {walk:?}"
        );
    }
}
