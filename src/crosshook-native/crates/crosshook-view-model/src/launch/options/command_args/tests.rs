use super::*;
use crate::testing::Script;
use crate::ViewModel as _;

fn entry(id: &str, category: &str, advanced: bool, conflicts: &[&str]) -> CommandArgEntry {
    CommandArgEntry {
        id: id.into(),
        tokens: vec![format!("-{id}")],
        label: format!("Label {id}"),
        description: format!("Does {id}"),
        help_text: format!("Helps {id}"),
        category: category.into(),
        advanced,
        community: false,
        applicable_methods: vec!["proton_run".into(), "steam_applaunch".into()],
        conflicts_with: conflicts.iter().map(|c| (*c).to_owned()).collect(),
    }
}

fn catalog() -> CommandArgCatalog {
    let mut steam_only = entry("steam", "compatibility", false, &[]);
    steam_only.applicable_methods = vec!["steam_applaunch".into()];
    CommandArgCatalog::new(vec![
        entry("dx11", "graphics", false, &["dx12"]),
        entry("dx12", "graphics", false, &[]),
        entry("vk", "graphics", true, &["dx11", "ghost"]),
        steam_only,
        entry("other", "misc", false, &[]),
    ])
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn the_conflict_matrix_is_symmetric_sorted_and_keeps_unknown_targets() {
    let catalog = catalog();
    assert_eq!(catalog.conflicts_of("dx11"), ["dx12", "vk"]);
    assert_eq!(catalog.conflicts_of("dx12"), ["dx11"]);
    assert_eq!(catalog.conflicts_of("vk"), ["dx11", "ghost"]);
    assert!(catalog.conflicts_of("ghost").is_empty());
}

#[test]
fn groups_follow_the_section_and_category_order_and_skip_other_categories() {
    let catalog = catalog();
    let recommended: Vec<(ArgCategory, Vec<&str>)> = catalog
        .groups(ArgSection::Recommended)
        .into_iter()
        .map(|(c, e)| (c, e.iter().map(|e| e.id.as_str()).collect()))
        .collect();
    assert_eq!(
        recommended,
        [
            (ArgCategory::Graphics, vec!["dx11", "dx12"]),
            (ArgCategory::Compatibility, vec!["steam"]),
        ]
    );
    assert_eq!(catalog.groups(ArgSection::Advanced).len(), 1);
    assert_eq!(catalog.section_len(ArgSection::Advanced), 1);
}

#[test]
fn toggling_appends_removes_and_refuses_a_conflict_with_classic_copy() {
    let catalog = catalog();
    assert_eq!(catalog.toggle(&[], "dx11", true), Ok(ids(&["dx11"])));
    assert_eq!(
        catalog.toggle(&ids(&["dx11", "dx11", "gone"]), "steam", true),
        Ok(ids(&["dx11", "steam"]))
    );
    assert_eq!(
        catalog.toggle(&ids(&["dx11", "steam"]), "dx11", false),
        Ok(ids(&["steam"]))
    );
    assert_eq!(
        catalog.toggle(&ids(&["dx11"]), "dx12", true),
        Err(ToggleBlocked {
            label: "Conflicting argument blocked",
            detail: "Disable Label dx11 before enabling Label dx12.".into(),
        })
    );
}

#[test]
fn rows_carry_the_classic_pills_per_method_and_conflict() {
    let catalog = catalog();
    let enabled = ids(&["dx11"]);
    let dx12 = catalog
        .row("dx12", &enabled, LaunchMethod::ProtonRun)
        .unwrap();
    assert!(!dx12.enabled && dx12.disabled);
    assert_eq!(dx12.disabled_reason, Some("Resolve conflict first"));
    assert_eq!(dx12.blocked_by, ["Label dx11"]);
    assert_eq!(dx12.conflict_labels, ["Label dx11"]);
    let dx11 = catalog
        .row("dx11", &enabled, LaunchMethod::ProtonRun)
        .unwrap();
    assert!(dx11.enabled && !dx11.disabled && dx11.blocked_by.is_empty());
    assert_eq!(dx11.conflict_labels, ["Label dx12", "Label vk"]);
    let steam = catalog.row("steam", &[], LaunchMethod::ProtonRun).unwrap();
    assert_eq!(steam.disabled_reason, Some("Unavailable"));
    let native = catalog.row("dx12", &[], LaunchMethod::Native).unwrap();
    assert_eq!(native.disabled_reason, Some("Not for this method"));
    assert!(catalog.row("ghost", &[], LaunchMethod::ProtonRun).is_none());
}

#[test]
fn group_warnings_name_each_enabled_conflict_once() {
    let catalog = catalog();
    let enabled = ids(&["dx11", "dx12", "vk"]);
    assert_eq!(
        catalog.selected_conflicts(&enabled),
        [
            ("dx11".to_owned(), "dx12".to_owned()),
            ("dx11".to_owned(), "vk".to_owned())
        ]
    );
    assert_eq!(
        catalog
            .group_warning(ArgSection::Recommended, ArgCategory::Graphics, &enabled)
            .as_deref(),
        Some("Label dx11 conflicts with Label dx12. Label dx11 conflicts with Label vk.")
    );
    assert_eq!(
        catalog.group_warning(
            ArgSection::Recommended,
            ArgCategory::Compatibility,
            &enabled
        ),
        None
    );
}

#[test]
fn labels_and_counts_read_as_classic_writes_them() {
    let labels = |list: &[&str]| format_conflict_labels(&ids(list));
    assert_eq!(labels(&[]), "");
    assert_eq!(labels(&["A"]), "A");
    assert_eq!(labels(&["A", "B"]), "A or B");
    assert_eq!(labels(&["A", "B", "C"]), "A, B, or C");
    assert_eq!(
        count_label(1, "custom token", "custom tokens"),
        "1 custom token"
    );
    assert_eq!(
        count_label(0, "custom token", "custom tokens"),
        "0 custom tokens"
    );
}

#[test]
fn save_normalization_dedupes_ids_and_drops_blank_tokens() {
    let args = CommandArgs {
        enabled_argument_ids: ids(&["dx11", "gone", "dx11"]),
        custom_args: ids(&["-a", "  ", "", "-b"]),
    };
    assert_eq!(
        args.normalized_for_save(Some(&catalog())),
        CommandArgs {
            enabled_argument_ids: ids(&["dx11"]),
            custom_args: ids(&["-a", "-b"]),
        }
    );
    assert_eq!(
        args.normalized_for_save(None).enabled_argument_ids,
        ids(&["dx11", "gone"])
    );
}

#[test]
fn custom_token_errors_match_classic() {
    assert_eq!(custom_token_error(""), None);
    assert_eq!(custom_token_error("--nolauncher"), None);
    assert_eq!(
        custom_token_error("   ").as_deref(),
        Some("Custom argument tokens cannot be empty or whitespace-only.")
    );
    assert_eq!(
        custom_token_error("a\tb").as_deref(),
        Some("Custom argument tokens cannot contain control characters.")
    );
    assert_eq!(
        custom_token_error("a\u{7f}").as_deref(),
        Some("Custom argument tokens cannot contain control characters.")
    );
    assert!(custom_token_error(&"x".repeat(512)).is_none());
    assert_eq!(
        custom_token_error(&"x".repeat(513)).as_deref(),
        Some("Custom argument tokens must be 512 characters or fewer.")
    );
}

#[test]
fn custom_rows_edit_move_and_report_only_while_valid() {
    let draft = CustomTokensDraft::from_args(&ids(&["-a", "-b"]));
    let [a, b] = [draft.rows()[0].id, draft.rows()[1].id];
    let set = |id, value: &str| CustomTokensIntent::Set {
        id,
        value: value.into(),
    };
    Script::new(draft)
        .step(
            CustomTokensIntent::Move { id: b, up: true },
            [CustomTokensEffect::Moved],
        )
        .assert_state(|d| assert_eq!(d.values(), ids(&["-b", "-a"])))
        .step(CustomTokensIntent::Move { id: b, up: true }, [])
        .step(CustomTokensIntent::Move { id: a, up: false }, [])
        .step(
            CustomTokensIntent::Add,
            [CustomTokensEffect::Added { id: b + 1 }],
        )
        .assert_state(|d| {
            assert_eq!(d.pending(), Some(ids(&["-b", "-a", ""])));
            assert_eq!(d.filled(), 2);
        })
        .step(set(b + 1, " "), [])
        .assert_state(|d| assert_eq!(d.pending(), None))
        .step(CustomTokensIntent::Remove { id: b + 1 }, [])
        .assert_state(|d| assert_eq!(d.pending(), Some(ids(&["-b", "-a"]))))
        // The same values keep the rows (and their ids); new values reseed.
        .step(CustomTokensIntent::Reseed(ids(&["-b", "-a"])), [])
        .assert_state(|d| assert_eq!(d.rows()[0].id, b))
        .step(CustomTokensIntent::Reseed(ids(&["-c"])), [])
        .assert_state(|d| assert_eq!(d.values(), ids(&["-c"])))
        .into_inner();
}

#[test]
fn the_tooltip_lists_classics_sections_and_notes() {
    let catalog = catalog();
    let enabled = ids(&["dx11"]);
    let row = catalog
        .row("dx12", &enabled, LaunchMethod::ProtonRun)
        .unwrap();
    let text = tooltip_text(catalog.entry("dx12").unwrap(), &row);
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        [
            "Label dx12",
            "What it does",
            "Does dx12",
            "When it helps",
            "Helps dx12",
            "Argv tokens",
            "-dx12",
            "Selection is currently blocked by Label dx11.",
            "Conflict note: Label dx11 should not be enabled together with this argument.",
        ]
    );
}

#[test]
fn save_normalization_trims_tokens_as_classic_trim_does() {
    let args = CommandArgs {
        enabled_argument_ids: Vec::new(),
        custom_args: ids(&["  -a ", "", "\u{FEFF}", "\u{FEFF}-b"]),
    };
    assert_eq!(
        args.normalized_for_save(None).custom_args,
        ids(&["-a", "-b"])
    );
    assert_eq!(normalize_custom_args(&ids(&[" x ", " "])), ids(&["x"]));
}

#[test]
fn rows_stand_for_their_normalized_tokens() {
    let mut draft = CustomTokensDraft::from_args(&ids(&["-a", "-b"]));
    let id = draft.rows()[1].id;
    // Cleared to retype, or padded: still what a save writes.
    draft.reduce(CustomTokensIntent::Set {
        id,
        value: String::new(),
    });
    assert!(draft.stands_for(&ids(&["-a"])));
    draft.reduce(CustomTokensIntent::Set {
        id,
        value: " -b ".into(),
    });
    assert!(draft.stands_for(&ids(&["-a", "-b"])));
    assert!(!draft.stands_for(&ids(&["-a"])));
}

#[test]
fn token_checks_also_refuse_what_core_refuses() {
    // UTF-16 units first (Classic): 256 astral characters are 512 units.
    let astral = "\u{1F600}".repeat(256);
    assert_eq!(
        custom_token_error(&astral).as_deref(),
        Some("Custom argument tokens must be 512 bytes or fewer.")
    );
    assert!(custom_token_error(&"\u{1F600}".repeat(257))
        .is_some_and(|error| error.contains("512 characters")));
    // 200 CJK characters: 200 UTF-16 units, 600 bytes.
    assert!(custom_token_error(&"漢".repeat(200)).is_some_and(|error| error.contains("512 bytes")));
    assert!(custom_token_error(&"漢".repeat(170)).is_none());
    // A C1 control (U+0085) is a control character to core.
    assert_eq!(
        custom_token_error("-a\u{0085}b").as_deref(),
        Some("Custom argument tokens cannot contain control characters.")
    );
    // U+FEFF alone is whitespace to Classic.
    assert_eq!(
        custom_token_error("\u{FEFF}").as_deref(),
        Some("Custom argument tokens cannot be empty or whitespace-only.")
    );
}

#[test]
fn blocked_by_lists_blockers_in_enable_order() {
    let catalog = CommandArgCatalog::new(vec![
        entry("a", "graphics", false, &["c"]),
        entry("b", "graphics", false, &["c"]),
        entry("c", "graphics", false, &[]),
    ]);
    let row = catalog
        .row("c", &ids(&["b", "a"]), LaunchMethod::ProtonRun)
        .expect("row");
    assert_eq!(row.blocked_by, ["Label b", "Label a"]);
}
