//! The per-entry progress seam of the core import loop
//! (`apply_lutris_import_with_progress`).

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tempfile::tempdir;

use crate::profile::lutris_import::apply_lutris_import_with_progress;
use crate::profile::{GameProfile, LutrisImportEntry, LutrisImportOutcome, ProfileStore};

/// A hand-built entry named `suggested_name`; `importable` as given.
fn entry(suggested_name: &str, importable: bool) -> LutrisImportEntry {
    LutrisImportEntry {
        source_path: PathBuf::from(format!("/lutris/games/{suggested_name}.yml")),
        suggested_name: suggested_name.to_string(),
        game_name: suggested_name.to_string(),
        runner: "wine".to_string(),
        mapped: GameProfile::default(),
        warnings: Vec::new(),
        importable,
    }
}

fn mixed_batch() -> Vec<LutrisImportEntry> {
    vec![
        entry("sample-game", true),
        // Not importable: skipped before the name is validated.
        entry("disabled", false),
        // A path separator is never a valid profile name.
        entry("../escape", true),
        entry("other-game", true),
    ]
}

#[test]
fn progress_reports_every_entry_in_order_with_its_terminal_status() {
    let temp = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp.path().join("profiles"));

    let reports = Arc::new(Mutex::new(Vec::new()));
    let sink = reports.clone();
    let result = apply_lutris_import_with_progress(&store, mixed_batch(), |report| {
        sink.lock().unwrap().push(report);
    })
    .unwrap();
    let reports = reports.lock().unwrap();

    assert_eq!(reports.len(), 4);
    assert_eq!(
        reports
            .iter()
            .map(|report| report.index)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert!(reports.iter().all(|report| report.total == 4));
    assert_eq!(
        reports
            .iter()
            .map(|report| report.outcome)
            .collect::<Vec<_>>(),
        [
            LutrisImportOutcome::Imported,
            LutrisImportOutcome::Skipped,
            LutrisImportOutcome::Failed,
            LutrisImportOutcome::Imported,
        ]
    );
    assert_eq!(reports[0].profile_name.as_deref(), Some("sample-game"));
    assert_eq!(reports[0].error, None);
    assert_eq!(
        reports[1].error.as_deref(),
        Some("Entry is not importable.")
    );
    assert_eq!(reports[2].profile_name, None);
    assert!(
        reports[2].error.is_some(),
        "an invalid name reports its error"
    );
    assert_eq!(reports[3].profile_name.as_deref(), Some("other-game"));
    assert_eq!(
        reports[3].source_path,
        PathBuf::from("/lutris/games/other-game.yml")
    );
    assert_eq!(reports[3].suggested_name, "other-game");
    // The reports and the result agree entry by entry.
    for (report, entry) in reports.iter().zip(&result.results) {
        assert_eq!(report.outcome, entry.outcome);
        assert_eq!(report.profile_name, entry.profile_name);
        assert_eq!(report.error, entry.error);
        assert_eq!(report.source_path, entry.entry.source_path);
    }
    assert_eq!(result.imported_count, 2);
    assert_eq!(result.skipped_count, 1);
    assert_eq!(result.failed_count, 1);
}

#[test]
fn progress_for_an_imported_entry_is_reported_after_its_toml_is_written() {
    let temp = tempdir().unwrap();
    let profiles_dir = temp.path().join("profiles");
    fs::create_dir_all(&profiles_dir).unwrap();
    let store = ProfileStore::with_base_path(profiles_dir.clone());
    let batch = vec![entry("sample-game", true), entry("other-game", true)];

    apply_lutris_import_with_progress(&store, batch, |report| {
        let written: Vec<bool> = ["sample-game", "other-game"]
            .iter()
            .map(|name| profiles_dir.join(format!("{name}.toml")).exists())
            .collect();
        // Exactly the entries reported so far are on disk.
        for (position, exists) in written.iter().enumerate() {
            assert_eq!(*exists, position <= report.index);
        }
    })
    .unwrap();
}

#[test]
fn the_progress_seam_leaves_the_result_unchanged() {
    let plain = tempdir().unwrap();
    let traced = tempdir().unwrap();
    let plain_store = ProfileStore::with_base_path(plain.path().join("profiles"));
    let traced_store = ProfileStore::with_base_path(traced.path().join("profiles"));

    let expected = apply_lutris_import_with_progress(&plain_store, mixed_batch(), |_| {}).unwrap();
    let mut count = 0usize;
    let actual =
        apply_lutris_import_with_progress(&traced_store, mixed_batch(), |_| count += 1).unwrap();

    assert_eq!(actual.imported_count, expected.imported_count);
    assert_eq!(actual.skipped_count, expected.skipped_count);
    assert_eq!(actual.failed_count, expected.failed_count);
    for (actual, expected) in actual.results.iter().zip(&expected.results) {
        // `profile_path` is store-relative, so it differs by design.
        assert_eq!(actual.entry, expected.entry);
        assert_eq!(actual.outcome, expected.outcome);
        assert_eq!(actual.profile_name, expected.profile_name);
        assert_eq!(actual.error, expected.error);
    }
    assert_eq!(count, expected.results.len());
    assert_eq!(plain_store.list().unwrap(), traced_store.list().unwrap());
}

#[test]
fn an_empty_batch_reports_nothing() {
    let temp = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp.path().join("profiles"));

    let result =
        apply_lutris_import_with_progress(&store, Vec::new(), |_| panic!("no entry to report"))
            .unwrap();

    assert!(result.results.is_empty());
    assert_eq!(result.imported_count, 0);
}

#[test]
fn a_failed_profile_listing_aborts_the_import_before_any_entry() {
    let temp = tempdir().unwrap();
    // A regular file where the profiles directory should be: listing fails.
    let profiles_path = temp.path().join("profiles");
    fs::write(&profiles_path, "not a directory").unwrap();
    let store = ProfileStore::with_base_path(profiles_path.clone());

    let result =
        apply_lutris_import_with_progress(&store, vec![entry("sample-game", true)], |_| {
            panic!("no entry is attempted when the listing fails")
        });

    assert!(result.is_err(), "a listing failure is an error");
    assert_eq!(
        fs::read_to_string(&profiles_path).unwrap(),
        "not a directory"
    );
}

#[test]
fn an_entry_with_no_free_name_fails_instead_of_overwriting() {
    let temp = tempdir().unwrap();
    let profiles_dir = temp.path().join("profiles");
    fs::create_dir_all(&profiles_dir).unwrap();
    // Occupy the base name and every name the unique-name series tries,
    // the final `-copy-1001` fallback included.
    let mut taken = vec!["game".to_string(), "game-copy".to_string()];
    for index in 2..=1000 {
        taken.push(format!("game-{index}"));
        taken.push(format!("game-copy-{index}"));
    }
    taken.push("game-copy-1001".to_string());
    for name in &taken {
        fs::write(profiles_dir.join(format!("{name}.toml")), "sentinel").unwrap();
    }
    let store = ProfileStore::with_base_path(profiles_dir.clone());

    let result =
        apply_lutris_import_with_progress(&store, vec![entry("game", true)], |_| {}).unwrap();

    assert_eq!(result.failed_count, 1);
    assert_eq!(result.imported_count, 0);
    assert_eq!(result.results[0].outcome, LutrisImportOutcome::Failed);
    assert_eq!(result.results[0].profile_name, None);
    assert_eq!(
        result.results[0].error.as_deref(),
        Some("No free profile name.")
    );
    assert_eq!(
        fs::read_to_string(profiles_dir.join("game-copy-1001.toml")).unwrap(),
        "sentinel"
    );
}
