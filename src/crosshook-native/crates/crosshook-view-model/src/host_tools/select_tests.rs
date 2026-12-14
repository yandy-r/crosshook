//! The selectors against the expected results for the parity fixture
//! (`docs/internal/native-parity/host-tools.md`, cases A–O).

use std::collections::BTreeMap;

use super::select::*;
use super::{AvailabilityFilter as Av, CategoryFilter as Cat, Filters, ToolDetails};
use crate::testing::host_tools::{capabilities, tools};

fn details() -> BTreeMap<String, ToolDetails> {
    BTreeMap::from([
        (
            "gamescope".to_owned(),
            ToolDetails {
                version: Some("3.14.2".to_owned()),
                path: Some("/usr/bin/gamescope".to_owned()),
                copy_path: Some("/usr/bin/gamescope".to_owned()),
            },
        ),
        (
            "vulkan_info".to_owned(),
            ToolDetails {
                version: None,
                path: Some("~/.local/bin/vulkaninfo".to_owned()),
                copy_path: Some("~/.local/bin/vulkaninfo".to_owned()),
            },
        ),
    ])
}

fn ids(category: Cat, availability: Av, query: &str) -> Vec<String> {
    let tools = tools();
    let filters = Filters {
        category,
        availability,
        query: query.to_owned(),
    };
    filter_tools(&tools, &details(), &filters)
        .into_iter()
        .map(|tool| tool.tool_id.clone())
        .collect()
}

#[test]
fn filters_match_classic_for_the_fixture() {
    let cases: [(&str, Cat, Av, &str, &[&str]); 15] = [
        (
            "A",
            Cat::All,
            Av::All,
            "",
            &[
                "gamescope",
                "mangohud",
                "gamemode",
                "winetricks",
                "protontricks",
                "wine_wayland",
                "steam_runtime",
                "vulkan_info",
            ],
        ),
        (
            "B",
            Cat::Performance,
            Av::All,
            "",
            &["gamescope", "gamemode"],
        ),
        ("C", Cat::Runtime, Av::All, "", &["steam_runtime"]),
        (
            "D",
            Cat::All,
            Av::Missing,
            "",
            &["mangohud", "winetricks", "wine_wayland", "steam_runtime"],
        ),
        ("E", Cat::All, Av::RequiredMissing, "", &["steam_runtime"]),
        (
            "F",
            Cat::All,
            Av::Available,
            "",
            &["gamescope", "gamemode", "protontricks", "vulkan_info"],
        ),
        (
            "G",
            Cat::All,
            Av::All,
            "wine",
            &["winetricks", "wine_wayland"],
        ),
        (
            "H",
            Cat::All,
            Av::All,
            "  GITHUB ",
            &[
                "gamescope",
                "mangohud",
                "gamemode",
                "winetricks",
                "protontricks",
            ],
        ),
        (
            "I",
            Cat::All,
            Av::All,
            "pacman",
            &["mangohud", "winetricks"],
        ),
        ("J", Cat::All, Av::All, "/usr/bin", &["gamescope"]),
        ("K", Cat::Compatibility, Av::Missing, "", &["wine_wayland"]),
        ("L", Cat::PrefixTools, Av::All, "proton", &["protontricks"]),
        ("M", Cat::All, Av::All, "repositories", &["steam_runtime"]),
        ("N", Cat::All, Av::All, "prefix tools", &[]),
        ("O", Cat::All, Av::All, "3.14", &["gamescope"]),
    ];
    for (case, category, availability, query, expected) in cases {
        assert_eq!(ids(category, availability, query), expected, "case {case}");
    }
}

#[test]
fn groups_split_by_requirement_with_classic_tones() {
    let tools = tools();
    let filters = Filters::default();
    let all = filter_tools(&tools, &details(), &filters);
    let groups = ToolGroups::new(&all);
    assert_eq!(groups.required.len(), 2);
    assert_eq!(groups.required_tone(), GroupTone::Unavailable);
    assert_eq!(groups.optional.len(), 6);
    assert_eq!(groups.optional_tone(), GroupTone::Degraded);

    let performance = Filters {
        category: Cat::Performance,
        ..Filters::default()
    };
    let some = filter_tools(&tools, &details(), &performance);
    let groups = ToolGroups::new(&some);
    assert_eq!(groups.required_tone(), GroupTone::Muted);
    assert_eq!(groups.optional_tone(), GroupTone::Available);

    let missing = Filters {
        availability: Av::Missing,
        ..Filters::default()
    };
    let none_ready = filter_tools(&tools, &details(), &missing);
    assert_eq!(
        ToolGroups::new(&none_ready).optional_tone(),
        GroupTone::Unavailable
    );
}

#[test]
fn hero_metrics_match_classic_for_the_fixture() {
    let m = metrics(&tools(), &capabilities());
    assert_eq!((m.total, m.required_ready, m.required_total), (8, 1, 2));
    assert_eq!(m.missing_required(), 1);
    assert_eq!((m.capabilities_available, m.capabilities_total), (2, 5));
    assert_eq!(m.required_label(), "Required ready (of 2)");
    assert_eq!(m.capabilities_label(), "Capabilities available (of 5)");
    assert_eq!(m.required_tone(), AvailabilityTone::Danger);
    assert_eq!(m.capabilities_tone(), AvailabilityTone::Warning);
    assert_eq!(m.missing_tone(), AvailabilityTone::Danger);

    let empty = metrics(&[], &[]);
    assert_eq!(empty.required_label(), "Required ready");
    assert_eq!(empty.capabilities_label(), "Capabilities available");
    assert_eq!(empty.required_tone(), AvailabilityTone::Subtle);
    assert_eq!(empty.capabilities_tone(), AvailabilityTone::Subtle);
    assert_eq!(empty.missing_tone(), AvailabilityTone::Subtle);
}

#[test]
fn tiles_sort_unavailable_then_degraded_then_available_by_label() {
    let caps = capabilities();
    let labels: Vec<&str> = sorted_capabilities(&caps)
        .into_iter()
        .map(|tile| tile.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "MangoHud",
            "Non-Steam launch",
            "Prefix tools",
            "GameMode",
            "Gamescope"
        ]
    );
}

#[test]
fn count_lines_follow_classic_format_count() {
    assert_eq!(
        capability_count_line(1, 1, "required"),
        "0 of 1 required tool ready"
    );
    assert_eq!(
        capability_count_line(0, 1, "required"),
        "1 required tool ready"
    );
    assert_eq!(
        capability_count_line(0, 0, "required"),
        "No required tools defined"
    );
    assert_eq!(
        capability_count_line(1, 2, "optional"),
        "1 of 2 optional tools ready"
    );
    assert_eq!(
        capability_count_line(0, 3, "optional"),
        "3 optional tools ready"
    );
}

#[test]
fn labels_follow_classic() {
    assert_eq!(category_label(" Runtime "), "Runtime");
    assert_eq!(category_label("prefix_tools"), "Prefix tools");
    assert_eq!(category_label(""), "Other");
    assert_eq!(category_label("gpu_driver_tools"), "Gpu Driver Tools");
    assert_eq!(showing_line(1, 1), "1 of 1 tool");
    assert_eq!(showing_line(0, 8), "0 of 8 tools");
    assert_eq!(detected_host("  "), "Unknown");
    assert_eq!(detected_host("SteamOS"), "SteamOS");
    assert_eq!(install_command_label(Some("Arch")), "Arch install command");
    assert_eq!(install_command_label(None), "Install command");
    let tools = tools();
    let status: Vec<CardStatus> = tools.iter().map(CardStatus::of).collect();
    assert_eq!(status[0], CardStatus::Available);
    assert_eq!(status[1], CardStatus::OptionalMissing);
    assert_eq!(status[6], CardStatus::Missing);
    assert_eq!(
        status
            .iter()
            .map(|s| (s.label(), s.glyph()))
            .collect::<Vec<_>>()[..2],
        [("Available", "✓"), ("Optional missing", "⚠")]
    );
    assert_eq!(CardStatus::Missing.glyph(), "✕");
}

#[test]
fn clear_filters_is_offered_only_for_an_active_filter() {
    let mut filters = Filters::default();
    assert!(!filters.is_active());
    filters.query = "   ".to_owned();
    assert!(!filters.is_active());
    filters.query = "x".to_owned();
    assert!(filters.is_active());
    let category = Filters {
        category: Cat::Overlay,
        ..Filters::default()
    };
    assert!(category.is_active());
}

#[test]
fn relative_day_labels_follow_classic_format_relative_time() {
    use super::relative_day_label as label;
    assert_eq!(label(-1), "today");
    assert_eq!(label(0), "today");
    assert_eq!(label(1), "yesterday");
    assert_eq!(label(6), "6 days ago");
    assert_eq!(label(7), "1 week ago");
    assert_eq!(label(14), "2 weeks ago");
    assert_eq!(label(30), "1 month ago");
    assert_eq!(label(90), "3 months ago");
}
