use super::*;
use crate::launch::LaunchMethod::{Native, ProtonRun, SteamApplaunch};

const METHODS: [LaunchMethod; 3] = [ProtonRun, SteamApplaunch, Native];

/// A draft where every field the wizard reads is filled in.
fn filled() -> ProfileDraft {
    let mut draft = ProfileDraft::default();
    for field in [
        ProfileField::ProfileName,
        ProfileField::GameName,
        ProfileField::ExecutablePath,
        ProfileField::SteamAppId,
        ProfileField::SteamCompatdataPath,
        ProfileField::SteamProtonPath,
        ProfileField::RuntimePrefixPath,
        ProfileField::RuntimeProtonPath,
    ] {
        *draft.text_mut(field).unwrap() = "value".to_owned();
    }
    draft
}

fn ids(fields: &[RequiredField]) -> Vec<&'static str> {
    fields.iter().map(|field| field.id).collect()
}

fn expected_ids(method: LaunchMethod) -> Vec<&'static str> {
    let mut ids = vec![
        "profile-name",
        "game-name",
        "game-executable-path",
        "runner-method",
    ];
    match method {
        SteamApplaunch => {
            ids.extend(["steam-app-id", "steam-compatdata-path", "steam-proton-path"]);
        }
        ProtonRun => ids.extend(["runtime-prefix-path", "runtime-proton-path"]),
        Native => {}
    }
    ids
}

/// Every id with the field it reads and its label (Classic order).
const RULES: [(&str, &str, ProfileField); 8] = [
    ("profile-name", "Profile name", ProfileField::ProfileName),
    ("game-name", "Game name", ProfileField::GameName),
    (
        "game-executable-path",
        "Game executable path",
        ProfileField::ExecutablePath,
    ),
    ("steam-app-id", "Steam App ID", ProfileField::SteamAppId),
    (
        "steam-compatdata-path",
        "Steam prefix (compatdata) path",
        ProfileField::SteamCompatdataPath,
    ),
    (
        "steam-proton-path",
        "Proton path",
        ProfileField::SteamProtonPath,
    ),
    (
        "runtime-prefix-path",
        "Proton prefix path",
        ProfileField::RuntimePrefixPath,
    ),
    (
        "runtime-proton-path",
        "Proton path",
        ProfileField::RuntimeProtonPath,
    ),
];

#[test]
fn rows_and_order_per_method_match_classic() {
    for method in METHODS {
        assert_eq!(
            ids(&required_fields(&filled(), method)),
            expected_ids(method),
            "{method:?}"
        );
    }
}

#[test]
fn labels_are_verbatim() {
    let labels = |method| -> Vec<_> {
        required_fields(&filled(), method)
            .iter()
            .map(|field| field.label)
            .collect()
    };
    assert_eq!(
        labels(SteamApplaunch),
        [
            "Profile name",
            "Game name",
            "Game executable path",
            "Runner method",
            "Steam App ID",
            "Steam prefix (compatdata) path",
            "Proton path"
        ]
    );
    assert_eq!(
        labels(ProtonRun),
        [
            "Profile name",
            "Game name",
            "Game executable path",
            "Runner method",
            "Proton prefix path",
            "Proton path"
        ]
    );
    assert_eq!(labels(Native).len(), 4);
}

#[test]
fn a_filled_draft_is_ready_for_every_method() {
    for method in METHODS {
        let fields = required_fields(&filled(), method);
        assert!(all_satisfied(&fields), "{method:?}");
        assert_eq!(first_missing(&fields), None);
    }
}

#[test]
fn each_field_blank_whitespace_or_filled_per_method() {
    for method in METHODS {
        let applies = expected_ids(method);
        for (id, _, field) in RULES.iter().filter(|(id, ..)| applies.contains(id)) {
            for (value, satisfied) in [
                ("", false),
                (" ", false),
                ("\t \n", false),
                ("  x  ", true),
                ("/games/g.exe", true),
            ] {
                let mut draft = filled();
                *draft.text_mut(*field).unwrap() = value.to_owned();
                let fields = required_fields(&draft, method);
                let row = fields.iter().find(|row| row.id == *id).unwrap();
                assert_eq!(row.satisfied, satisfied, "{method:?} {id} {value:?}");
                assert_eq!(all_satisfied(&fields), satisfied, "{method:?} {id}");
                assert_eq!(first_missing(&fields), (!satisfied).then_some(*id));
            }
        }
    }
}

#[test]
fn fields_of_other_methods_never_block() {
    let mut draft = filled();
    for field in [
        ProfileField::SteamAppId,
        ProfileField::SteamCompatdataPath,
        ProfileField::SteamProtonPath,
    ] {
        draft.text_mut(field).unwrap().clear();
    }
    assert!(all_satisfied(&required_fields(&draft, ProtonRun)));
    assert!(all_satisfied(&required_fields(&draft, Native)));

    let mut draft = filled();
    for field in [
        ProfileField::RuntimePrefixPath,
        ProfileField::RuntimeProtonPath,
    ] {
        draft.text_mut(field).unwrap().clear();
    }
    assert!(all_satisfied(&required_fields(&draft, SteamApplaunch)));
    assert!(all_satisfied(&required_fields(&draft, Native)));
}

#[test]
fn the_runner_method_is_always_satisfied() {
    for method in METHODS {
        let fields = required_fields(&ProfileDraft::default(), method);
        assert!(fields
            .iter()
            .any(|f| f.id == "runner-method" && f.satisfied));
    }
}

#[test]
fn first_missing_follows_list_order() {
    let mut draft = ProfileDraft::default();
    let fields = required_fields(&draft, ProtonRun);
    assert_eq!(first_missing(&fields), Some("profile-name"));
    draft.identity.name = "Game".into();
    assert_eq!(
        first_missing(&required_fields(&draft, ProtonRun)),
        Some("game-name")
    );
    draft.identity.game_name = "Game".into();
    assert_eq!(
        first_missing(&required_fields(&draft, ProtonRun)),
        Some("game-executable-path")
    );
    draft.identity.executable_path = "/g.exe".into();
    assert_eq!(first_missing(&required_fields(&draft, Native)), None);
    assert_eq!(
        first_missing(&required_fields(&draft, ProtonRun)),
        Some("runtime-prefix-path")
    );
}

#[test]
fn badges_read_ready_or_missing() {
    let ready = RequiredField {
        id: "x",
        label: "X",
        field: ProfileField::ProfileName,
        satisfied: true,
    };
    let missing = RequiredField {
        id: "x",
        label: "X",
        field: ProfileField::ProfileName,
        satisfied: false,
    };
    assert_eq!((ready.glyph(), ready.status_label()), ("\u{2713}", "Ready"));
    assert_eq!(
        (missing.glyph(), missing.status_label()),
        ("\u{2717}", "Missing")
    );
}
