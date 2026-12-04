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
    view.update_in(cx, super::Shell::go_back);
    assert_eq!(route(&view, cx), Route::Library);
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&view, cx), Route::Health);
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 0);
}

/// Classic: components.a11y › "CommandPalette accessibility › has no axe violations when open".
#[gpui::test]
fn the_open_palette_is_a_named_modal_dialog_with_named_controls(cx: &mut TestAppContext) {
    use crate::screens::a11y_names::{audit, recorded};
    use gpui::accesskit::Role;

    cx.update(|cx| cx.set_global(crosshook_widgets::a11y::snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    cx.simulate_keystrokes("ctrl-k");
    assert_eq!(view.read_with(cx, |shell, cx| shell.overlays.depth(cx)), 1);

    let nodes = recorded(cx);
    let find = |role: Role| {
        nodes
            .iter()
            .filter(|(key, node_role, _)| key.starts_with("overlay.") && *node_role == role)
            .collect::<Vec<_>>()
    };
    let dialogs = find(Role::Dialog);
    assert_eq!(dialogs.len(), 1, "one dialog: {dialogs:?}");
    assert_eq!(dialogs[0].2, "Command palette");
    let lists = find(Role::ListBox);
    assert_eq!(lists.len(), 1, "one results list: {lists:?}");
    assert_eq!(lists[0].2, "Commands");
    let inputs = find(Role::TextInput);
    assert_eq!(inputs.len(), 1, "one query input: {inputs:?}");
    assert_eq!(inputs[0].2, "Search commands");
    let options = find(Role::ListBoxOption);
    assert!(
        options.len() >= Route::ALL.len(),
        "a result per route: {options:?}"
    );
    assert!(options.iter().all(|(_, _, name)| !name.trim().is_empty()));

    let report = audit(cx, None);
    assert!(report.interactive > 0 && report.dialogs == 1);
    report.assert_clean();
}

/// Runs frame drains until one finds nothing to do and returns the callbacks they ran in
/// total. Bounded, so an endless animation fails the test instead of hanging it.
fn drain_frames(cx: &mut gpui::VisualTestContext) -> usize {
    use super::tests::next_frame;

    let mut total = 0;
    for _ in 0..32 {
        let ran = next_frame(cx);
        if ran == 0 {
            return total;
        }
        total += ran;
    }
    panic!("the window was still requesting frames after 32 drains ({total} callbacks)");
}

/// Opens the shell with reduced motion `reduce`, optionally opens the palette first (`ctrl-k`,
/// then four fixed drains: with motion on the open never idles), sends `keystrokes`, and
/// returns the callbacks each of the next three drains ran plus the palette depth. With reduced
/// motion it also proves the window then idles (a bounded drain that finds nothing).
fn frames_after(
    cx: &mut TestAppContext,
    reduce: bool,
    keystrokes: &str,
    open_first: bool,
) -> ([usize; 3], usize) {
    use super::tests::next_frame;

    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    cx.update(|_, cx| cx.set_reduce_motion(reduce));
    focus(&view, cx, super::chrome::COMMAND_PALETTE_ID);
    assert_eq!(drain_frames(cx), 0, "the idle shell must stay idle");
    if open_first {
        cx.simulate_keystrokes("ctrl-k");
        for _ in 0..4 {
            next_frame(cx);
        }
    }
    cx.simulate_keystrokes(keystrokes);
    let depth = view.read_with(cx, |shell, cx| shell.overlays.depth(cx));
    let frames = [next_frame(cx), next_frame(cx), next_frame(cx)];
    if reduce {
        assert_eq!(
            drain_frames(cx),
            0,
            "reduced motion left an animation running"
        );
    }
    (frames, depth)
}

/// Classic: smoke.spec.ts › "reduced-motion smoke › command palette opens without animation".
///
/// With reduced motion the palette is open at once and exactly one settling frame (the first
/// draw of the new overlay) runs, then the window idles. The same open with motion on keeps
/// requesting frames (the exact counts are deterministic under gpui's test drains), so the
/// reduced bound is not vacuous.
#[gpui::test]
fn with_reduced_motion_the_palette_opens_without_an_animation(cx: &mut TestAppContext) {
    let (reduced, depth) = frames_after(cx, true, "ctrl-k", false);
    assert_eq!(depth, 1, "the palette is open immediately");
    assert_eq!(reduced, [1, 0, 0], "reduced motion: one settling frame");

    let (animated, depth) = frames_after(cx, false, "ctrl-k", false);
    assert_eq!(depth, 1);
    // The exact count with motion on depends on how many overlay elements animate; the
    // contract is only that the open keeps animating where reduced motion settles at once.
    assert!(
        animated[0] > reduced[0] && animated[1] > 0 && animated[2] > 0,
        "motion on: the open animates ({animated:?})"
    );
}

/// Classic: smoke.spec.ts › "reduced-motion smoke › command palette opens without animation"
/// (the dismiss half).
///
/// With reduced motion Escape closes the palette at once and not a single frame is requested
/// afterwards. With motion on the same Escape still requests a frame (the exit), so the zero is
/// not vacuous.
#[gpui::test]
fn with_reduced_motion_escape_closes_the_palette_and_the_window_idles(cx: &mut TestAppContext) {
    let (reduced, depth) = frames_after(cx, true, "escape", true);
    assert_eq!(depth, 0, "the palette is closed immediately");
    assert_eq!(
        reduced,
        [0, 0, 0],
        "reduced motion: closing requests no frame"
    );

    let (animated, depth) = frames_after(cx, false, "escape", true);
    assert_eq!(depth, 0);
    assert!(
        animated[0] > 0,
        "motion on: closing requests a frame ({animated:?})"
    );
}
