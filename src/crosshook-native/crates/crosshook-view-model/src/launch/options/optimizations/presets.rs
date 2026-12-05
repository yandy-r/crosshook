//! The Optimizations sub-tab's presets: the "Optimized Presets" select
//! (built-in GPU presets from the metadata catalog, then the profile's saved
//! presets), what choosing an entry does, when applying one needs a
//! confirmation, and the "Save preset" name rules.
//!
//! Parity oracle: React `LaunchOptimizationsPanel.tsx` (the preset groups,
//! the orphan entry and the select value), `launchOptimizationPresets.ts`
//! and `useProfileLaunchAutosave.ts` (`saveManualOptimizationPreset`). The
//! confirmation is new in the native UI (YAN-891): Classic applies at once.
//!
//! Runtime-only; presets persist in the profile's `[launch.presets.*]` tables
//! through `crosshook-app`'s preset services.

use std::collections::{BTreeMap, BTreeSet};

use super::super::command_args::ToggleBlocked;

/// Prefix of the TOML keys of materialized built-in presets.
pub const BUNDLED_PRESET_KEY_PREFIX: &str = "bundled/";
/// The select's label.
pub const PRESET_SELECT_LABEL: &str = "Optimized Presets";
/// The select's placeholder.
pub const PRESET_PLACEHOLDER: &str = "Select a preset";
/// The help line under the toolbar while the select shows.
pub const PRESET_HELP: &str = "Built-in entries apply CrossHook's curated GPU sets under [launch.presets.bundled/<id>]. Saved names are profile presets; use \"Save preset\" to add more without editing TOML.";
/// The manual preset field's label.
pub const MANUAL_LABEL: &str = "Save current toggles as preset";
/// The manual preset field's placeholder.
pub const MANUAL_PLACEHOLDER: &str = "e.g. My DXVK tweaks";
/// The manual preset button.
pub const MANUAL_BUTTON: &str = "Save preset";

/// A built-in preset from the metadata catalog (`BundledOptimizationPreset`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BundledPreset {
    /// Catalog id; its TOML key is [`bundled_key`] of it.
    pub preset_id: String,
    /// Display name.
    pub display_name: String,
    /// GPU vendor it targets.
    pub vendor: String,
    /// Its mode (`quality`, `performance`, …).
    pub mode: String,
    /// The option ids it enables.
    pub enabled_option_ids: Vec<String>,
}

/// The TOML key of built-in preset `preset_id` (`bundledOptimizationTomlKey`).
#[must_use]
pub fn bundled_key(preset_id: &str) -> String {
    format!("{BUNDLED_PRESET_KEY_PREFIX}{}", preset_id.trim())
}

/// One select entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetOption {
    /// The value chosen ([`PresetChoice::of`] decodes it).
    pub value: String,
    /// What the list shows.
    pub label: String,
    /// "Built-in" on the catalog presets.
    pub badge: Option<&'static str>,
}

/// One labelled group of the select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetGroup {
    /// "Built-in" or "Saved".
    pub label: &'static str,
    /// Its entries.
    pub options: Vec<PresetOption>,
}

/// The select: its groups and the value it shows (`None`: the placeholder).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PresetMenu {
    /// "Built-in", then "Saved"; an empty group is left out.
    pub groups: Vec<PresetGroup>,
    /// The active preset, when the select lists it.
    pub value: Option<String>,
}

impl PresetMenu {
    /// The menu of `bundled` presets and the profile's `saved` preset keys,
    /// with `active` (`launch.active_preset`) selected when listed.
    ///
    /// Saved keys under `bundled/` are left out, except the active one when
    /// the catalog no longer has it (Classic's orphan entry).
    #[must_use]
    pub fn new<'a>(
        bundled: &[BundledPreset],
        saved: impl IntoIterator<Item = &'a str>,
        active: &str,
    ) -> Self {
        let active = active.trim();
        let saved: BTreeSet<&str> = saved.into_iter().collect();
        let catalog_keys: BTreeSet<String> = bundled
            .iter()
            .map(|preset| bundled_key(&preset.preset_id))
            .collect();
        let mut saved_options: Vec<PresetOption> = saved
            .iter()
            .filter(|name| !name.starts_with(BUNDLED_PRESET_KEY_PREFIX))
            .map(|name| PresetOption {
                value: (*name).to_owned(),
                label: (*name).to_owned(),
                badge: None,
            })
            .collect();
        if !active.is_empty()
            && saved.contains(active)
            && !catalog_keys.contains(active)
            && !saved_options.iter().any(|option| option.value == active)
        {
            saved_options.push(PresetOption {
                value: active.to_owned(),
                label: active.to_owned(),
                badge: None,
            });
        }
        let mut groups = Vec::new();
        if !bundled.is_empty() {
            groups.push(PresetGroup {
                label: "Built-in",
                options: bundled
                    .iter()
                    .map(|preset| PresetOption {
                        value: bundled_key(&preset.preset_id),
                        label: preset.display_name.clone(),
                        badge: Some("Built-in"),
                    })
                    .collect(),
            });
        }
        let listed = catalog_keys.contains(active)
            || saved_options.iter().any(|option| option.value == active);
        if !saved_options.is_empty() {
            groups.push(PresetGroup {
                label: "Saved",
                options: saved_options,
            });
        }
        Self {
            groups,
            value: (!active.is_empty() && listed).then(|| active.to_owned()),
        }
    }

    /// Whether the select shows at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// The groups flattened for a plain select: `(value, label)` with the
    /// option's badge, else its group, after the label
    /// (`"NVIDIA performance · Built-in"`, `"My tweaks · Saved"`).
    #[must_use]
    pub fn flat_options(&self) -> Vec<(String, String)> {
        self.groups
            .iter()
            .flat_map(|group| {
                group.options.iter().map(move |option| {
                    let tag = option.badge.unwrap_or(group.label);
                    (option.value.clone(), format!("{} · {tag}", option.label))
                })
            })
            .collect()
    }
}

/// What choosing a select value does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetChoice {
    /// Materialize and activate built-in preset `preset_id`
    /// (`profile_apply_bundled_optimization_preset`).
    Bundled(String),
    /// Switch to the saved preset with this key (`switch_active_preset`).
    Saved(String),
}

impl PresetChoice {
    /// The choice of select value `value` (`handleOptimizationPresetChange`):
    /// a `bundled/` key the catalog still has applies that preset; anything
    /// else switches to the saved preset of that key.
    #[must_use]
    pub fn of(value: &str, bundled: &[BundledPreset]) -> Self {
        if let Some(preset_id) = value.strip_prefix(BUNDLED_PRESET_KEY_PREFIX) {
            if bundled.iter().any(|preset| preset.preset_id == preset_id) {
                return Self::Bundled(preset_id.to_owned());
            }
        }
        Self::Saved(value.to_owned())
    }

    /// The option ids the choice enables, when known: the catalog preset's or
    /// the saved preset's.
    #[must_use]
    pub fn target_ids<'a>(
        &self,
        bundled: &'a [BundledPreset],
        saved: &'a BTreeMap<String, Vec<String>>,
    ) -> Option<&'a [String]> {
        match self {
            Self::Bundled(id) => bundled
                .iter()
                .find(|preset| &preset.preset_id == id)
                .map(|preset| preset.enabled_option_ids.as_slice()),
            Self::Saved(key) => saved.get(key).map(Vec::as_slice),
        }
    }

    /// The `launch.presets` key the choice applies.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Bundled(id) => bundled_key(id),
            Self::Saved(key) => key.clone(),
        }
    }

    /// The name the confirmation prompt shows.
    #[must_use]
    pub fn display_name(&self, bundled: &[BundledPreset]) -> String {
        match self {
            Self::Bundled(id) => bundled
                .iter()
                .find(|preset| &preset.preset_id == id)
                .map_or_else(|| id.clone(), |preset| preset.display_name.clone()),
            Self::Saved(key) => key.trim().to_owned(),
        }
    }
}

/// Whether applying the preset stored under `target_key` that enables
/// `target` would overwrite local edits. Toggles held by another active
/// preset survive the switch (core mirrors every toggle into the active
/// preset's table), so only a switch away from no preset, or a re-apply of
/// the active preset itself, can lose them: then it does when some ids are
/// enabled and the preset would change them.
#[must_use]
pub fn overwrites_local_edits(
    enabled: &[String],
    active: &str,
    saved: &BTreeMap<String, Vec<String>>,
    target_key: &str,
    target: &[String],
) -> bool {
    let active = active.trim();
    if !active.is_empty() && saved.contains_key(active) && active != target_key.trim() {
        return false;
    }
    if enabled.is_empty() {
        return false;
    }
    let now: BTreeSet<&str> = enabled.iter().map(String::as_str).collect();
    let next: BTreeSet<&str> = target.iter().map(String::as_str).collect();
    now != next
}

/// The confirmation prompt: title, message and the confirm button.
#[must_use]
pub fn overwrite_prompt(preset: &str, enabled: usize) -> (String, String, &'static str) {
    let options =
        super::super::conflicts::count_label(enabled, "enabled option", "enabled options");
    (
        "Replace current optimizations?".to_owned(),
        format!(
            "Applying \u{201c}{preset}\u{201d} replaces your {options}, which are not saved in a preset. Save them as a preset first to keep them."
        ),
        "Apply preset",
    )
}

/// The "Save preset" name as written (trimmed).
///
/// # Errors
/// Classic's chip warning for a blank name or one under `bundled/`.
pub fn manual_preset_name(raw: &str) -> Result<String, ToggleBlocked> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ToggleBlocked {
            label: "Preset name required",
            detail: "Enter a name for the new preset.".to_owned(),
        });
    }
    if name.starts_with(BUNDLED_PRESET_KEY_PREFIX) {
        return Err(ToggleBlocked {
            label: "Reserved name",
            detail: "Names starting with bundled/ are reserved for app-shipped GPU presets."
                .to_owned(),
        });
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(id: &str, name: &str, ids: &[&str]) -> BundledPreset {
        BundledPreset {
            preset_id: id.into(),
            display_name: name.into(),
            enabled_option_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            ..BundledPreset::default()
        }
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn the_menu_lists_built_in_then_saved_and_hides_materialized_built_ins() {
        let bundled = [preset("nvidia_perf", "NVIDIA performance", &["a"])];
        let menu = PresetMenu::new(
            &bundled,
            ["bundled/nvidia_perf", "mine", "zzz"],
            "bundled/nvidia_perf",
        );
        assert_eq!(menu.groups.len(), 2);
        assert_eq!(menu.groups[0].label, "Built-in");
        assert_eq!(menu.groups[0].options[0].value, "bundled/nvidia_perf");
        assert_eq!(menu.groups[0].options[0].badge, Some("Built-in"));
        assert_eq!(
            menu.groups[1]
                .options
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            ["mine", "zzz"]
        );
        assert_eq!(menu.value.as_deref(), Some("bundled/nvidia_perf"));
    }

    #[test]
    fn an_active_built_in_the_catalog_dropped_shows_as_a_saved_orphan() {
        let menu = PresetMenu::new(&[], ["bundled/old"], " bundled/old ");
        assert_eq!(menu.groups.len(), 1);
        assert_eq!(menu.groups[0].label, "Saved");
        assert_eq!(menu.groups[0].options[0].value, "bundled/old");
        assert_eq!(menu.value.as_deref(), Some("bundled/old"));
    }

    #[test]
    fn an_unlisted_active_preset_shows_the_placeholder_and_no_groups_hide_the_select() {
        let menu = PresetMenu::new(&[], ["mine"], "gone");
        assert_eq!(menu.value, None);
        assert!(PresetMenu::new(&[], [], "").is_empty());
    }

    #[test]
    fn a_choice_decodes_catalog_keys_and_falls_back_to_saved() {
        let bundled = [preset("amd", "AMD", &["x", "y"])];
        assert_eq!(
            PresetChoice::of("bundled/amd", &bundled),
            PresetChoice::Bundled("amd".into())
        );
        assert_eq!(
            PresetChoice::of("bundled/gone", &bundled),
            PresetChoice::Saved("bundled/gone".into())
        );
        let saved = BTreeMap::from([("mine".to_owned(), strings(&["z"]))]);
        assert_eq!(
            PresetChoice::Bundled("amd".into()).target_ids(&bundled, &saved),
            Some(strings(&["x", "y"]).as_slice())
        );
        assert_eq!(
            PresetChoice::Saved("mine".into()).target_ids(&bundled, &saved),
            Some(strings(&["z"]).as_slice())
        );
        assert_eq!(
            PresetChoice::Bundled("amd".into()).display_name(&bundled),
            "AMD"
        );
    }

    #[test]
    fn only_unsaved_toggles_that_would_change_need_a_confirmation() {
        let saved = BTreeMap::from([("mine".to_owned(), strings(&["a"]))]);
        let enabled = strings(&["a", "b"]);
        assert!(overwrites_local_edits(
            &enabled,
            "",
            &saved,
            "other",
            &strings(&["c"])
        ));
        assert!(overwrites_local_edits(
            &enabled,
            "gone",
            &saved,
            "other",
            &strings(&["c"])
        ));
        // Held by the active preset: nothing is lost by a switch.
        assert!(!overwrites_local_edits(
            &enabled,
            " mine ",
            &saved,
            "other",
            &strings(&["c"])
        ));
        // Re-applying the active preset would replace the ids added to it.
        assert!(overwrites_local_edits(
            &enabled,
            " mine ",
            &saved,
            "mine",
            &strings(&["c"])
        ));
        // Nothing enabled, or the same set in another order.
        assert!(!overwrites_local_edits(
            &[],
            "",
            &saved,
            "other",
            &strings(&["c"])
        ));
        assert!(!overwrites_local_edits(
            &enabled,
            "",
            &saved,
            "other",
            &strings(&["b", "a"])
        ));
    }

    #[test]
    fn the_prompt_names_the_preset_and_counts_the_options() {
        let (title, message, confirm) = overwrite_prompt("AMD", 1);
        assert_eq!(title, "Replace current optimizations?");
        assert!(message.contains("\u{201c}AMD\u{201d}"));
        assert!(message.contains("your 1 enabled option,"));
        assert_eq!(confirm, "Apply preset");
    }

    #[test]
    fn manual_names_are_trimmed_and_bundled_ones_refused() {
        assert_eq!(manual_preset_name("  Mine ").unwrap(), "Mine");
        assert_eq!(
            manual_preset_name("  ").unwrap_err().label,
            "Preset name required"
        );
        let reserved = manual_preset_name("bundled/x").unwrap_err();
        assert_eq!(reserved.label, "Reserved name");
        assert_eq!(
            reserved.detail,
            "Names starting with bundled/ are reserved for app-shipped GPU presets."
        );
    }
}
