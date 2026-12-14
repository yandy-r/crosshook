//! Pure selectors: the page's filter, grouping, metric and label formulas
//! (inventory, metrics hero, capability tiles and tool cards).

use std::collections::BTreeMap;

use crate::onboarding::HostToolRow;

use super::types::{AvailabilityFilter, CapabilityTile, Filters, ToolDetails};

/// A category's label: the five known keys, `Other` for a blank category,
/// else each `_`-separated word capitalized.
#[must_use]
pub fn category_label(category: &str) -> String {
    let key = category.trim().to_lowercase();
    match key.as_str() {
        "runtime" => "Runtime".to_owned(),
        "performance" => "Performance".to_owned(),
        "overlay" => "Overlay".to_owned(),
        "compatibility" => "Compatibility".to_owned(),
        "prefix_tools" => "Prefix tools".to_owned(),
        "" => "Other".to_owned(),
        _ => key
            .split('_')
            .map(|word| {
                let mut chars = word.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect::<String>()
                })
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn matches_category(tool: &HostToolRow, filters: &Filters) -> bool {
    filters
        .category
        .key()
        .is_none_or(|key| tool.category.trim().to_lowercase() == key)
}

fn matches_availability(tool: &HostToolRow, filters: &Filters) -> bool {
    match filters.availability {
        AvailabilityFilter::All => true,
        AvailabilityFilter::Available => tool.is_available,
        AvailabilityFilter::Missing => !tool.is_available,
        AvailabilityFilter::RequiredMissing => tool.is_required && !tool.is_available,
    }
}

/// Search match: a case-insensitive substring of the name, id, category
/// key, docs link, version, path, install command or alternatives. The
/// category label is not searched (`prefix tools` finds nothing).
fn matches_search(tool: &HostToolRow, details: Option<&ToolDetails>, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let version = details.and_then(|details| details.version.as_deref());
    let path = details.and_then(|details| details.path.as_deref());
    let fields = [
        Some(tool.display_name.as_str()),
        Some(tool.tool_id.as_str()),
        Some(tool.category.as_str()),
        tool.docs_url.as_deref(),
        version,
        path,
        tool.install_command.as_deref(),
        tool.alternatives.as_deref(),
    ];
    fields
        .into_iter()
        .flatten()
        .any(|field| field.to_lowercase().contains(query))
}

/// The tools the filters keep, in snapshot (catalog) order.
#[must_use]
pub fn filter_tools<'a>(
    tools: &'a [HostToolRow],
    details: &BTreeMap<String, ToolDetails>,
    filters: &Filters,
) -> Vec<&'a HostToolRow> {
    let query = filters.query.trim().to_lowercase();
    tools
        .iter()
        .filter(|tool| {
            matches_category(tool, filters)
                && matches_availability(tool, filters)
                && matches_search(tool, details.get(&tool.tool_id), &query)
        })
        .collect()
}

/// The border tone of an inventory group.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupTone {
    /// The group is empty.
    Muted,
    /// Every tool in it is installed.
    Available,
    /// Some optional tools are missing.
    Degraded,
    /// Every optional tool, or any required tool, is missing.
    Unavailable,
}

/// The filtered tools split into the Required and Optional groups.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ToolGroups<'a> {
    /// Required tools, in order.
    pub required: Vec<&'a HostToolRow>,
    /// Optional tools, in order.
    pub optional: Vec<&'a HostToolRow>,
}

impl<'a> ToolGroups<'a> {
    /// Splits `filtered` by `is_required`, keeping the order.
    #[must_use]
    pub fn new(filtered: &[&'a HostToolRow]) -> Self {
        let (required, optional) = filtered.iter().copied().partition(|tool| tool.is_required);
        Self { required, optional }
    }

    /// The Required group's tone: muted when empty, available when every
    /// tool is installed, else unavailable.
    #[must_use]
    pub fn required_tone(&self) -> GroupTone {
        if self.required.is_empty() {
            GroupTone::Muted
        } else if self.required.iter().all(|tool| tool.is_available) {
            GroupTone::Available
        } else {
            GroupTone::Unavailable
        }
    }

    /// The Optional group's tone: muted when empty, available when every
    /// tool is installed, unavailable when none is, else degraded.
    #[must_use]
    pub fn optional_tone(&self) -> GroupTone {
        let available = self
            .optional
            .iter()
            .filter(|tool| tool.is_available)
            .count();
        match (self.optional.len(), available) {
            (0, _) => GroupTone::Muted,
            (total, ready) if ready == total => GroupTone::Available,
            (_, 0) => GroupTone::Unavailable,
            _ => GroupTone::Degraded,
        }
    }
}

/// The accent of a hero metric.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvailabilityTone {
    /// The theme accent (Total tools).
    Accent,
    /// Everything counted is ready.
    Success,
    /// Some are missing.
    Warning,
    /// Nothing, or something required, is ready.
    Danger,
    /// Nothing to count.
    Subtle,
}

/// The four hero metrics, over the whole snapshot: filters never change
/// them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Metrics {
    /// Every tool row.
    pub total: usize,
    /// Required tools that are installed.
    pub required_ready: usize,
    /// Required tools.
    pub required_total: usize,
    /// Capabilities in the Available state.
    pub capabilities_available: usize,
    /// Capabilities.
    pub capabilities_total: usize,
}

impl Metrics {
    /// Required tools that are missing.
    #[must_use]
    pub fn missing_required(&self) -> usize {
        self.required_total - self.required_ready
    }

    /// Card 2's label.
    #[must_use]
    pub fn required_label(&self) -> String {
        if self.required_total > 0 {
            format!("Required ready (of {})", self.required_total)
        } else {
            "Required ready".to_owned()
        }
    }

    /// Card 3's label.
    #[must_use]
    pub fn capabilities_label(&self) -> String {
        if self.capabilities_total > 0 {
            format!("Capabilities available (of {})", self.capabilities_total)
        } else {
            "Capabilities available".to_owned()
        }
    }

    /// Card 2's accent.
    #[must_use]
    pub fn required_tone(&self) -> AvailabilityTone {
        if self.missing_required() > 0 {
            AvailabilityTone::Danger
        } else if self.required_total > 0 {
            AvailabilityTone::Success
        } else {
            AvailabilityTone::Subtle
        }
    }

    /// Card 3's accent.
    #[must_use]
    pub fn capabilities_tone(&self) -> AvailabilityTone {
        match (self.capabilities_total, self.capabilities_available) {
            (0, _) => AvailabilityTone::Subtle,
            (total, ready) if ready == total => AvailabilityTone::Success,
            (_, 0) => AvailabilityTone::Danger,
            _ => AvailabilityTone::Warning,
        }
    }

    /// Card 4's accent.
    #[must_use]
    pub fn missing_tone(&self) -> AvailabilityTone {
        if self.missing_required() > 0 {
            AvailabilityTone::Danger
        } else {
            AvailabilityTone::Subtle
        }
    }
}

/// The hero metrics of `tools` and `capabilities`.
#[must_use]
pub fn metrics(tools: &[HostToolRow], capabilities: &[CapabilityTile]) -> Metrics {
    Metrics {
        total: tools.len(),
        required_ready: tools
            .iter()
            .filter(|tool| tool.is_required && tool.is_available)
            .count(),
        required_total: tools.iter().filter(|tool| tool.is_required).count(),
        capabilities_available: capabilities
            .iter()
            .filter(|tile| tile.state == super::CapabilityState::Available)
            .count(),
        capabilities_total: capabilities.len(),
    }
}

/// Tiles in display order: unavailable, degraded, available, then by label.
#[must_use]
pub fn sorted_capabilities(capabilities: &[CapabilityTile]) -> Vec<&CapabilityTile> {
    let mut sorted: Vec<&CapabilityTile> = capabilities.iter().collect();
    sorted.sort_by(|a, b| {
        a.state
            .priority()
            .cmp(&b.state.priority())
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.label.cmp(&b.label))
    });
    sorted
}

/// A tile's required or optional coverage line.
#[must_use]
pub fn capability_count_line(missing: usize, total: usize, kind: &str) -> String {
    let noun = if total == 1 { "tool" } else { "tools" };
    if total == 0 {
        format!("No {kind} tools defined")
    } else if missing == 0 {
        format!("{total} {kind} {noun} ready")
    } else {
        format!(
            "{} of {total} {kind} {noun} ready",
            total.saturating_sub(missing)
        )
    }
}

/// A tool card's availability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CardStatus {
    /// Installed.
    Available,
    /// A required tool is missing.
    Missing,
    /// An optional tool is missing.
    OptionalMissing,
}

impl CardStatus {
    /// The status of `tool`.
    #[must_use]
    pub fn of(tool: &HostToolRow) -> Self {
        match (tool.is_available, tool.is_required) {
            (true, _) => Self::Available,
            (false, true) => Self::Missing,
            (false, false) => Self::OptionalMissing,
        }
    }

    /// The status chip.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Available",
            Self::Missing => "Missing",
            Self::OptionalMissing => "Optional missing",
        }
    }

    /// The header glyph.
    #[must_use]
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Available => "✓",
            Self::Missing => "✕",
            Self::OptionalMissing => "⚠",
        }
    }

    /// The chip tone.
    #[must_use]
    pub fn tone(self) -> AvailabilityTone {
        match self {
            Self::Available => AvailabilityTone::Success,
            Self::Missing => AvailabilityTone::Danger,
            Self::OptionalMissing => AvailabilityTone::Warning,
        }
    }
}

/// The toolbar's "Showing" value.
#[must_use]
pub fn showing_line(shown: usize, total: usize) -> String {
    format!(
        "{shown} of {total} {}",
        if total == 1 { "tool" } else { "tools" }
    )
}

/// The toolbar's "Detected host" value.
#[must_use]
pub fn detected_host(family: &str) -> &str {
    let family = family.trim();
    if family.is_empty() {
        "Unknown"
    } else {
        family
    }
}

/// The guidance section's install-command label.
#[must_use]
pub fn install_command_label(distro_family: Option<&str>) -> String {
    match distro_family
        .map(str::trim)
        .filter(|family| !family.is_empty())
    {
        Some(family) => format!("{family} install command"),
        None => "Install command".to_owned(),
    }
}
