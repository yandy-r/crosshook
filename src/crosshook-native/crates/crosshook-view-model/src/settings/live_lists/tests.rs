//! Selector tests mirror Classic `ProtonManagerDefaultsSection`,
//! `PrefixDependenciesSection`, `RecentFilesSection` and `format.ts`.

use super::*;

fn provider(id: &str, name: &str, install: bool) -> ProviderEntry {
    ProviderEntry {
        id: id.into(),
        display_name: name.into(),
        supports_install: install,
    }
}

fn root(path: &str, writable: bool) -> RootEntry {
    RootEntry {
        path: path.into(),
        writable,
    }
}

fn live(providers: Option<Vec<ProviderEntry>>, roots: Option<Vec<RootEntry>>) -> LiveData {
    LiveData {
        providers,
        roots,
        protontricks: None,
    }
}

fn labels(list: &ChoiceList) -> Vec<&str> {
    list.options.iter().map(|c| c.label.as_str()).collect()
}

#[test]
fn providers_list_auto_then_installable_entries_only() {
    let data = live(
        Some(vec![
            provider("ge-proton", "GE-Proton", true),
            provider("boxtron", "Boxtron", false),
            provider("proton-cachyos", "Proton-CachyOS", true),
        ]),
        None,
    );
    let list = provider_choices(Some(&data), "ge-proton");
    assert_eq!(
        labels(&list),
        ["Auto (first available)", "GE-Proton", "Proton-CachyOS"]
    );
    assert!(!list.disabled);
    assert_eq!(list.note, None);
    assert_eq!(list.selected("ge-proton"), Some(1));
    assert_eq!(list.selected(""), Some(0));
}

#[test]
fn a_failed_or_empty_catalog_falls_back_to_the_saved_provider() {
    for providers in [None, Some(Vec::new())] {
        let data = live(providers, None);
        let list = provider_choices(Some(&data), "ge-proton");
        assert_eq!(
            labels(&list),
            [
                "Auto (first available)",
                "ge-proton (saved but unavailable)"
            ]
        );
        assert!(list.disabled);
        assert_eq!(list.note, Some(PROVIDER_UNAVAILABLE_NOTE));
        assert_eq!(list.selected("ge-proton"), Some(1));
    }
}

#[test]
fn no_saved_provider_means_auto_only_and_disabled_without_a_note() {
    for providers in [None, Some(Vec::new())] {
        let list = provider_choices(Some(&live(providers, None)), "  ");
        assert_eq!(labels(&list), ["Auto (first available)"]);
        assert!(list.disabled);
        assert_eq!(list.note, None);
    }
}

#[test]
fn before_the_first_answer_the_selects_are_auto_only_and_disabled() {
    let providers = provider_choices(None, "ge-proton");
    assert_eq!(labels(&providers), ["Auto (first available)"]);
    assert!(providers.disabled);
    assert_eq!(providers.note, None);
    let roots = install_root_choices(None, "/r");
    assert_eq!(labels(&roots), ["Auto-pick (first writable)"]);
    assert!(roots.disabled);
}

#[test]
fn read_only_roots_are_labelled_and_not_pickable() {
    let data = live(
        None,
        Some(vec![
            root("/home/u/.steam/root/compatibilitytools.d", true),
            root("/usr/share/steam/compatibilitytools.d", false),
        ]),
    );
    let list = install_root_choices(Some(&data), "");
    assert_eq!(
        labels(&list),
        [
            "Auto-pick (first writable)",
            "/home/u/.steam/root/compatibilitytools.d",
            "/usr/share/steam/compatibilitytools.d (read-only)",
        ]
    );
    assert_eq!(
        list.options.iter().map(|c| c.disabled).collect::<Vec<_>>(),
        [false, false, true]
    );
    assert!(!list.disabled);
    assert_eq!(list.selected(""), Some(0));
}

#[test]
fn a_failed_or_empty_root_list_falls_back_to_the_saved_root() {
    for roots in [None, Some(Vec::new())] {
        let list = install_root_choices(Some(&live(None, roots)), "/mnt/tools");
        assert_eq!(
            labels(&list),
            ["Auto-pick (first writable)", "/mnt/tools (read-only)"]
        );
        assert!(list.disabled);
        assert_eq!(list.note, Some(ROOT_UNAVAILABLE_NOTE));
    }
    let list = install_root_choices(Some(&live(None, None)), "");
    assert_eq!(labels(&list), ["Auto-pick (first writable)"]);
    assert_eq!(list.note, None);
}

#[test]
fn detection_caption_matches_classic_and_hides_on_failure() {
    let mut data = LiveData::default();
    assert_eq!(protontricks_status(None), None);
    assert_eq!(protontricks_status(Some(&data)), None);
    data.protontricks = Some(ToolDetection::Found {
        binary_name: "protontricks".into(),
        source: "host_path".into(),
    });
    assert_eq!(
        protontricks_status(Some(&data)),
        Some((
            true,
            "Binary found: protontricks (source: host_path)".to_owned()
        ))
    );
    data.protontricks = Some(ToolDetection::NotFound);
    assert_eq!(
        protontricks_status(Some(&data)),
        Some((
            false,
            "No winetricks or protontricks binary found".to_owned()
        ))
    );
}

#[test]
fn recent_meta_and_empty_help_match_classic() {
    assert_eq!(recent_meta(0, 10), "No entries yet");
    assert_eq!(recent_meta(3, 10), "Recent paths (3)");
    assert_eq!(recent_meta(10, 10), "Recent paths (10)");
    assert_eq!(recent_meta(12, 10), "Recent paths showing 10 of 12");
    assert_eq!(recent_meta(12, 0), "Recent paths (12)");
    assert_eq!(
        recent_empty_help("DLLs"),
        "CrossHook will remember recently used dlls here once they are saved or loaded."
    );
}

#[test]
fn truncate_path_keeps_head_and_tail_past_96_characters() {
    assert_eq!(truncate_path("  /games/a.exe  "), "/games/a.exe");
    let exact = "a".repeat(96);
    assert_eq!(truncate_path(&exact), exact);
    let long: String = (0..120)
        .map(|i| char::from(b'a' + (i % 26) as u8))
        .collect();
    let cut = truncate_path(&long);
    assert_eq!(cut.chars().count(), 40 + 3 + 48);
    assert!(cut.starts_with(&long[..40]));
    assert!(cut.ends_with(&long[72..]));
    assert_eq!(&cut[40..43], "...");
    // Multi-byte paths are cut on characters, never inside one.
    let wide = "é".repeat(100);
    assert_eq!(truncate_path(&wide).chars().count(), 91);
}

#[test]
fn live_state_drops_answers_older_than_the_newest_applied() {
    let mut state = LiveState::default();
    assert_eq!(state.data(), None);
    let (first, second) = (state.request(), state.request());
    assert_eq!((first, second), (1, 2));
    let newer = live(Some(Vec::new()), None);
    state.accept(second, newer.clone());
    state.accept(first, LiveData::default());
    assert_eq!(state.data(), Some(&newer));
    let third = state.request();
    state.accept(third, LiveData::default());
    assert_eq!(state.data(), Some(&LiveData::default()));
}
