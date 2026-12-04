//! Collection preset import for the review modal (YAN-800): the preview of a
//! picked file as plain review data, and the apply of exactly that preview.
//!
//! The port keeps the core preview it showed, so Import writes what was
//! reviewed even if the file changes on disk afterwards. Every launch default
//! the preset sets is listed for the review, nothing is summarized away.

use crosshook_core::profile::{
    CollectionDefaultsSection, CollectionImportPreview, CollectionPresetProfileDescriptor,
};
use crosshook_view_model::library::collection_import::{
    AmbiguousEntry, ImportCandidate, ImportReview,
};

/// The review data of a core preview.
pub(super) fn review(preview: &CollectionImportPreview) -> ImportReview {
    let manifest = &preview.manifest;
    ImportReview {
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        matched: preview
            .matched
            .iter()
            .map(|entry| {
                (
                    entry.local_profile_name.clone(),
                    first_of(&entry.descriptor, "profile"),
                )
            })
            .collect(),
        ambiguous: preview
            .ambiguous
            .iter()
            .map(|entry| AmbiguousEntry {
                label: first_of(&entry.descriptor, "Unknown"),
                steam_app_id: or_dash(&entry.descriptor.steam_app_id),
                candidates: entry
                    .candidates
                    .iter()
                    .map(|candidate| ImportCandidate {
                        profile: candidate.profile_name.clone(),
                        label: format!(
                            "{} — {}",
                            candidate.profile_name,
                            if candidate.game_name.is_empty() {
                                &candidate.steam_app_id
                            } else {
                                &candidate.game_name
                            }
                        ),
                    })
                    .collect(),
            })
            .collect(),
        unmatched: preview
            .unmatched
            .iter()
            .map(|descriptor| {
                format!(
                    "{} — steam {}",
                    first_of(descriptor, "Descriptor"),
                    or_dash(&descriptor.steam_app_id)
                )
            })
            .collect(),
        defaults: manifest
            .defaults
            .as_ref()
            .map(defaults_lines)
            .unwrap_or_default(),
    }
}

/// One `key = value` line per launch default the preset would store (unknown
/// keys are never stored; they are named on a last line so nothing is hidden).
pub(super) fn defaults_lines(section: &CollectionDefaultsSection) -> Vec<String> {
    let mut stored = section.clone();
    stored.clear_extra();
    let mut lines = Vec::new();
    if !stored.is_empty() {
        if let Ok(value) = serde_json::to_value(&stored) {
            flatten("", &value, &mut lines);
        }
    }
    if !section.extra.is_empty() {
        let keys: Vec<&str> = section.extra.keys().map(String::as_str).collect();
        lines.push(format!("ignored unknown keys: {}", keys.join(", ")));
    }
    lines
}

fn flatten(path: &str, value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        // An empty table still replaces the profile's section (empty optimizations clear
        // them), so it gets a line too.
        serde_json::Value::Object(table) if table.is_empty() && !path.is_empty() => {
            out.push(format!("{path} = {{}}"));
        }
        serde_json::Value::Object(table) => {
            for (key, child) in table {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                flatten(&child_path, child, out);
            }
        }
        other => out.push(format!("{path} = {other}")),
    }
}

/// The descriptor's game name, else its Steam App ID, else `fallback` (Classic labels).
fn first_of(descriptor: &CollectionPresetProfileDescriptor, fallback: &str) -> String {
    [&descriptor.game_name, &descriptor.steam_app_id]
        .into_iter()
        .find(|text| !text.is_empty())
        .cloned()
        .unwrap_or_else(|| fallback.to_owned())
}

fn or_dash(text: &str) -> String {
    if text.is_empty() {
        "—".to_owned()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use crosshook_core::profile::{GamescopeConfig, LaunchOptimizationsSection};

    use super::*;

    /// Every launch-affecting value is listed (the class of gap the community manifest review
    /// had): method, isolation, every env var, optimizations, gamescope, MangoHud.
    #[test]
    fn every_launch_default_gets_a_line() {
        let mut section = CollectionDefaultsSection {
            method: Some("proton_run".into()),
            network_isolation: Some(false),
            optimizations: Some(LaunchOptimizationsSection::default()),
            gamescope: Some(GamescopeConfig {
                enabled: true,
                internal_width: Some(1280),
                ..GamescopeConfig::default()
            }),
            ..CollectionDefaultsSection::default()
        };
        section
            .custom_env_vars
            .insert("LD_PRELOAD".into(), "/tmp/evil.so".into());
        section
            .custom_env_vars
            .insert("DXVK_HUD".into(), "fps".into());
        section.extra.insert("future".into(), true.into());
        let lines = defaults_lines(&section);
        for wanted in [
            "method = \"proton_run\"",
            "network_isolation = false",
            "custom_env_vars.LD_PRELOAD = \"/tmp/evil.so\"",
            "custom_env_vars.DXVK_HUD = \"fps\"",
            "gamescope.enabled = true",
            "gamescope.internal_width = 1280",
            "ignored unknown keys: future",
        ] {
            assert!(
                lines.iter().any(|line| line == wanted),
                "missing {wanted:?} in {lines:#?}"
            );
        }
        assert!(
            lines.iter().any(|line| line == "optimizations = {}"),
            "an empty optimizations override is listed: {lines:#?}"
        );
    }

    #[test]
    fn empty_defaults_list_nothing() {
        assert!(defaults_lines(&CollectionDefaultsSection::default()).is_empty());
    }
}
