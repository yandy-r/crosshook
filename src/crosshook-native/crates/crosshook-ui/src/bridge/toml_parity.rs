//! Key-level comparison of TOML files for the Classic round-trip tests
//! (YAN-905): flattens a document into dotted leaf paths so a test can assert
//! that a save lost no key and changed no value it did not mean to.

use std::collections::BTreeMap;

/// Every leaf of `text` by dotted path (`ui.panes.library.size`). Arrays and
/// inline values are leaves; tables recurse.
pub(crate) fn leaves(text: &str) -> BTreeMap<String, toml::Value> {
    let table: toml::Table = text.parse().expect("the file is valid TOML");
    let mut out = BTreeMap::new();
    collect("", &table, &mut out);
    out
}

fn collect(prefix: &str, table: &toml::Table, out: &mut BTreeMap<String, toml::Value>) {
    for (key, value) in table {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::Table(child) => collect(&path, child, out),
            leaf => {
                out.insert(path, leaf.clone());
            }
        }
    }
}

/// Asserts that every leaf of `before` is still in `after` with the same
/// value, except the paths in `changed`, which must hold the given values.
pub(crate) fn assert_kept(
    before: &BTreeMap<String, toml::Value>,
    after: &BTreeMap<String, toml::Value>,
    changed: &[(&str, toml::Value)],
    context: &str,
) {
    for (path, value) in before {
        if changed.iter().any(|(changed, _)| changed == path) {
            continue;
        }
        assert_eq!(
            after.get(path),
            Some(value),
            "{context}: `{path}` was lost or changed"
        );
    }
    for (path, value) in changed {
        assert_eq!(after.get(*path), Some(value), "{context}: `{path}`");
    }
}
