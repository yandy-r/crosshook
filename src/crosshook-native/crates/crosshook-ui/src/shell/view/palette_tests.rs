use std::cell::RefCell;
use std::rc::Rc;

use gpui::{IntoElement as _, TestAppContext};

use super::tests::{focus, focused, open, open_with, route, DEFAULTS};
use super::Route;

#[gpui::test]
fn filters_and_navigates_with_history_and_recency(cx: &mut TestAppContext) {
    let saved = Rc::new(RefCell::new(Vec::new()));
    let record = saved.clone();
    let (view, cx, _) = open_with(cx, DEFAULTS, (1440.0, 900.0), move |shell, _, _| {
        shell.configure_palette(vec!["route:library".into()], move |recent| {
            *record.borrow_mut() = recent;
        });
    });
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    cx.simulate_keystrokes("ctrl-k");
    assert!(focused(&view, cx).unwrap().ends_with(".query"));
    cx.simulate_input("hlth");
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&view, cx), Route::Health);
    assert_eq!(*saved.borrow(), ["route:health", "route:library"]);
    cx.simulate_keystrokes("alt-left alt-right");
    assert_eq!(route(&view, cx), Route::Health);

    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("clear recent");
    cx.simulate_keystrokes("enter");
    assert!(saved.borrow().is_empty());
}

#[gpui::test]
fn escape_closes_one_layer_at_a_time_and_restores_focus(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    view.update_in(cx, |shell, _, cx| {
        assert!(shell
            .overlays
            .open_modal(
                crosshook_widgets::overlay::ModalSpec::new("Underlying"),
                |_, _, _, _| gpui::div().into_any_element(),
                cx,
            )
            .is_some());
    });
    cx.simulate_keystrokes("ctrl-k");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 2);
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);
    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 0);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(super::chrome::COMMAND_PALETTE_ID)
    );
}

#[gpui::test]
fn home_and_end_select_palette_results_and_help_closes(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    cx.simulate_keystrokes("ctrl-k end up enter");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);
    assert!(focused(&view, cx).unwrap().ends_with(".close"));
    cx.simulate_keystrokes("escape cmd-k end home down down enter");
    assert_eq!(route(&view, cx), Route::Install);
}

#[gpui::test]
fn history_commands_are_enabled_independently(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);

    cx.simulate_keystrokes("enter");
    cx.simulate_input("go back");
    cx.simulate_keystrokes("enter");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);
    cx.simulate_keystrokes("escape");

    super::tests::navigate(&view, cx, Route::Health);
    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("go forward");
    cx.simulate_keystrokes("enter");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);
    cx.simulate_keystrokes("escape ctrl-k");
    cx.simulate_input("go back");
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&view, cx), Route::Library);
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 0);

    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("go forward");
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&view, cx), Route::Health);
}

#[gpui::test]
fn arrow_navigation_moves_focus_and_activation_after_tabbing_to_a_result(cx: &mut TestAppContext) {
    use crosshook_widgets::a11y::snapshot;

    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    cx.simulate_keystrokes("ctrl-k tab tab");
    let installed = focused(&view, cx).unwrap();
    assert!(installed.ends_with(".route:install"));

    let selected = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            let (tree, keys) = snapshot::tree(cx);
            let (id, _) = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.is_selected() == Some(true) && node.role() == gpui::Role::ListBoxOption
                })
                .expect("selected result");
            keys.into_iter().find(|(_, key_id)| key_id == id).unwrap().0
        })
    };
    assert_eq!(selected(cx), installed);
    cx.simulate_keystrokes("down");
    let browse = focused(&view, cx).unwrap();
    assert!(browse.ends_with(".route:community"));
    assert_eq!(selected(cx), browse);
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&view, cx), Route::Community);
}

#[gpui::test]
fn an_open_palette_refreshes_history_after_navigation_completes(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    super::tests::navigate(&view, cx, Route::Health);
    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("go forward");
    cx.simulate_keystrokes("enter");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);

    // A deferred history action can complete while the palette is open.
    view.update_in(cx, |shell, window, cx| shell.go_back(window, cx));
    assert_eq!(route(&view, cx), Route::Library);
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&view, cx), Route::Health);
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 0);
}
