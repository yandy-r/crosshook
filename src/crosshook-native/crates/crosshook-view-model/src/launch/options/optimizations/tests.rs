use super::*;

fn entry(id: &str, category: &str, advanced: bool) -> OptimizationEntry {
    OptimizationEntry {
        id: id.into(),
        label: id.to_uppercase(),
        description: format!("{id} does a thing."),
        help_text: format!("{id} helps sometimes."),
        category: category.into(),
        advanced,
        applicable_methods: vec!["proton_run".into(), "steam_applaunch".into()],
        ..OptimizationEntry::default()
    }
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

fn catalog() -> OptimizationCatalog {
    let mut a = entry("a", "input", false);
    a.conflicts_with = ids(&["b"]);
    let b = entry("b", "input", false);
    let mut c = entry("c", "performance", true);
    c.required_binary = "gamemoderun".into();
    c.community = true;
    let mut d = entry("d", "graphics", false);
    d.target_gpu_vendor = "nvidia".into();
    d.applicable_methods = ids(&["proton_run"]);
    let e = entry("e", "unknown_category", false);
    OptimizationCatalog::new(vec![a, b, c, d, e])
}

fn missing_gamemode() -> Vec<CapabilityStatus> {
    vec![CapabilityStatus {
        id: "gamemode".into(),
        unavailable: true,
        rationale: Some("GameMode is not installed.".into()),
        missing_tool_ids: ids(&["gamemode"]),
        install_command: Some("sudo apt install gamemode".into()),
        docs_url: None,
    }]
}

#[test]
fn groups_follow_the_category_order_and_skip_unknown_categories() {
    let catalog = catalog();
    let common: Vec<_> = catalog
        .groups(OptimizationSection::Recommended)
        .into_iter()
        .map(|(category, entries)| {
            (
                category,
                entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        common,
        [
            (OptimizationCategory::Input, vec!["a", "b"]),
            (OptimizationCategory::Graphics, vec!["d"]),
        ]
    );
    assert_eq!(catalog.section_len(OptimizationSection::Recommended), 4);
    assert_eq!(catalog.section_len(OptimizationSection::Advanced), 1);
    assert_eq!(OptimizationCategory::Input.label(), "Input & Controller");
}

#[test]
fn counts_take_known_ids_once() {
    let counts = catalog().counts(&ids(&["a", "c", "a", "ghost"]));
    assert_eq!(
        counts,
        OptimizationCounts {
            enabled: 2,
            common: 1,
            advanced: 1
        }
    );
}

#[test]
fn a_conflicting_toggle_is_refused_with_classic_copy() {
    let catalog = catalog();
    let blocked = catalog.toggle(&ids(&["a"]), "b", true).unwrap_err();
    assert_eq!(blocked.label, "Conflicting option blocked");
    assert_eq!(blocked.detail, "Disable A before enabling B.");
    assert_eq!(
        catalog.toggle(&ids(&["a", "ghost"]), "d", true).unwrap(),
        ids(&["a", "d"])
    );
    assert_eq!(
        catalog.toggle(&ids(&["a", "d"]), "a", false).unwrap(),
        ids(&["d"])
    );
}

#[test]
fn rows_explain_why_they_are_disabled() {
    let catalog = catalog();
    let blocked = catalog
        .row("b", &ids(&["a"]), LaunchMethod::ProtonRun, &[])
        .unwrap();
    assert!(blocked.disabled);
    assert_eq!(blocked.disabled_reason, Some("Resolve conflict first"));
    assert_eq!(blocked.blocked_by, ["A"]);
    assert_eq!(blocked.conflict_labels, ["A"]);

    let tool = catalog
        .row("c", &[], LaunchMethod::ProtonRun, &missing_gamemode())
        .unwrap();
    assert_eq!(tool.disabled_reason, Some("Host tool missing"));
    let missing = tool.missing_tool.unwrap();
    assert_eq!(
        missing.rationale.as_deref(),
        Some("GameMode is not installed.")
    );
    assert_eq!(
        missing.install_command.as_deref(),
        Some("sudo apt install gamemode")
    );

    let steam_only = catalog
        .row("d", &[], LaunchMethod::SteamApplaunch, &[])
        .unwrap();
    assert_eq!(steam_only.disabled_reason, Some("Unavailable"));
    assert_eq!(steam_only.vendor, Some("NVIDIA"));

    let native = catalog.row("a", &[], LaunchMethod::Native, &[]).unwrap();
    assert_eq!(native.disabled_reason, Some("Not for this method"));

    let fine = catalog.row("c", &[], LaunchMethod::ProtonRun, &[]).unwrap();
    assert!(!fine.disabled);
    assert_eq!(fine.disabled_reason, None);
    assert_eq!(fine.missing_tool, None);
}

#[test]
fn a_group_warning_names_each_enabled_conflict_once() {
    let catalog = catalog();
    assert_eq!(
        catalog.group_warning(
            OptimizationSection::Recommended,
            OptimizationCategory::Input,
            &ids(&["b", "a"])
        ),
        Some("A conflicts with B.".to_owned())
    );
    assert_eq!(
        catalog.group_warning(
            OptimizationSection::Recommended,
            OptimizationCategory::Graphics,
            &ids(&["b", "a"])
        ),
        None
    );
}

#[test]
fn the_tooltip_carries_classic_sections_and_notes() {
    let catalog = catalog();
    let entry = catalog.entry("b").unwrap();
    let row = catalog
        .row("b", &ids(&["a"]), LaunchMethod::ProtonRun, &[])
        .unwrap();
    let text = tooltip_text(entry, &row);
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        [
            "B",
            "What it does",
            "b does a thing.",
            "When it helps",
            "b helps sometimes.",
            "Main caveat",
            "Do not combine this with A.",
            "Selection is currently blocked by A.",
            "Conflict note: A should not be enabled together with this option.",
        ]
    );
    let community = catalog.entry("c").unwrap();
    let row = catalog
        .row("c", &[], LaunchMethod::ProtonRun, &missing_gamemode())
        .unwrap();
    let text = tooltip_text(community, &row);
    assert!(text.contains("community-documented"));
    assert!(text.ends_with("GameMode is not installed."));
}

#[test]
fn normalize_drops_unknown_and_repeated_ids() {
    assert_eq!(
        catalog().normalize(&ids(&["d", "ghost", "d", "a"])),
        ids(&["d", "a"])
    );
}

/// The whole shipped catalog: every option is drawn in exactly one group of
/// one section, has a row and a tooltip, and toggles on and off.
#[cfg(feature = "app")]
#[test]
fn every_shipped_option_is_drawn_once_and_toggles() {
    let shipped = crosshook_core::launch::catalog::global_catalog();
    let catalog = OptimizationCatalog::new(
        shipped
            .entries
            .iter()
            .cloned()
            .map(OptimizationEntry::from)
            .collect(),
    );
    assert!(!catalog.entries().is_empty());
    let drawn: Vec<&str> = OptimizationSection::ALL
        .into_iter()
        .flat_map(|section| catalog.groups(section))
        .flat_map(|(_, entries)| entries.into_iter().map(|entry| entry.id.as_str()))
        .collect();
    for entry in catalog.entries() {
        assert_eq!(
            drawn.iter().filter(|id| **id == entry.id).count(),
            1,
            "{} is drawn once",
            entry.id
        );
        let row = catalog
            .row(&entry.id, &[], LaunchMethod::ProtonRun, &[])
            .expect("row");
        assert!(!tooltip_text(entry, &row).is_empty());
        let on = catalog.toggle(&[], &entry.id, true).expect("enables alone");
        assert_eq!(on, std::slice::from_ref(&entry.id));
        assert!(catalog.toggle(&on, &entry.id, false).unwrap().is_empty());
    }
}

#[test]
fn an_enabled_row_stays_clearable_when_it_could_not_be_enabled_now() {
    let catalog = catalog();
    let tool = catalog
        .row(
            "c",
            &ids(&["c"]),
            LaunchMethod::ProtonRun,
            &missing_gamemode(),
        )
        .unwrap();
    assert!(tool.enabled);
    assert!(!tool.disabled);
    assert_eq!(tool.disabled_reason, None);
    let native = catalog
        .row("a", &ids(&["a"]), LaunchMethod::Native, &[])
        .unwrap();
    assert!(!native.disabled);
    assert!(catalog.toggle(&ids(&["c"]), "c", false).unwrap().is_empty());
}

#[test]
fn an_unknown_enabled_id_blocks_no_toggle() {
    let mut a = entry("a", "input", false);
    a.conflicts_with = ids(&["ghost"]);
    let catalog = OptimizationCatalog::new(vec![a]);
    assert!(
        !catalog
            .row("a", &ids(&["ghost"]), LaunchMethod::ProtonRun, &[])
            .unwrap()
            .disabled
    );
    assert_eq!(
        catalog.toggle(&ids(&["ghost"]), "a", true).unwrap(),
        ids(&["a"])
    );
}
