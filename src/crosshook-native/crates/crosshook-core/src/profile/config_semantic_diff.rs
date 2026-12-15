//! TOML-aware semantic diff for config revision snapshots.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use toml::Value;

/// Maximum semantic changes returned in a single diff response.
pub const MAX_SEMANTIC_CHANGES: usize = 500;

/// Kind of semantic change at a dotted TOML path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticChangeKind {
    Added,
    Removed,
    Changed,
}

/// A single field-level change between two parsed TOML snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticChange {
    pub path: String,
    pub change_type: SemanticChangeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_value: Option<String>,
}

/// Result of a semantic diff operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticDiffResult {
    pub changes: Vec<SemanticChange>,
    pub truncated: bool,
    pub parse_failed: bool,
}

/// Compare two TOML snapshot strings semantically. On parse failure returns
/// `parse_failed = true` with an empty change list so callers can fall back to
/// unified diff output.
pub fn compute_semantic_diff(old_text: &str, new_text: &str) -> SemanticDiffResult {
    let old_value = match toml::from_str::<Value>(old_text) {
        Ok(v) => v,
        Err(_) => {
            return SemanticDiffResult {
                changes: Vec::new(),
                truncated: false,
                parse_failed: true,
            };
        }
    };
    let new_value = match toml::from_str::<Value>(new_text) {
        Ok(v) => v,
        Err(_) => {
            return SemanticDiffResult {
                changes: Vec::new(),
                truncated: false,
                parse_failed: true,
            };
        }
    };

    if old_value == new_value {
        return SemanticDiffResult {
            changes: Vec::new(),
            truncated: false,
            parse_failed: false,
        };
    }

    let mut changes = Vec::new();
    collect_changes("", &old_value, &new_value, &mut changes);
    changes.sort_by(|a, b| a.path.cmp(&b.path));

    let truncated = changes.len() > MAX_SEMANTIC_CHANGES;
    if truncated {
        changes.truncate(MAX_SEMANTIC_CHANGES);
    }

    SemanticDiffResult {
        changes,
        truncated,
        parse_failed: false,
    }
}

fn collect_changes(path: &str, old: &Value, new: &Value, out: &mut Vec<SemanticChange>) {
    if old == new {
        return;
    }

    match (old, new) {
        (Value::Table(old_table), Value::Table(new_table)) => {
            let keys: BTreeSet<&String> = old_table.keys().chain(new_table.keys()).collect();
            for key in keys {
                let child_path = join_path(path, key);
                match (old_table.get(key), new_table.get(key)) {
                    (None, Some(new_val)) => out.push(SemanticChange {
                        path: child_path,
                        change_type: SemanticChangeKind::Added,
                        old_value: None,
                        new_value: Some(value_to_display(new_val)),
                    }),
                    (Some(old_val), None) => out.push(SemanticChange {
                        path: child_path,
                        change_type: SemanticChangeKind::Removed,
                        old_value: Some(value_to_display(old_val)),
                        new_value: None,
                    }),
                    (Some(old_val), Some(new_val)) => {
                        collect_changes(&child_path, old_val, new_val, out);
                    }
                    (None, None) => {}
                }
            }
        }
        _ => {
            let (old_display, new_display) = changed_pair_display(old, new);
            out.push(SemanticChange {
                path: path.to_string(),
                change_type: SemanticChangeKind::Changed,
                old_value: Some(old_display),
                new_value: Some(new_display),
            });
        }
    }
}

fn join_path(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

/// Renders both sides of a changed value. When the readable forms match (a
/// type-only change such as `"60"` to `60`), both sides fall back to TOML
/// literal syntax so strings keep their quotes and the change stays visible.
fn changed_pair_display(old: &Value, new: &Value) -> (String, String) {
    let old_display = value_to_display(old);
    let new_display = value_to_display(new);
    if old_display == new_display {
        (old.to_string(), new.to_string())
    } else {
        (old_display, new_display)
    }
}

/// Renders a TOML value for the history diff view. Strings are shown raw,
/// tables as a TOML document, and every other value (bools, numbers, dates,
/// arrays) through `Value`'s `Display`, which uses the value serializer: the
/// document serializer behind `toml::to_string` rejects bare scalars and arrays.
fn value_to_display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Table(table) => toml::to_string(table)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| value.to_string()),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_only_keys_produces_no_changes() {
        let a = "[game]\nname = \"Test\"\n[launch]\nmethod = \"proton_run\"\n";
        let b = "[launch]\nmethod = \"proton_run\"\n[game]\nname = \"Test\"\n";
        let result = compute_semantic_diff(a, b);
        assert!(!result.parse_failed);
        assert!(result.changes.is_empty());
    }

    #[test]
    fn detects_changed_scalar_field() {
        let old = "[game]\nname = \"Before\"\n";
        let new = "[game]\nname = \"After\"\n";
        let result = compute_semantic_diff(old, new);
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].path, "game.name");
        assert_eq!(result.changes[0].change_type, SemanticChangeKind::Changed);
        assert_eq!(result.changes[0].old_value.as_deref(), Some("Before"));
        assert_eq!(result.changes[0].new_value.as_deref(), Some("After"));
    }

    #[test]
    fn detects_added_and_removed_sections() {
        let old = "[game]\nname = \"Test\"\n";
        let new = "[game]\nname = \"Test\"\n[trainer]\npath = \"trainer.exe\"\n";
        let result = compute_semantic_diff(old, new);
        assert!(result
            .changes
            .iter()
            .any(|c| c.path == "trainer" && c.change_type == SemanticChangeKind::Added));
    }

    #[test]
    fn non_string_values_render_as_toml_not_debug() {
        let old =
            "[launch]\nnetwork_isolation = false\ntimeout = 60\nratio = 1.5\nargs = [\"a\"]\n";
        let new = "[launch]\nnetwork_isolation = true\ntimeout = 90\nratio = 2.5\nargs = [\"a\", \"b\"]\n";
        let result = compute_semantic_diff(old, new);
        let shown = |path: &str| {
            let change = result
                .changes
                .iter()
                .find(|c| c.path == path)
                .expect("change present");
            (change.old_value.clone(), change.new_value.clone())
        };
        assert_eq!(
            shown("launch.network_isolation"),
            (Some("false".into()), Some("true".into()))
        );
        assert_eq!(
            shown("launch.timeout"),
            (Some("60".into()), Some("90".into()))
        );
        assert_eq!(
            shown("launch.ratio"),
            (Some("1.5".into()), Some("2.5".into()))
        );
        assert_eq!(
            shown("launch.args"),
            (Some("[\"a\"]".into()), Some("[\"a\", \"b\"]".into()))
        );
    }

    #[test]
    fn type_only_change_keeps_string_quotes() {
        let result = compute_semantic_diff("timeout = \"60\"\n", "timeout = 60\n");
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].old_value.as_deref(), Some("\"60\""));
        assert_eq!(result.changes[0].new_value.as_deref(), Some("60"));
    }

    #[test]
    fn added_table_renders_as_toml_document() {
        let old = "[game]\nname = \"Test\"\n";
        let new = "[game]\nname = \"Test\"\n[trainer]\nenabled = true\n";
        let result = compute_semantic_diff(old, new);
        let added = result
            .changes
            .iter()
            .find(|c| c.path == "trainer")
            .expect("trainer added");
        assert_eq!(added.new_value.as_deref(), Some("enabled = true"));
    }

    #[test]
    fn parse_failure_sets_flag() {
        let result = compute_semantic_diff("not valid toml {{{", "[game]\nname = \"ok\"\n");
        assert!(result.parse_failed);
        assert!(result.changes.is_empty());
    }
}
