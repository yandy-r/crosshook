//! The view modal's launch-defaults editor (Classic `CollectionLaunchDefaultsEditor`): edit
//! and save by keyboard, validation blocking the save, Reset / Clear, and the effective values
//! of a member tagged collection or inherited.

use crosshook_view_model::library::collection_defaults::{
    DefaultsEdit, EffectiveLaunch, EnvRow, LaunchDefaults, INVALID_ENV_NAME,
};

use super::view::tab_to;
use super::*;

fn open_editor(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, "nav.collection.rpg");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    tab_to(view, cx, "defaults.toggle");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn press(view: &Entity<Shell>, cx: &mut VisualTestContext, suffix: &str) {
    tab_to(view, cx, suffix);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

type DefaultsState = (
    crosshook_view_model::library::collection_defaults::DefaultsDraft,
    Option<Result<Vec<String>, String>>,
);

fn state(view: &Entity<Shell>, cx: &mut VisualTestContext) -> DefaultsState {
    view.read_with(cx, |shell, _| shell.collection_defaults_for_test())
        .expect("a view is open")
}

fn seed(store: &FakeCollections) {
    let mut store = store.0.borrow_mut();
    store.members = vec![
        ("rpg".into(), "alpha".into()),
        ("rpg".into(), "beta".into()),
    ];
    store.defaults = vec![(
        "rpg".into(),
        LaunchDefaults {
            method: Some("native".into()),
            network_isolation: None,
            env: vec![("DXVK_HUD".into(), "fps".into())],
            other_overrides: vec!["gamescope".into()],
        },
    )];
    store.effective = EffectiveLaunch {
        method: "native".into(),
        network_isolation: true,
        env: vec![
            ("DXVK_HUD".into(), "fps".into()),
            ("PROFILE_ONLY".into(), "1".into()),
        ],
    };
}

#[gpui::test]
fn the_editor_saves_its_fields_by_keyboard(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_editor(&view, cx);
    let (draft, _) = state(&view, cx);
    assert_eq!(
        draft.method.as_deref(),
        Some("native"),
        "the draft starts saved"
    );

    press(&view, cx, "defaults.method.proton_run");
    press(&view, cx, "defaults.isolation.off");
    press(&view, cx, "defaults.env.add");
    // The new row is NEW_VAR_1: rename it and give it a value.
    tab_to(&view, cx, "defaults.env.1.key");
    cx.simulate_keystrokes("backspace backspace backspace backspace backspace");
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("PROTON_LOG");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("1");
    cx.run_until_parked();
    press(&view, cx, "defaults.save");

    assert_eq!(
        store.0.borrow().saved_defaults,
        [(
            "rpg".to_owned(),
            DefaultsEdit {
                method: Some("proton_run".into()),
                network_isolation: Some(false),
                env: vec![
                    ("DXVK_HUD".into(), "fps".into()),
                    ("PROTON_LOG".into(), "1".into()),
                ],
            }
        )]
    );
    assert_eq!(depth(&view, cx), 1, "saving keeps the view open");
}

#[gpui::test]
fn a_bad_env_name_blocks_the_save(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_editor(&view, cx);
    tab_to(&view, cx, "defaults.env.0.key");
    cx.simulate_input("-BAD");
    cx.run_until_parked();
    let (draft, _) = state(&view, cx);
    assert_eq!(draft.blocked(), Some(INVALID_ENV_NAME));
    // Save is disabled, so focus traversal skips it and nothing can save.
    let save_reachable = view.update_in(cx, |shell, window, cx| {
        let id = crosshook_widgets::focus::FocusId::new(
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().replace("defaults.env.0.key", "defaults.save"))
                .unwrap_or_default(),
        );
        shell.focus_control(&id, window, cx)
    });
    assert!(!save_reachable, "Save cannot take focus while blocked");
    assert!(store.0.borrow().saved_defaults.is_empty(), "nothing saved");

    // Removing the row unblocks it.
    press(&view, cx, "defaults.env.0.remove");
    let (draft, _) = state(&view, cx);
    assert!(draft.env.is_empty());
    assert_eq!(draft.blocked(), None);
}

#[gpui::test]
fn reset_restores_the_saved_draft_and_clear_empties_it(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_editor(&view, cx);
    press(&view, cx, "defaults.clear");
    let (draft, _) = state(&view, cx);
    assert_eq!(draft, Default::default(), "Clear all empties the draft");
    press(&view, cx, "defaults.reset");
    let (draft, _) = state(&view, cx);
    assert_eq!(draft.method.as_deref(), Some("native"));
    assert_eq!(
        draft.env,
        [EnvRow {
            key: "DXVK_HUD".into(),
            value: "fps".into()
        }]
    );
    assert!(store.0.borrow().saved_defaults.is_empty(), "nothing saved");
}

#[gpui::test]
fn effective_values_are_tagged_and_follow_the_member(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_editor(&view, cx);
    let (_, lines) = state(&view, cx);
    assert_eq!(
        lines,
        Some(Ok(vec![
            "Method: native (collection)".to_owned(),
            "Network isolation: on (inherited)".to_owned(),
            "env DXVK_HUD: fps (collection)".to_owned(),
            "env PROFILE_ONLY: 1 (inherited)".to_owned(),
        ]))
    );
    assert_eq!(
        store.0.borrow().effective_reads.last(),
        Some(&("rpg".to_owned(), "alpha".to_owned()))
    );
    press(&view, cx, "defaults.effective.next");
    assert_eq!(
        store.0.borrow().effective_reads.last(),
        Some(&("rpg".to_owned(), "beta".to_owned()))
    );
}

#[gpui::test]
fn the_editor_stays_locked_until_a_save_is_read_back(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_editor(&view, cx);
    press(&view, cx, "defaults.method.proton_run");
    store.0.borrow_mut().hold_saves = true;
    press(&view, cx, "defaults.save");
    let busy = |view: &Entity<Shell>, cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| shell.collection_view_busy_for_test())
    };
    assert!(busy(&view, cx), "saving locks the editor");
    // Escape cannot close the modal mid-save.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "the modal stays for the save's result");

    let held = std::mem::take(&mut store.0.borrow_mut().held_saves);
    for sender in held {
        let _ = sender.send(());
    }
    cx.run_until_parked();
    assert!(!busy(&view, cx), "the re-read unlocks it");
    let (draft, _) = state(&view, cx);
    assert_eq!(
        draft.method.as_deref(),
        Some("proton_run"),
        "shows what was stored"
    );
}

#[gpui::test]
fn a_defaults_read_from_an_earlier_open_is_dropped(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    store.0.borrow_mut().hold_defaults = true;
    focus(&view, cx, "nav.collection.rpg");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    // The stored method changes, then the view opens again.
    store.0.borrow_mut().defaults[0].1.method = Some("steam_applaunch".into());
    focus(&view, cx, "nav.collection.rpg");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let mut held = std::mem::take(&mut store.0.borrow_mut().held_defaults);
    assert_eq!(held.len(), 2);
    let _ = held.remove(1).send(());
    cx.run_until_parked();
    let _ = held.remove(0).send(());
    cx.run_until_parked();
    let (draft, _) = state(&view, cx);
    assert_eq!(draft.method.as_deref(), Some("steam_applaunch"));
}

#[gpui::test]
fn effective_values_skip_members_the_library_does_not_list(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    store
        .0
        .borrow_mut()
        .members
        .insert(0, ("rpg".into(), "ghost".into()));
    open_editor(&view, cx);
    let reads = store.0.borrow().effective_reads.clone();
    assert!(
        reads.iter().all(|(_, name)| name != "ghost"),
        "a hidden member is never shown: {reads:?}"
    );
    assert_eq!(reads.last().map(|(_, name)| name.as_str()), Some("alpha"));
}

#[gpui::test]
fn an_effective_read_from_before_a_save_is_dropped(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    store.0.borrow_mut().hold_effective = true;
    open_editor(&view, cx);
    // The save re-reads the defaults, which asks for the effective values again.
    store.0.borrow_mut().effective.method = "proton_run".into();
    press(&view, cx, "defaults.method.proton_run");
    press(&view, cx, "defaults.save");
    // Answer the newest pending read first, then the older ones, until none is left.
    let mut answered = 0;
    loop {
        let mut held = std::mem::take(&mut store.0.borrow_mut().held_effective);
        if held.is_empty() {
            break;
        }
        while let Some(newest) = held.pop() {
            let _ = newest.send(());
            answered += 1;
            cx.run_until_parked();
        }
    }
    assert!(answered >= 2, "{answered} effective reads");
    let (_, lines) = state(&view, cx);
    let lines = lines.expect("effective lines").expect("no error");
    assert_eq!(lines[0], "Method: proton_run (collection)");
}
