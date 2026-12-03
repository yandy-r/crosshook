//! [`OptimizationsRecord`]: what the Optimizations sub-tab loads and edits of
//! a profile: `launch.optimizations.enabled_option_ids`, `launch.active_preset`
//! and the saved presets of `launch.presets`.

use std::collections::BTreeMap;

/// The profile's launch optimizations as the tab holds them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OptimizationsRecord {
    /// `launch.optimizations.enabled_option_ids`, in saved order.
    pub enabled_option_ids: Vec<String>,
    /// `launch.active_preset`; blank without one.
    pub active_preset: String,
    /// `launch.presets`: each saved preset's enabled ids, by key.
    pub presets: BTreeMap<String, Vec<String>>,
}

impl OptimizationsRecord {
    /// The record with `ids` enabled, as a section save leaves it: core
    /// mirrors the ids into the active preset's table when it has one
    /// (`GameProfile::apply_launch_optimizations`).
    #[must_use]
    pub fn with_enabled(&self, ids: Vec<String>) -> Self {
        let mut next = self.clone();
        let active = next.active_preset.trim().to_owned();
        if let Some(slot) = next.presets.get_mut(&active) {
            slot.clone_from(&ids);
        }
        next.enabled_option_ids = ids;
        next
    }

    /// The saved preset keys, in key order.
    pub fn preset_keys(&self) -> impl Iterator<Item = &str> {
        self.presets.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabling_mirrors_into_the_active_preset_only() {
        let record = OptimizationsRecord {
            enabled_option_ids: vec!["a".into()],
            active_preset: " mine ".into(),
            presets: BTreeMap::from([
                ("mine".to_owned(), vec!["a".to_owned()]),
                ("other".to_owned(), vec!["c".to_owned()]),
            ]),
        };
        let next = record.with_enabled(vec!["a".into(), "b".into()]);
        assert_eq!(next.enabled_option_ids, ["a", "b"]);
        assert_eq!(next.presets["mine"], ["a", "b"]);
        assert_eq!(next.presets["other"], ["c"]);
        let none = OptimizationsRecord::default().with_enabled(vec!["x".into()]);
        assert!(none.presets.is_empty());
        assert_eq!(record.preset_keys().collect::<Vec<_>>(), ["mine", "other"]);
    }
}
