//! Lutris import runs the profile env gate (YAN-1581): an entry whose
//! mapped profile carries a reserved key or an unsafe value fails, nothing
//! is written for it, and the rest of the batch still imports.

use std::path::PathBuf;

use tempfile::tempdir;

use crate::profile::lutris_import::apply_lutris_import_with_progress;
use crate::profile::{GameProfile, LutrisImportEntry, LutrisImportOutcome, ProfileStore};

fn entry(suggested_name: &str, env: &[(&str, &str)]) -> LutrisImportEntry {
    let mut mapped = GameProfile::default();
    mapped.launch.custom_env_vars = env
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    LutrisImportEntry {
        source_path: PathBuf::from(format!("/lutris/games/{suggested_name}.yml")),
        suggested_name: suggested_name.to_string(),
        game_name: suggested_name.to_string(),
        runner: "wine".to_string(),
        mapped,
        warnings: Vec::new(),
        importable: true,
    }
}

#[test]
fn entries_with_a_reserved_key_or_an_unsafe_value_fail_and_the_rest_import() {
    let temp = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp.path().join("profiles"));
    let batch = vec![
        entry("reserved", &[("LD_PRELOAD", "/tmp/evil.so")]),
        entry("unsafe", &[("DXVK_HUD", "fps\0x")]),
        entry("clean", &[("DXVK_HUD", "fps")]),
    ];

    let result = apply_lutris_import_with_progress(&store, batch, |_| {}).unwrap();

    let outcomes: Vec<_> = result.results.iter().map(|r| r.outcome).collect();
    assert_eq!(
        outcomes,
        [
            LutrisImportOutcome::Failed,
            LutrisImportOutcome::Failed,
            LutrisImportOutcome::Imported
        ]
    );
    let reserved_error = result.results[0].error.as_deref().unwrap();
    assert!(
        reserved_error.contains("'LD_PRELOAD' is reserved"),
        "{reserved_error}"
    );
    let unsafe_error = result.results[1].error.as_deref().unwrap();
    assert!(
        unsafe_error.contains("cannot contain NUL"),
        "{unsafe_error}"
    );
    assert_eq!(result.imported_count, 1);
    assert_eq!(result.failed_count, 2);
    assert_eq!(store.list().unwrap(), ["clean"]);
}
