use super::*;

fn record(pairs: &[(&str, &str)]) -> EnvVarRecord {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// A draft typed the way a user would: one added row per pair.
fn typed(pairs: &[(&str, &str)]) -> EnvironmentDraft {
    let mut draft = EnvironmentDraft::empty();
    for (key, value) in pairs {
        let id = draft.add_row();
        draft.set_key(id, *key);
        draft.set_value(id, *value);
    }
    draft
}

fn messages(draft: &EnvironmentDraft) -> Vec<Option<&'static str>> {
    draft
        .row_errors()
        .into_iter()
        .map(|error| error.map(EnvRowError::message))
        .collect()
}

fn ids(draft: &EnvironmentDraft) -> Vec<u64> {
    draft.rows.iter().map(|row| row.id.0).collect()
}

#[test]
fn from_env_vars_numbers_rows_in_record_order() {
    let draft = EnvironmentDraft::from_env_vars(&record(&[("B", "2"), ("A", "1")]));
    assert_eq!(ids(&draft), [0, 1]);
    assert_eq!(draft.next_id, 2);
    // `BTreeMap` order is the record order.
    assert_eq!(draft.rows[0].key, "A");
    assert_eq!(draft.rows[1].key, "B");
    assert_eq!(EnvironmentDraft::empty().next_id, 0);
}

#[test]
fn to_env_vars_skips_blank_keys_and_lets_a_duplicate_overwrite() {
    let draft = typed(&[
        ("", "ignored"),
        ("KEY", "first"),
        ("KEY", "second"),
        ("  ", "x"),
    ]);
    assert_eq!(draft.to_env_vars(), record(&[("KEY", "second")]));
    // Keys are saved trimmed, so a padded duplicate overwrites the plain one.
    let draft = typed(&[("FOO", "1"), (" FOO ", "2")]);
    assert_eq!(draft.to_env_vars(), record(&[("FOO", "2")]));
    let draft = typed(&[(" FOO\t", "1")]);
    assert_eq!(draft.row_error(draft.rows[0].id), None);
    assert_eq!(draft.to_env_vars(), record(&[("FOO", "1")]));
}

#[test]
fn keys_that_are_not_shell_identifiers_are_rejected() {
    for key in ["DXVK-HUD", "FOO.BAR", "1ABC", "F\u{00D6}O"] {
        let draft = typed(&[(key, "1")]);
        assert_eq!(
            draft.row_error(draft.rows[0].id),
            Some(EnvRowError::KeyInvalidName),
            "{key:?}"
        );
    }
    assert_eq!(
        EnvRowError::KeyInvalidName.message(),
        "Use letters, digits and underscores, not starting with a digit."
    );
    // `=` and NUL keep their own, earlier messages.
    let draft = typed(&[("A=B", "1"), ("A\0B", "1")]);
    assert_eq!(
        draft.row_errors(),
        [Some(EnvRowError::KeyEquals), Some(EnvRowError::KeyNul)]
    );
    for key in ["DXVK_HUD", "_X", "mangohud2"] {
        assert!(is_shell_identifier(key), "{key}");
    }
}

#[test]
fn signature_follows_the_pairs_not_the_map_instance() {
    let left = record(&[("A", "1"), ("B", "2")]);
    let right = record(&[("B", "2"), ("A", "1")]);
    assert_eq!(
        EnvironmentDraft::signature(&left),
        EnvironmentDraft::signature(&right)
    );
    assert_ne!(
        EnvironmentDraft::signature(&left),
        EnvironmentDraft::signature(&record(&[("A", "1"), ("B", "3")]))
    );
    assert_ne!(
        EnvironmentDraft::signature(&left),
        EnvironmentDraft::signature(&record(&[("A", "1")]))
    );
    // Distinct pairs never share a signature through `=` in a key or value.
    assert_ne!(
        EnvironmentDraft::signature(&record(&[("A=B", "c")])),
        EnvironmentDraft::signature(&record(&[("A", "B=c")]))
    );
}

#[test]
fn error_messages_are_classic_text() {
    for (error, message) in [
        (
            EnvRowError::DuplicateKey,
            "This key already exists in the table.",
        ),
        (
            EnvRowError::KeyEquals,
            "Use a non-empty key without \"=\" characters.",
        ),
        (EnvRowError::KeyNul, "Key cannot contain NUL characters."),
        (
            EnvRowError::KeyReserved,
            "This key is managed by CrossHook runtime and cannot be overridden.",
        ),
        (
            EnvRowError::ValueNul,
            "Value cannot contain NUL characters.",
        ),
        (
            EnvRowError::EmptyKeyWithValue,
            "Enter a variable name for this row.",
        ),
    ] {
        assert_eq!(error.message(), message);
    }
}

#[test]
fn a_blank_row_is_valid_and_a_value_without_a_name_is_not() {
    assert_eq!(messages(&typed(&[("", ""), ("  ", "   ")])), [None, None]);
    assert_eq!(
        messages(&typed(&[("", "1"), (" \t", " x ")])),
        [Some(EnvRowError::EmptyKeyWithValue.message()); 2]
    );
}

#[test]
fn duplicate_keys_flag_every_duplicate_and_win_over_other_errors() {
    assert_eq!(
        messages(&typed(&[("FOO", "1"), ("FOO", "2"), ("BAR", "3")])),
        [
            Some(EnvRowError::DuplicateKey.message()),
            Some(EnvRowError::DuplicateKey.message()),
            None,
        ]
    );
    // Trimmed keys are compared, case-sensitively.
    assert_eq!(
        messages(&typed(&[("FOO", "1"), (" FOO ", "2"), ("foo", "3")])),
        [
            Some(EnvRowError::DuplicateKey.message()),
            Some(EnvRowError::DuplicateKey.message()),
            None,
        ]
    );
    // A duplicate wins over `=`, reserved and NUL.
    assert_eq!(
        messages(&typed(&[
            ("A=B", "1"),
            ("A=B", "2"),
            ("PATH", "1"),
            ("path", "2")
        ])),
        [
            Some(EnvRowError::DuplicateKey.message()),
            Some(EnvRowError::DuplicateKey.message()),
            // `PATH` and `path` are not duplicates of each other ...
            Some(EnvRowError::KeyReserved.message()),
            Some(EnvRowError::KeyReserved.message()),
        ]
    );
}

#[test]
fn key_errors_follow_classic_order() {
    let keys = [
        ("A\0=B", EnvRowError::KeyEquals),
        ("LD_\0", EnvRowError::KeyNul),
        ("path", EnvRowError::KeyReserved),
        ("Steam_Compat_Data_Path", EnvRowError::KeyReserved),
        ("  HOME  ", EnvRowError::KeyReserved),
        ("STEAM_COMPAT_APPID", EnvRowError::KeyReserved),
        ("LD_SOMETHING", EnvRowError::KeyReserved),
    ];
    for (key, expected) in keys {
        let draft = typed(&[(key, "1")]);
        assert_eq!(messages(&draft), [Some(expected.message())], "{key:?}");
        assert_eq!(draft.row_error(EnvRowId(0)), Some(expected), "{key:?}");
    }
    // A blank key skips the key checks entirely.
    assert_eq!(messages(&typed(&[("  ", "")])), [None]);
    assert_eq!(typed(&[("  ", "")]).row_error(EnvRowId(0)), None);
}

#[test]
fn near_misses_are_valid() {
    let draft = typed(&[
        ("LD", "1"),
        ("STEAM_COMPAT", "1"),
        ("dxvk_hud", "1"),
        ("PATH_SUFFIX", "1"),
        ("DXVK_HUD", "full"),
    ]);
    assert_eq!(messages(&draft), [None; 5]);
    assert!(!draft.has_errors());
}

#[test]
fn value_errors_come_after_the_key_field() {
    assert_eq!(
        messages(&typed(&[("OK", "1\0")])),
        [Some(EnvRowError::ValueNul.message())]
    );
    // The key field is checked first.
    assert_eq!(
        messages(&typed(&[("PATH", "1\0")])),
        [Some(EnvRowError::KeyReserved.message())]
    );
    assert_eq!(
        messages(&typed(&[("", "1\0")])),
        [Some(EnvRowError::ValueNul.message())]
    );
}

#[test]
fn pending_record_is_none_while_any_row_is_invalid() {
    let valid = typed(&[("A", "1"), ("", "")]);
    assert!(!valid.has_errors());
    assert_eq!(valid.pending_record(), Some(record(&[("A", "1")])));

    let invalid = typed(&[("A", "1"), ("PATH", "2")]);
    assert!(invalid.has_errors());
    assert_eq!(invalid.pending_record(), None);

    // One invalid row is enough, wherever it sits.
    let invalid = typed(&[("", "x"), ("A", "1")]);
    assert!(invalid.has_errors());
    assert_eq!(invalid.row_error(EnvRowId(1)), None);
    assert_eq!(
        invalid.row_error(EnvRowId(0)),
        Some(EnvRowError::EmptyKeyWithValue)
    );
}

#[test]
fn an_unknown_row_has_no_error() {
    let draft = typed(&[("PATH", "1")]);
    assert_eq!(draft.row_error(EnvRowId(7)), None);
}

#[test]
fn edits_keep_row_ids_and_add_row_increments_next_id() {
    let mut draft = typed(&[("A", "1")]);
    let added = draft.add_row();
    assert_eq!(added, EnvRowId(1));
    assert_eq!(draft.next_id, 2);
    draft.set_key(added, "B");
    draft.set_value(added, "2");
    assert_eq!(draft.to_env_vars(), record(&[("A", "1"), ("B", "2")]));
    assert_eq!(ids(&draft), [0, 1], "ids are stable across edits");

    draft.remove_row(EnvRowId(0));
    assert_eq!(ids(&draft), [1]);
    // Removing a row never reuses its id.
    assert_eq!(draft.add_row(), EnvRowId(2));

    let before = draft.clone();
    draft.set_key(EnvRowId(99), "X");
    draft.set_value(EnvRowId(99), "X");
    draft.remove_row(EnvRowId(99));
    assert_eq!(draft, before, "an unknown id is a no-op");
}

#[test]
fn reduce_writes_the_record_after_each_valid_edit_and_nothing_while_invalid() {
    use crate::testing::Script;

    let alpha = record(&[("A", "1")]);
    let a_b = record(&[("A", "1"), ("B", "2")]);
    let b_only = record(&[("B", "2")]);
    Script::new(EnvironmentDraft::from_env_vars(&alpha))
        // Adding a blank row keeps the table valid, so the (unchanged)
        // record is written.
        .step(
            EnvDraftIntent::AddRow,
            [EnvDraftEffect::UpdateRecord(alpha.clone())],
        )
        .assert_state(|d| assert_eq!(ids(d), [0, 1]))
        .step(
            EnvDraftIntent::SetValue {
                id: EnvRowId(1),
                value: "2".into(),
            },
            [],
        )
        .assert_state(|d| {
            // A value without a name is invalid: nothing is written.
            assert_eq!(
                d.row_error(EnvRowId(1)),
                Some(EnvRowError::EmptyKeyWithValue)
            );
            assert_eq!(d.pending_record(), None);
        })
        .step(
            EnvDraftIntent::SetKey {
                id: EnvRowId(1),
                key: "PATH".into(),
            },
            [],
        )
        .assert_state(|d| assert_eq!(d.row_error(EnvRowId(1)), Some(EnvRowError::KeyReserved)))
        .step(
            EnvDraftIntent::SetKey {
                id: EnvRowId(1),
                key: "B".into(),
            },
            [EnvDraftEffect::UpdateRecord(a_b.clone())],
        )
        .step(
            EnvDraftIntent::RemoveRow(EnvRowId(0)),
            [EnvDraftEffect::UpdateRecord(b_only.clone())],
        )
        .assert_state(|d| assert_eq!(d.to_env_vars(), b_only))
        // Reseed never writes: the profile already holds that record.
        .step(EnvDraftIntent::Reseed(a_b.clone()), [])
        .assert_state(|d| {
            assert_eq!(d.to_env_vars(), a_b);
            assert_eq!(d.next_id, 4, "fresh ids continue after the last one");
            assert_eq!(ids(d), [2, 3]);
        })
        .step(EnvDraftIntent::Reseed(a_b.clone()), [])
        .assert_state(|d| assert_eq!(ids(d), [2, 3], "an unchanged record keeps the rows"))
        .into_inner();
}

#[test]
fn reseed_keeps_rows_for_an_equal_record_and_replaces_them_otherwise() {
    // An in-progress blank row survives a reload of the record the draft
    // already stands for.
    let mut draft = typed(&[("A", "1"), ("", "")]);
    let before = draft.clone();
    draft.reseed(&record(&[("A", "1")]));
    assert_eq!(draft, before);

    // Even an invalid draft is kept when its record matches.
    let mut draft = typed(&[("A", "1"), ("A", "2")]);
    let before = draft.clone();
    assert!(draft.has_errors());
    draft.reseed(&record(&[("A", "2")]));
    assert_eq!(draft, before);

    // A different record replaces the rows, and ids never repeat.
    let mut draft = typed(&[("A", "1")]);
    draft.reseed(&record(&[("B", "2"), ("C", "3")]));
    assert_eq!(draft.to_env_vars(), record(&[("B", "2"), ("C", "3")]));
    assert_eq!(ids(&draft), [1, 2]);
    assert_eq!(draft.next_id, 3);
    assert!(!draft.has_errors());

    draft.reseed(&EnvVarRecord::new());
    assert_eq!(draft.rows, []);
    assert_eq!(draft.next_id, 3);
}

#[test]
fn the_mirror_lists_core_reserved_keys() {
    assert_eq!(RESERVED_ENV_KEYS.len(), 12);
    assert_eq!(BLOCKED_ENV_KEY_PREFIXES, ["STEAM_COMPAT_", "LD_"]);
    assert!(is_reserved_env_key("wineprefix"));
    assert!(is_reserved_env_key(" ld_preload "));
    assert!(!is_reserved_env_key("LD"));
}

#[test]
fn whitespace_follows_classic_trim_for_zwnbsp_and_nel() {
    // JavaScript `trim()` strips U+FEFF but keeps U+0085; Rust's is the reverse.
    assert_eq!(classic_trim("\u{FEFF} KEY \u{FEFF}"), "KEY");
    assert_eq!(classic_trim("\u{0085}KEY"), "\u{0085}KEY");
    assert_eq!(classic_trim("  KEY\t"), "KEY");

    // A ZWNBSP-only key is blank: its value asks for a name and nothing saves.
    let draft = typed(&[("\u{FEFF}", "1")]);
    assert_eq!(
        draft.row_error(draft.rows[0].id),
        Some(EnvRowError::EmptyKeyWithValue)
    );
    assert!(draft.to_env_vars().is_empty());

    // A NEL key is not whitespace, so it is not blank: it is an invalid name.
    let draft = typed(&[("\u{0085}", "1")]);
    assert_eq!(
        draft.row_error(draft.rows[0].id),
        Some(EnvRowError::KeyInvalidName)
    );

    // Duplicates compare keys trimmed like JavaScript's `trim()`.
    let draft = typed(&[("A", "1"), ("\u{FEFF}A", "2")]);
    assert_eq!(
        draft.row_error(draft.rows[1].id),
        Some(EnvRowError::DuplicateKey)
    );
    assert!(is_reserved_env_key("\u{FEFF}path"));
}
