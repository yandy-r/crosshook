use super::*;

fn pair(key: &str, value: &str) -> (String, String) {
    (key.to_owned(), value.to_owned())
}

fn row(key: &str, value: &str) -> EnvRow {
    EnvRow {
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

#[test]
fn env_names_follow_the_shell_rule() {
    for good in ["A", "_x", "DXVK_HUD", "a1"] {
        assert!(is_env_name(good), "{good}");
    }
    for bad in ["", "1A", "A-B", "A=B", "A B", "É"] {
        assert!(!is_env_name(bad), "{bad}");
    }
}

#[test]
fn a_draft_starts_from_the_saved_defaults() {
    let saved = LaunchDefaults {
        method: Some("  ".to_owned()),
        network_isolation: Some(true),
        env: vec![pair("A", "1")],
        other_overrides: vec!["gamescope".to_owned()],
    };
    let draft = DefaultsDraft::from_saved(&saved);
    assert_eq!(draft.method, None, "a blank method inherits");
    assert_eq!(draft.network_isolation, Some(true));
    assert_eq!(draft.env, vec![row("A", "1")]);
    assert!(saved.is_active());
    assert!(!LaunchDefaults::default().is_active());
}

#[test]
fn new_rows_take_the_first_free_name() {
    let mut draft = DefaultsDraft {
        env: vec![row("NEW_VAR_1", ""), row(" NEW_VAR_3 ", "")],
        ..DefaultsDraft::default()
    };
    draft.add_env_row();
    draft.add_env_row();
    let keys: Vec<&str> = draft.env.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["NEW_VAR_1", " NEW_VAR_3 ", "NEW_VAR_2", "NEW_VAR_4"]);
}

#[test]
fn a_blank_or_bad_name_blocks_the_save() {
    let mut draft = DefaultsDraft {
        env: vec![row("GOOD", "1")],
        ..DefaultsDraft::default()
    };
    assert_eq!(draft.blocked(), None);
    draft.env.push(row("BAD-NAME", ""));
    assert_eq!(draft.blocked(), Some(INVALID_ENV_NAME));
    draft.env.push(row("  ", ""));
    assert_eq!(draft.blocked(), Some(MISSING_ENV_NAME), "missing wins");
}

#[test]
fn the_edit_trims_names_and_a_later_row_wins() {
    let draft = DefaultsDraft {
        method: Some(" ".to_owned()),
        network_isolation: Some(false),
        env: vec![
            row(" B ", "1"),
            row("A", "x"),
            row("B", "2"),
            row("", "dropped"),
        ],
    };
    assert_eq!(
        draft.edit(),
        DefaultsEdit {
            method: None,
            network_isolation: Some(false),
            env: vec![pair("A", "x"), pair("B", "2")],
        }
    );
}

#[test]
fn effective_rows_tag_collection_values_and_inherited_ones() {
    let saved = LaunchDefaults {
        method: Some("proton_run".to_owned()),
        network_isolation: None,
        env: vec![pair("DXVK_HUD", "fps")],
        other_overrides: Vec::new(),
    };
    let effective = EffectiveLaunch {
        method: "proton_run".to_owned(),
        network_isolation: true,
        env: vec![pair("DXVK_HUD", "fps"), pair("PROFILE_ONLY", "1")],
    };
    let rows = effective_rows(&effective, &saved);
    let tags: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|row| (row.label.as_str(), row.value.as_str(), row.source.label()))
        .collect();
    assert_eq!(
        tags,
        [
            ("Method", "proton_run", "collection"),
            ("Network isolation", "on", "inherited"),
            ("env DXVK_HUD", "fps", "collection"),
            ("env PROFILE_ONLY", "1", "inherited"),
        ]
    );
}

#[test]
fn an_unset_method_reads_not_set() {
    let rows = effective_rows(&EffectiveLaunch::default(), &LaunchDefaults::default());
    assert_eq!(rows[0].value, "(not set)");
    assert_eq!(rows[0].source, Source::Inherited);
    assert_eq!(rows[1].value, "off");
}
