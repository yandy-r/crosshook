//! YAN-2823: the Environment table's inputs carry Classic's precedence help
//! (`aria-describedby` there): a cell that takes focus speaks it through the
//! installed announcer, and the table passes the accessibility audit.

use crosshook_view_model::launch::options::LaunchSubTab;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::a11y::{audit, install_expanded_announcer, snapshot, Announcer};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::Politeness;
use gpui::{AppContext as _, TestAppContext};

use super::super::environment_tab::view::HELP;
use super::drawn;
use super::{profile, record, tabs_with, Fake};

#[gpui::test]
fn a_focused_variable_cell_speaks_the_precedence_help(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_HUD", "1")]));
    let tabs = tabs_with(&fake, cx);
    let (sim, harness) = drawn::open_tabs_at(&tabs, (960., 1200.), cx);
    let announcer = cx.update(|cx| {
        let announcer = Announcer::new(cx);
        install_expanded_announcer(&announcer, cx);
        announcer
    });
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::Environment, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    // gpui reports focus changes only for the active window.
    cx.update_window(sim.window(), |_, window, _| window.activate_window())
        .expect("window");
    sim.render(cx);
    assert_eq!(spoken(&announcer, cx), None);

    let cell = FocusId::from("launch.options.environment.vars.0.key".to_owned());
    cx.update_window(sim.window(), |_, window, cx| {
        harness.update(cx, |h, cx| assert!(h.focus.focus(&cell, window, cx)));
    })
    .expect("window");
    sim.render(cx);
    cx.run_until_parked();
    assert_eq!(spoken(&announcer, cx).as_deref(), Some(HELP));

    let (update, keys) = cx
        .update_window(sim.window(), |_, _, cx| snapshot::tree(cx))
        .expect("window");
    audit::audit(&update, &keys, Some("launch.options.environment")).assert_clean();
}

/// The message the polite region shows now.
fn spoken(announcer: &Announcer, cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| {
        announcer
            .current(Politeness::Polite, cx)
            .map(|m| m.text.to_string())
    })
}
