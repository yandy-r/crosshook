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
