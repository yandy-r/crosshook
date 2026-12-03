//! The Optimizations sub-tab's view state: the launch optimization catalog
//! (grouped by category and detail level, with its conflict rules and the
//! host tools each option needs) and the enabled ids. Presets are in
//! [`presets`].
//!
//! Parity oracle: React `LaunchOptimizationsPanel.tsx`,
//! `launch-optimizations/OptionGroup.tsx` and `utils.ts`,
//! `launchOptimizationToggle.ts`, `launchOptimizationIds.ts` and
//! `types/launch-optimizations.ts`. Every string the panel shows is Classic's.
//! Option ids come from the catalog (`get_optimization_catalog`); none is
//! named here.
//!
//! All state is runtime-only; the record it saves is the profile's
//! `launch.optimizations.enabled_option_ids` (core also mirrors it into the
//! active preset's table).

pub mod presets;
mod record;

pub use record::OptimizationsRecord;

use crate::launch::LaunchMethod;

use super::capability::{capability_for_binary, tool_id_for_binary, CapabilityGate};
use super::command_args::{is_method_supported, method_wire, ToggleBlocked};
use super::conflicts::{format_conflict_labels, selected_ids, ConflictMatrix};
use super::CapabilityStatus;

/// One catalog option (`OptimizationEntry`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OptimizationEntry {
    /// Stable id saved in `enabled_option_ids`.
    pub id: String,
    /// Display name.
    pub label: String,
    /// What it does.
    pub description: String,
    /// When it helps.
    pub help_text: String,
    /// `input`, `performance`, `display`, `graphics` or `compatibility`
    /// (others are not drawn, as in Classic).
    pub category: String,
    /// `nvidia`, `amd` or blank.
    pub target_gpu_vendor: String,
    /// Shown under Advanced instead of Recommended.
    pub advanced: bool,
    /// Community-documented.
    pub community: bool,
    /// Wire launch methods it applies to.
    pub applicable_methods: Vec<String>,
    /// Ids it must not be enabled together with (either direction).
    pub conflicts_with: Vec<String>,
    /// The host binary it wraps or needs (`gamescope`, `gamemoderun`, …); blank for none.
    pub required_binary: String,
}

/// The catalog categories the panel draws, in order (`LAUNCH_OPTIMIZATION_CATEGORIES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OptimizationCategory {
    /// `input`.
    Input,
    /// `performance`.
    Performance,
    /// `display`.
    Display,
    /// `graphics`.
    Graphics,
    /// `compatibility`.
    Compatibility,
}

impl OptimizationCategory {
    /// All, in drawing order.
    pub const ALL: [Self; 5] = [
        Self::Input,
        Self::Performance,
        Self::Display,
        Self::Graphics,
        Self::Compatibility,
    ];

    /// The catalog's wire value.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Performance => "performance",
            Self::Display => "display",
            Self::Graphics => "graphics",
            Self::Compatibility => "compatibility",
        }
    }

    /// The group legend (`LAUNCH_OPTIMIZATION_CATEGORY_LABELS`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Input => "Input & Controller",
            Self::Performance => "Performance & Overlay",
            Self::Display => "Display & Windowing",
            Self::Graphics => "Graphics & HDR",
            Self::Compatibility => "Compatibility Workarounds",
        }
    }
}

/// The detail-level tabs of the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptimizationSection {
    /// Common launch fixes.
    #[default]
    Recommended,
    /// Experimental or hardware-specific toggles.
    Advanced,
}

impl OptimizationSection {
    /// Both, in strip order.
    pub const ALL: [Self; 2] = [Self::Recommended, Self::Advanced];

    /// The tab label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Recommended => "Recommended",
            Self::Advanced => "Advanced",
        }
    }

    /// The copy above the section's groups.
    #[must_use]
    pub const fn copy(self) -> &'static str {
        match self {
            Self::Recommended => "Common launch fixes for controller handling, overlays, and windowing.",
            Self::Advanced => "Experimental or hardware-specific toggles that are useful when the common fixes are not enough.",
        }
    }
}

/// Panel title.
pub const TITLE: &str = "Launch Optimizations";
/// Panel intro.
pub const INTRO: &str =
    "Curated Proton tweaks with readable labels, short guidance, and accessible info popovers.";
/// The method warning (Classic wraps the method ids in `<code>`).
pub const METHOD_WARNING: &str =
    "Launch optimizations are only editable when the profile method is proton_run or steam_applaunch.";
/// Shown while the catalog loads.
pub const LOADING: &str = "Loading optimizations...";
/// Accessible name of the detail-level tabs.
pub const SECTION_TABS_LABEL: &str = "Optimization detail level";

/// The catalog with its symmetric conflict matrix.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OptimizationCatalog {
    entries: Vec<OptimizationEntry>,
    conflicts: ConflictMatrix,
}

/// The summary chips' counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OptimizationCounts {
    /// Enabled options the catalog knows.
    pub enabled: usize,
    /// Of those, Recommended ones.
    pub common: usize,
    /// Of those, Advanced ones.
    pub advanced: usize,
}

/// The host tool an option misses: the capability banner's text and actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingTool {
    /// The capability's rationale, when the snapshot has one.
    pub rationale: Option<String>,
    /// "Copy install command".
    pub install_command: Option<String>,
    /// "Open docs".
    pub docs_url: Option<String>,
}

/// How one catalog row is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptimizationRow {
    /// The checkbox is checked.
    pub enabled: bool,
    /// The checkbox is inert.
    pub disabled: bool,
    /// The disabled pill: "Resolve conflict first", "Host tool missing",
    /// "Unavailable" or "Not for this method".
    pub disabled_reason: Option<&'static str>,
    /// Labels of every catalog entry it conflicts with ("Conflicts with …").
    pub conflict_labels: Vec<String>,
    /// Labels of the enabled entries that conflict with it ("Blocked by …").
    pub blocked_by: Vec<String>,
    /// "NVIDIA" or "AMD" for a vendor-specific option.
    pub vendor: Option<&'static str>,
    /// The host tool it needs, while the readiness snapshot says it is missing.
    pub missing_tool: Option<MissingTool>,
}

impl OptimizationCatalog {
    /// The catalog of `entries`, in catalog order.
    #[must_use]
    pub fn new(entries: Vec<OptimizationEntry>) -> Self {
        let conflicts = ConflictMatrix::new(
            entries
                .iter()
                .map(|entry| (entry.id.as_str(), entry.conflicts_with.as_slice())),
        );
        Self { entries, conflicts }
    }

    /// Every entry, in catalog order.
    #[must_use]
    pub fn entries(&self) -> &[OptimizationEntry] {
        &self.entries
    }

    /// The entry `id`, if the catalog has it.
    #[must_use]
    pub fn entry(&self, id: &str) -> Option<&OptimizationEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// `id`'s label, or the id when the catalog does not know it.
    #[must_use]
    pub fn label_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.entry(id).map_or(id, |entry| entry.label.as_str())
    }

    /// The entries of `section`, grouped by category in drawing order
    /// (`groupOptions`); empty groups are left out.
    #[must_use]
    pub fn groups(
        &self,
        section: OptimizationSection,
    ) -> Vec<(OptimizationCategory, Vec<&OptimizationEntry>)> {
        let advanced = section == OptimizationSection::Advanced;
        OptimizationCategory::ALL
            .into_iter()
            .map(|category| {
                let entries = self
                    .entries
                    .iter()
                    .filter(|entry| entry.advanced == advanced && entry.category == category.id())
                    .collect::<Vec<_>>();
                (category, entries)
            })
            .filter(|(_, entries)| !entries.is_empty())
            .collect()
    }

    /// The number of entries in `section` (drawn categories or not, as Classic counts).
    #[must_use]
    pub fn section_len(&self, section: OptimizationSection) -> usize {
        let advanced = section == OptimizationSection::Advanced;
        self.entries
            .iter()
            .filter(|entry| entry.advanced == advanced)
            .count()
    }

    /// The enabled ids the panel counts: known ids, deduplicated, in order.
    #[must_use]
    pub fn selected<'a>(&self, enabled: &'a [String]) -> Vec<&'a str> {
        selected_ids(enabled, |id| self.entry(id).is_some())
    }

    /// The summary chips' counts of `enabled`.
    #[must_use]
    pub fn counts(&self, enabled: &[String]) -> OptimizationCounts {
        let selected = self.selected(enabled);
        let advanced = selected
            .iter()
            .filter(|id| self.entry(id).is_some_and(|entry| entry.advanced))
            .count();
        OptimizationCounts {
            enabled: selected.len(),
            common: selected.len() - advanced,
            advanced,
        }
    }

    /// The group warning: each enabled conflict touching `category`'s entries
    /// as "`A` conflicts with `B`.", joined by spaces; `None` without one.
    #[must_use]
    pub fn group_warning(
        &self,
        section: OptimizationSection,
        category: OptimizationCategory,
        enabled: &[String],
    ) -> Option<String> {
        let ids: Vec<&str> = self
            .groups(section)
            .into_iter()
            .find(|(c, _)| *c == category)
            .map(|(_, entries)| entries.iter().map(|entry| entry.id.as_str()).collect())
            .unwrap_or_default();
        let lines: Vec<String> = self
            .conflicts
            .ordered_conflicts(&self.selected(enabled))
            .into_iter()
            .filter(|(a, b)| ids.contains(&a.as_str()) || ids.contains(&b.as_str()))
            .map(|(a, b)| {
                format!(
                    "{} conflicts with {}.",
                    self.label_of(&a),
                    self.label_of(&b)
                )
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join(" "))
    }

    /// How entry `id` is drawn with `enabled` ids under `method`, given the
    /// host's cached capabilities.
    #[must_use]
    pub fn row(
        &self,
        id: &str,
        enabled: &[String],
        method: LaunchMethod,
        capabilities: &[CapabilityStatus],
    ) -> Option<OptimizationRow> {
        let entry = self.entry(id)?;
        let selected = self.selected(enabled);
        let is_enabled = selected.contains(&id);
        let blocked_by: Vec<String> = self
            .conflicts
            .blocking(id, &selected)
            .into_iter()
            .map(|other| self.label_of(other).to_owned())
            .collect();
        let blocked = !is_enabled && !blocked_by.is_empty();
        let method_supported = is_method_supported(method);
        let applicable = entry
            .applicable_methods
            .iter()
            .any(|wire| wire == method_wire(method));
        let supported = method_supported && applicable && !blocked;
        let missing_tool = missing_tool(entry, capabilities);
        // An enabled option always stays clearable: only enabling is refused.
        let disabled = !is_enabled && (!supported || missing_tool.is_some());
        let disabled_reason = disabled.then_some(if blocked {
            "Resolve conflict first"
        } else if missing_tool.is_some() {
            "Host tool missing"
        } else if method_supported {
            "Unavailable"
        } else {
            "Not for this method"
        });
        Some(OptimizationRow {
            enabled: is_enabled,
            disabled,
            disabled_reason,
            conflict_labels: self
                .conflicts
                .conflicts_of(id)
                .iter()
                .filter_map(|other| self.entry(other).map(|e| e.label.clone()))
                .collect(),
            blocked_by,
            vendor: vendor_label(&entry.target_gpu_vendor),
            missing_tool,
        })
    }

    /// The enabled ids after the user sets `id` to `next`
    /// (`applyLaunchOptimizationToggle`): enabling appends it (normalized),
    /// disabling removes it. Enabling one that conflicts with an enabled id is
    /// refused with Classic's chip copy.
    ///
    /// # Errors
    /// [`ToggleBlocked`] when `id` conflicts with an enabled id.
    pub fn toggle(
        &self,
        enabled: &[String],
        id: &str,
        next: bool,
    ) -> Result<Vec<String>, ToggleBlocked> {
        if !next {
            return Ok(enabled
                .iter()
                .filter(|other| *other != id)
                .cloned()
                .collect());
        }
        // The same selection the rows check: an unknown enabled id blocks nothing.
        let selected = self.selected(enabled);
        let conflicting: Vec<String> = self
            .conflicts
            .blocking(id, &selected)
            .into_iter()
            .map(|other| self.label_of(other).to_owned())
            .collect();
        if !conflicting.is_empty() {
            return Err(ToggleBlocked {
                label: "Conflicting option blocked",
                detail: format!(
                    "Disable {} before enabling {}.",
                    conflicting.join(" or "),
                    self.label_of(id)
                ),
            });
        }
        let mut ids = enabled.to_vec();
        ids.push(id.to_owned());
        Ok(self.normalize(&ids))
    }

    /// Known ids, deduplicated, in order (`normalizeLaunchOptimizationIds`
    /// with the catalog loaded).
    #[must_use]
    pub fn normalize(&self, ids: &[String]) -> Vec<String> {
        self.selected(ids).into_iter().map(str::to_owned).collect()
    }
}

/// The host tool `entry` needs, while the snapshot says it is missing
/// (Classic `isRequiredBinaryMissing`).
fn missing_tool(
    entry: &OptimizationEntry,
    capabilities: &[CapabilityStatus],
) -> Option<MissingTool> {
    let capability = capability_for_binary(&entry.required_binary)?;
    let tool = tool_id_for_binary(&entry.required_binary)?;
    let gate = CapabilityGate::of(capability, capabilities);
    gate.misses(&tool).then(|| MissingTool {
        rationale: gate.rationale.clone(),
        install_command: gate.install_command.clone(),
        docs_url: gate.docs_url.clone(),
    })
}

/// "NVIDIA" or "AMD" (`getGpuVendorLabel`).
fn vendor_label(vendor: &str) -> Option<&'static str> {
    match vendor {
        "nvidia" => Some("NVIDIA"),
        "amd" => Some("AMD"),
        _ => None,
    }
}

/// The info tooltip of `entry` drawn as `row` (Classic's "What it does",
/// "When it helps" and "Main caveat" sections, then the blocked note, the
/// missing tool's rationale and the conflict note), one paragraph per line.
#[must_use]
pub fn tooltip_text(entry: &OptimizationEntry, row: &OptimizationRow) -> String {
    let caveat = if !row.conflict_labels.is_empty() {
        format!(
            "Do not combine this with {}.",
            row.conflict_labels.join(", ")
        )
    } else if entry.community {
        "This is community-documented or hardware-specific and can behave differently across Proton builds or drivers.".to_owned()
    } else {
        "Use this only when the matching launch issue is present; otherwise leave it off."
            .to_owned()
    };
    let mut lines = vec![
        entry.label.clone(),
        "What it does".to_owned(),
        entry.description.clone(),
        "When it helps".to_owned(),
        entry.help_text.clone(),
        "Main caveat".to_owned(),
        caveat,
    ];
    if !row.blocked_by.is_empty() {
        lines.push(format!(
            "Selection is currently blocked by {}.",
            format_conflict_labels(&row.blocked_by)
        ));
    }
    if let Some(rationale) = row
        .missing_tool
        .as_ref()
        .and_then(|tool| tool.rationale.as_ref())
    {
        lines.push(rationale.clone());
    }
    if !row.conflict_labels.is_empty() {
        lines.push(format!(
            "Conflict note: {} should not be enabled together with this option.",
            row.conflict_labels.join(", ")
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
