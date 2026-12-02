use super::*;

fn tool(id: &str, category: &str, available: bool, required: bool) -> HostToolRow {
    HostToolRow {
        tool_id: id.into(),
        display_name: id.to_uppercase(),
        category: category.into(),
        is_available: available,
        is_required: required,
        install_distro_family: None,
        install_command: None,
        alternatives: None,
        docs_url: None,
    }
}

fn group_keys(tools: &[HostToolRow]) -> Vec<String> {
    group_tools(tools).into_iter().map(|g| g.key).collect()
}

#[test]
fn severity_badges_match_check_badges_ts() {
    assert_eq!(
        severity_badge(CheckSeverity::Error),
        ("\u{2717}", BadgeTone::Danger)
    );
    assert_eq!(
        severity_badge(CheckSeverity::Warning),
        ("\u{26A0}", BadgeTone::Warning)
    );
    assert_eq!(
        severity_badge(CheckSeverity::Info),
        ("\u{2139}", BadgeTone::Info)
    );
}

#[test]
fn summary_sentence_counts_critical_failures() {
    let mut snapshot = ReadinessSnapshot::default();
    assert_eq!(summary_line(&snapshot), "All checks passed.");
    snapshot.critical_failures = 3;
    assert_eq!(summary_line(&snapshot), "3 issue(s) found.");
    assert_eq!(
        RUN_CHECKS_HINT,
        "Click Run Checks to verify your environment before saving."
    );
}

#[test]
fn run_checks_and_last_checked_text() {
    assert_eq!(run_checks_label(false), "Run Checks");
    assert_eq!(run_checks_label(true), "Running Checks...");
    assert_eq!(last_checked_text("10:42:00"), "Last checked at 10:42:00");
}

#[test]
fn tool_badges_follow_availability_and_requirement() {
    let badge = |available, required| tool_badge(&tool("t", "runtime", available, required));
    assert_eq!(badge(true, true), ToolBadge::Ok);
    assert_eq!(badge(true, false), ToolBadge::Ok);
    assert_eq!(badge(false, true), ToolBadge::Missing);
    assert_eq!(badge(false, false), ToolBadge::Optional);
    let labels = [ToolBadge::Ok, ToolBadge::Missing, ToolBadge::Optional].map(ToolBadge::label);
    assert_eq!(labels, ["OK", "Missing", "Optional"]);
    assert_eq!(ToolBadge::Missing.tone(), BadgeTone::Danger);
    assert_eq!(ToolBadge::Optional.tone(), BadgeTone::Warning);
    assert_eq!(ToolBadge::Ok.tone(), BadgeTone::Success);
}

#[test]
fn install_help_needs_non_blank_guidance() {
    let mut row = tool("t", "runtime", false, true);
    assert!(!has_install_help(&row));
    row.docs_url = Some("  ".into());
    assert!(!has_install_help(&row));
    row.alternatives = Some("use flatpak".into());
    assert!(has_install_help(&row));
    row.alternatives = None;
    row.install_command = Some("pacman -S x".into());
    assert!(has_install_help(&row));
}

#[test]
fn known_categories_come_first_in_fixed_order_then_the_rest_sorted() {
    let tools = [
        tool("a", "zeta", true, false),
        tool("b", "prefix_tools", true, false),
        tool("c", "Alpha", true, false),
        tool("d", "runtime", true, false),
        tool("e", "overlay", true, false),
        tool("f", "", true, false),
        tool("g", "performance", true, false),
        tool("h", "compatibility", true, false),
    ];
    assert_eq!(
        group_keys(&tools),
        [
            "runtime",
            "performance",
            "overlay",
            "compatibility",
            "prefix_tools",
            "alpha",
            "other",
            "zeta"
        ]
    );
}

#[test]
fn tools_keep_their_order_within_a_category_and_categories_merge_by_case() {
    let tools = [
        tool("b", "Runtime", true, false),
        tool("a", "runtime", true, false),
    ];
    let groups = group_tools(&tools);
    assert_eq!(groups.len(), 1);
    let ids: Vec<_> = groups[0].tools.iter().map(|t| t.tool_id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
}

#[test]
fn category_labels_match_classic() {
    assert_eq!(category_label("runtime"), "Runtime");
    assert_eq!(category_label("performance"), "Performance");
    assert_eq!(category_label("overlay"), "Overlay");
    assert_eq!(category_label("compatibility"), "Compatibility");
    assert_eq!(category_label("prefix_tools"), "Prefix tools");
    assert_eq!(category_label(" Runtime "), "Runtime");
    assert_eq!(category_label("custom_x"), "custom_x");
    assert_eq!(category_label(""), "Other");
    assert_eq!(category_label("   "), "Other");
    assert_eq!(category_label(" custom_x "), "custom_x");
    let tools = [tool("a", "", true, false)];
    let groups = group_tools(&tools);
    assert_eq!(
        (groups[0].key.as_str(), groups[0].label.as_str()),
        ("other", "other")
    );
}

#[test]
fn no_tools_no_groups() {
    assert!(group_tools(&[]).is_empty());
}

#[test]
fn padded_and_blank_categories_group_and_label_like_their_trimmed_key() {
    let tools = [
        tool("z", "zeta", true, false),
        tool("a", " runtime ", true, false),
        tool("b", "Runtime", true, false),
        tool("c", "   ", true, false),
        tool("d", "", true, false),
    ];
    let groups = group_tools(&tools);
    let summary: Vec<_> = groups
        .iter()
        .map(|g| {
            (
                g.key.as_str(),
                g.label.as_str(),
                g.tools
                    .iter()
                    .map(|t| t.tool_id.as_str())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("runtime", "Runtime", vec!["a", "b"]),
            ("other", "other", vec!["c", "d"]),
            ("zeta", "zeta", vec!["z"]),
        ]
    );
}
