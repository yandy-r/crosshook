//! The Command Arguments sub-tab's view state: the curated argument catalog
//! (grouped by category and detail level, with its conflict rules), the
//! enabled ids, and the ordered custom tokens ([`custom::CustomTokensDraft`]).
//!
//! Parity oracle: React `CommandArgumentsPanel.tsx`,
//! `useProfileLaunchAutosave.ts` (`toggleCommandArgument`,
//! `normalizeCommandArgumentIds`), `profileNormalize.ts`
//! (`normalizeCommandArgumentsForSave`) and `optimization-catalog.ts`
//! (`buildConflictMatrix`). Every string the panel shows is Classic's.
//!
//! All state is runtime-only; the record it saves is the profile's
//! `launch.command_arguments`.

pub mod custom;

use std::collections::{BTreeMap, BTreeSet};

use crate::launch::LaunchMethod;

pub use custom::{
    custom_token_error, normalize_custom_args, CustomTokenRow, CustomTokensDraft,
    CustomTokensEffect, CustomTokensIntent, MAX_TOKEN_LEN,
};

/// One curated argument (`CommandArgumentEntry`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandArgEntry {
    /// Stable id saved in `enabled_argument_ids`.
    pub id: String,
    /// The argv tokens it appends.
    pub tokens: Vec<String>,
    /// Display name.
    pub label: String,
    /// What it does.
    pub description: String,
    /// When it helps.
    pub help_text: String,
    /// `graphics` or `compatibility` (others are not drawn, as in Classic).
    pub category: String,
    /// Shown under Advanced instead of Recommended.
    pub advanced: bool,
    /// Community-contributed.
    pub community: bool,
    /// Wire launch methods it applies to (`proton_run`, `steam_applaunch`).
    pub applicable_methods: Vec<String>,
    /// Ids it must not be enabled together with (either direction).
    pub conflicts_with: Vec<String>,
}

/// The profile's `launch.command_arguments`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandArgs {
    /// Enabled curated ids, in enable order.
    pub enabled_argument_ids: Vec<String>,
    /// Ordered custom argv tokens.
    pub custom_args: Vec<String>,
}

impl CommandArgs {
    /// Classic's `normalizeCommandArgumentsForSave`: ids deduplicated (and,
    /// with a catalog, unknown ids dropped), custom tokens trimmed and blank
    /// ones dropped.
    #[must_use]
    pub fn normalized_for_save(&self, catalog: Option<&CommandArgCatalog>) -> Self {
        Self {
            enabled_argument_ids: normalize_ids(&self.enabled_argument_ids, catalog),
            custom_args: custom::normalize_custom_args(&self.custom_args),
        }
    }
}

/// The two catalog categories the panel draws, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ArgCategory {
    /// `graphics`.
    Graphics,
    /// `compatibility`.
    Compatibility,
}

impl ArgCategory {
    /// Both, in drawing order.
    pub const ALL: [Self; 2] = [Self::Graphics, Self::Compatibility];

    /// The catalog's wire value.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Graphics => "graphics",
            Self::Compatibility => "compatibility",
        }
    }

    /// The group legend.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Graphics => "Graphics",
            Self::Compatibility => "Compatibility",
        }
    }
}

/// The detail-level tabs of the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArgSection {
    /// Common switches with conservative defaults.
    #[default]
    Recommended,
    /// Less common switches.
    Advanced,
}

impl ArgSection {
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
	    Self::Recommended => "Common renderer and launcher switches with conservative defaults.",
	    Self::Advanced => "Less common switches that may help specific titles but are not safe defaults for every game.",
	}
    }
}

/// Panel title, intro and the custom-token copy.
pub const TITLE: &str = "Command Arguments";
/// Panel intro.
pub const INTRO: &str = "Curated game argv switches and ordered custom tokens appended after the executable for Proton and Steam launch options.";
/// The method warning (Classic wraps the method ids in `<code>`).
pub const METHOD_WARNING: &str =
    "Command arguments are only editable when the profile method is proton_run or steam_applaunch.";
/// Shown while the catalog loads.
pub const LOADING: &str = "Loading command arguments...";
/// Accessible name of the detail-level tabs.
pub const SECTION_TABS_LABEL: &str = "Command argument detail level";

/// The catalog with its symmetric conflict matrix (`buildConflictMatrix`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandArgCatalog {
    entries: Vec<CommandArgEntry>,
    conflicts: BTreeMap<String, Vec<String>>,
}

impl CommandArgCatalog {
    /// The catalog of `entries`, in catalog order.
    #[must_use]
    pub fn new(entries: Vec<CommandArgEntry>) -> Self {
        let known: BTreeSet<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        let mut matrix: BTreeMap<String, BTreeSet<String>> = known
            .iter()
            .map(|id| ((*id).to_owned(), BTreeSet::new()))
            .collect();
        for entry in &entries {
            for to in &entry.conflicts_with {
                if *to == entry.id {
                    continue;
                }
                if let Some(set) = matrix.get_mut(&entry.id) {
                    set.insert(to.clone());
                }
                if known.contains(to.as_str()) {
                    if let Some(set) = matrix.get_mut(to) {
                        set.insert(entry.id.clone());
                    }
                }
            }
        }
        let conflicts = matrix
            .into_iter()
            .map(|(id, set)| (id, set.into_iter().collect()))
            .collect();
        Self { entries, conflicts }
    }

    /// Every entry, in catalog order.
    #[must_use]
    pub fn entries(&self) -> &[CommandArgEntry] {
        &self.entries
    }

    /// The entry `id`, if the catalog has it.
    #[must_use]
    pub fn entry(&self, id: &str) -> Option<&CommandArgEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The ids `id` conflicts with (sorted; may name ids outside the catalog).
    #[must_use]
    pub fn conflicts_of(&self, id: &str) -> &[String] {
        self.conflicts.get(id).map_or(&[], Vec::as_slice)
    }

    /// `id`'s label, or the id when the catalog does not know it.
    #[must_use]
    pub fn label_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.entry(id).map_or(id, |entry| entry.label.as_str())
    }

    /// The entries of `section`, grouped by category in drawing order; empty
    /// groups are left out.
    #[must_use]
    pub fn groups(&self, section: ArgSection) -> Vec<(ArgCategory, Vec<&CommandArgEntry>)> {
        let advanced = section == ArgSection::Advanced;
        ArgCategory::ALL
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

    /// The entries of `section`.
    #[must_use]
    pub fn section_len(&self, section: ArgSection) -> usize {
        let advanced = section == ArgSection::Advanced;
        self.entries
            .iter()
            .filter(|entry| entry.advanced == advanced)
            .count()
    }

    /// The enabled ids the panel counts: known ids, deduplicated, in order.
    #[must_use]
    pub fn selected<'a>(&self, enabled: &'a [String]) -> Vec<&'a str> {
        let mut seen = BTreeSet::new();
        enabled
            .iter()
            .map(String::as_str)
            .filter(|id| self.entry(id).is_some() && seen.insert(*id))
            .collect()
    }

    /// The enabled pairs that conflict, each pair once, in enable order
    /// (`findCommandArgumentConflicts`).
    #[must_use]
    pub fn selected_conflicts(&self, enabled: &[String]) -> Vec<(String, String)> {
        let selected = self.selected(enabled);
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for id in &selected {
            for with in self.conflicts_of(id) {
                if !selected.contains(&with.as_str()) {
                    continue;
                }
                let mut key = [(*id).to_owned(), with.clone()];
                key.sort();
                if seen.insert(key) {
                    out.push(((*id).to_owned(), with.clone()));
                }
            }
        }
        out
    }

    /// The group warning: each conflict of `category`'s entries as
    /// "`A` conflicts with `B`.", joined by spaces; `None` without one.
    #[must_use]
    pub fn group_warning(
        &self,
        section: ArgSection,
        category: ArgCategory,
        enabled: &[String],
    ) -> Option<String> {
        let ids: Vec<&str> = self
            .groups(section)
            .into_iter()
            .find(|(c, _)| *c == category)
            .map(|(_, entries)| entries.iter().map(|entry| entry.id.as_str()).collect())
            .unwrap_or_default();
        let lines: Vec<String> = self
            .selected_conflicts(enabled)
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

    /// How entry `id` is drawn with `enabled` ids under `method`.
    #[must_use]
    pub fn row(&self, id: &str, enabled: &[String], method: LaunchMethod) -> Option<ArgRow> {
        let entry = self.entry(id)?;
        let selected = self.selected(enabled);
        let is_enabled = selected.contains(&id);
        // Enable order, as Classic's `getConflictingLaunchOptimizationIds`.
        let conflicts = self.conflicts_of(id);
        let blocked_by: Vec<String> = selected
            .iter()
            .filter(|other| **other != id && conflicts.iter().any(|c| c == *other))
            .map(|other| self.label_of(other).to_owned())
            .collect();
        let blocked = !is_enabled && !blocked_by.is_empty();
        let method_supported = is_method_supported(method);
        let applicable = entry
            .applicable_methods
            .iter()
            .any(|wire| wire == method_wire(method));
        let disabled = !(method_supported && applicable && !blocked);
        let conflict_labels: Vec<String> = self
            .conflicts_of(id)
            .iter()
            .filter_map(|other| self.entry(other).map(|e| e.label.clone()))
            .collect();
        let disabled_reason = disabled.then_some(if blocked {
            "Resolve conflict first"
        } else if method_supported {
            "Unavailable"
        } else {
            "Not for this method"
        });
        Some(ArgRow {
            enabled: is_enabled,
            disabled,
            disabled_reason,
            conflict_labels,
            blocked_by,
        })
    }

    /// The enabled ids after the user sets `id` to `next`
    /// (`toggleCommandArgument`): enabling appends it (normalized), disabling
    /// removes it. Enabling one that conflicts with an enabled id is refused
    /// with Classic's chip copy.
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
        let conflicting: Vec<String> = enabled
            .iter()
            .filter(|other| self.conflicts_of(id).contains(other))
            .map(|other| self.label_of(other).to_owned())
            .collect();
        if !conflicting.is_empty() {
            return Err(ToggleBlocked {
                label: "Conflicting argument blocked",
                detail: format!(
                    "Disable {} before enabling {}.",
                    conflicting.join(" or "),
                    self.label_of(id)
                ),
            });
        }
        let mut ids = enabled.to_vec();
        ids.push(id.to_owned());
        Ok(normalize_ids(&ids, Some(self)))
    }
}

/// The info tooltip of `entry` drawn as `row` (Classic's "What it does",
/// "When it helps" and "Argv tokens" sections, then the blocked and conflict
/// notes), one paragraph per line.
#[must_use]
pub fn tooltip_text(entry: &CommandArgEntry, row: &ArgRow) -> String {
    let tokens = if entry.tokens.is_empty() {
        "No fixed tokens".to_owned()
    } else {
        entry.tokens.join(" ")
    };
    let mut lines = vec![
        entry.label.clone(),
        "What it does".to_owned(),
        entry.description.clone(),
        "When it helps".to_owned(),
        entry.help_text.clone(),
        "Argv tokens".to_owned(),
        tokens,
    ];
    if !row.blocked_by.is_empty() {
        lines.push(format!(
            "Selection is currently blocked by {}.",
            format_conflict_labels(&row.blocked_by)
        ));
    }
    if !row.conflict_labels.is_empty() {
        lines.push(format!(
            "Conflict note: {} should not be enabled together with this argument.",
            row.conflict_labels.join(", ")
        ));
    }
    lines.join("\n")
}

/// Why a toggle was refused: the chip's warning label and detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToggleBlocked {
    /// Chip label.
    pub label: &'static str,
    /// Chip detail.
    pub detail: String,
}

/// How one catalog row is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgRow {
    /// The checkbox is checked.
    pub enabled: bool,
    /// The checkbox is inert.
    pub disabled: bool,
    /// The disabled pill: "Resolve conflict first", "Unavailable" or "Not for this method".
    pub disabled_reason: Option<&'static str>,
    /// Labels of every catalog entry it conflicts with ("Conflicts with …").
    pub conflict_labels: Vec<String>,
    /// Labels of the enabled entries that conflict with it ("Blocked by …").
    pub blocked_by: Vec<String>,
}

/// Whether arguments are editable for `method` (`proton_run` or `steam_applaunch`).
#[must_use]
pub const fn is_method_supported(method: LaunchMethod) -> bool {
    matches!(
        method,
        LaunchMethod::ProtonRun | LaunchMethod::SteamApplaunch
    )
}

/// The wire value of `method`, as the catalog's `applicable_methods` holds it.
#[must_use]
pub const fn method_wire(method: LaunchMethod) -> &'static str {
    match method {
        LaunchMethod::ProtonRun => "proton_run",
        LaunchMethod::SteamApplaunch => "steam_applaunch",
        LaunchMethod::Native => "native",
    }
}

/// "A", "A or B", "A, B, or C" (`formatConflictLabels`).
#[must_use]
pub fn format_conflict_labels(labels: &[String]) -> String {
    match labels {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} or {b}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    }
}

/// "1 enabled argument", "2 enabled arguments" (`formatCountLabel`).
#[must_use]
pub fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

/// Ids deduplicated in order; with a catalog, unknown ids are dropped
/// (`normalizeCommandArgumentIds` with the catalog loaded).
fn normalize_ids(ids: &[String], catalog: Option<&CommandArgCatalog>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    ids.iter()
        .filter(|id| catalog.is_none_or(|catalog| catalog.entry(id).is_some()))
        .filter(|id| seen.insert((*id).clone()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
