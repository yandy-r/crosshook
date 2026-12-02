use super::*;

fn seed_with_app_id(app_id: &str) -> ProfileCreateSeed {
    ProfileCreateSeed {
        steam_app_id: Some(app_id.to_owned()),
        ..ProfileCreateSeed::default()
    }
}

fn applied(seed: &ProfileCreateSeed) -> ProfileDraft {
    let mut draft = ProfileDraft::default();
    apply_seed(&mut draft, seed);
    draft
}

#[test]
fn maps_every_seed_field_to_the_draft() {
    let seed = ProfileCreateSeed {
        suggested_name: "My Name".into(),
        game_name: "Synthetic Quest".into(),
        executable_path: "/games/sq/game.exe".into(),
        cover_art_path: "/art/cover.jpg".into(),
        portrait_art_path: "/art/portrait.jpg".into(),
        steam_app_id: Some("123456".into()),
    };
    let draft = applied(&seed);
    assert_eq!(draft.identity.name, "My Name");
    assert_eq!(draft.identity.game_name, "Synthetic Quest");
    assert_eq!(draft.identity.executable_path, "/games/sq/game.exe");
    assert_eq!(draft.media.cover_art_path, "/art/cover.jpg");
    assert_eq!(draft.media.portrait_art_path, "/art/portrait.jpg");
    assert_eq!(draft.runtime.steam_app_id, "123456");
    assert_eq!(draft.runtime.runtime_steam_app_id, "123456");
}

#[test]
fn a_suggested_name_leaves_the_game_name_alone() {
    let draft = applied(&ProfileCreateSeed {
        suggested_name: "My Name".into(),
        ..ProfileCreateSeed::default()
    });
    assert_eq!(draft.identity.name, "My Name");
    assert_eq!(draft.identity.game_name, "");
}

#[test]
fn a_non_numeric_or_too_long_app_id_is_rejected() {
    for bad in [
        "abc",
        "123abc",
        "1234567890123",
        "",
        " 123",
        "12 3",
        "١٢٣",
        "-1",
    ] {
        let draft = applied(&seed_with_app_id(bad));
        assert_eq!(draft, ProfileDraft::default(), "{bad:?}");
    }
}

#[test]
fn one_to_twelve_digits_are_accepted() {
    for good in ["123456789012", "1"] {
        let draft = applied(&seed_with_app_id(good));
        assert_eq!(draft.runtime.steam_app_id, good);
        assert_eq!(draft.runtime.runtime_steam_app_id, good);
    }
}

#[test]
fn an_empty_seed_changes_nothing() {
    assert_eq!(
        applied(&ProfileCreateSeed::default()),
        ProfileDraft::default()
    );
    let none = ProfileCreateSeed {
        steam_app_id: None,
        ..ProfileCreateSeed::default()
    };
    assert_eq!(applied(&none), ProfileDraft::default());
}

#[test]
fn empty_seed_values_keep_what_the_draft_has() {
    let mut draft = ProfileDraft::default();
    draft.identity.game_name = "Existing".into();
    draft.media.cover_art_path = "/existing.jpg".into();
    apply_seed(
        &mut draft,
        &ProfileCreateSeed {
            executable_path: "/games/x.exe".into(),
            ..ProfileCreateSeed::default()
        },
    );
    assert_eq!(draft.identity.game_name, "Existing");
    assert_eq!(draft.media.cover_art_path, "/existing.jpg");
    assert_eq!(draft.identity.executable_path, "/games/x.exe");
}

#[test]
fn the_seed_is_never_modified_and_other_sections_stay() {
    let seed = ProfileCreateSeed {
        game_name: "Some Game".into(),
        steam_app_id: Some("999".into()),
        executable_path: "/games/x.exe".into(),
        cover_art_path: "/art/cover.jpg".into(),
        portrait_art_path: "/art/portrait.jpg".into(),
        ..ProfileCreateSeed::default()
    };
    let before = seed.clone();
    let draft = applied(&seed);
    assert_eq!(seed, before);
    let blank = ProfileDraft::default();
    assert_eq!(draft.trainer, blank.trainer);
    assert_eq!(draft.runtime.launch_method, blank.runtime.launch_method);
    assert_eq!(
        draft.media.background_art_path,
        blank.media.background_art_path
    );
}
