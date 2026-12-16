use std::collections::HashMap;
use std::path::PathBuf;

use crate::profile::naming::{derive_unique_profile_name, slugify_profile_name};
use crate::profile::{gate_custom_env, ProfileStore, ProfileStoreError};

use super::error::LutrisImportError;
use super::map::{is_wine_or_proton_runner, map_lutris_to_profile, MappedLutrisInput};
use super::parse::LutrisGameConfig;
use super::paths::{
    discover_lutris_root, list_game_configs, read_contained_config, read_pga_games, PgaGame,
};
use super::types::{
    LutrisImportEntry, LutrisImportEntryResult, LutrisImportOutcome, LutrisImportPreview,
    LutrisImportProgress, LutrisImportResult,
};
use crate::fs_util::PinnedRoot;

const LUTRIS_FALLBACK_PROFILE_NAME: &str = "lutris-game";
const NO_FREE_NAME_MESSAGE: &str = "No free profile name.";

pub fn preview_lutris_import(
    root: Option<PathBuf>,
    profile_store: Option<&ProfileStore>,
) -> Result<LutrisImportPreview, LutrisImportError> {
    let lutris_root = match root {
        Some(path) if path.is_dir() => Some(path),
        Some(_) => None,
        None => discover_lutris_root(),
    };

    let Some(lutris_root) = lutris_root else {
        return Ok(LutrisImportPreview {
            entries: Vec::new(),
            lutris_root: None,
            diagnostics: vec!["Lutris library directory was not found.".to_string()],
        });
    };

    let mut diagnostics = Vec::new();
    let pga_games = match read_pga_games(&lutris_root) {
        Ok(games) => games,
        Err(error) => {
            diagnostics.push(error.to_string());
            Vec::new()
        }
    };

    let pga_by_configpath: HashMap<String, PgaGame> = pga_games
        .into_iter()
        .filter_map(|game| game.configpath.clone().map(|configpath| (configpath, game)))
        .collect();

    let existing_names = profile_store
        .and_then(|store| store.list().ok())
        .unwrap_or_default();

    let mut entries: Vec<LutrisImportEntry> = Vec::new();
    let pinned_root = match PinnedRoot::open(&lutris_root) {
        Ok(pinned) => pinned,
        Err(error) => {
            diagnostics.push(format!(
                "Lutris library directory could not be opened: {error}"
            ));
            return Ok(LutrisImportPreview {
                entries,
                lutris_root: Some(lutris_root),
                diagnostics,
            });
        }
    };
    for config_path in list_game_configs(&lutris_root) {
        let config_stem = config_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();

        let pga = pga_by_configpath.get(&config_stem).cloned();

        let config = match read_contained_config(&pinned_root, &config_path) {
            Ok(parsed) => parsed,
            Err(error) => {
                diagnostics.push(format!("Skipped '{}': {error}", config_path.display()));
                continue;
            }
        };

        if let Some(pga_row) = &pga {
            if !is_wine_or_proton_runner(&pga_row.runner) {
                continue;
            }
        } else if !yaml_indicates_wine_or_proton(&config) {
            continue;
        }

        let mapped = map_lutris_to_profile(MappedLutrisInput {
            config,
            pga,
            lutris_root: lutris_root.clone(),
            source_path: config_path.clone(),
        });

        let base_name = slugify_profile_name(&mapped.game_name, LUTRIS_FALLBACK_PROFILE_NAME);
        let suggested_name = derive_unique_profile_name(
            &base_name,
            existing_names
                .iter()
                .map(String::as_str)
                .chain(entries.iter().map(|entry| entry.suggested_name.as_str())),
        );

        entries.push(LutrisImportEntry {
            source_path: config_path,
            suggested_name,
            game_name: mapped.game_name,
            runner: mapped.runner,
            mapped: mapped.profile,
            warnings: mapped.warnings,
            importable: mapped.importable,
        });
    }

    Ok(LutrisImportPreview {
        entries,
        lutris_root: Some(lutris_root),
        diagnostics,
    })
}

/// Applies a Lutris import batch, importing each entry under a unique name, and
/// reports every entry through `on_progress` as soon as it is settled, in
/// submission order.
///
/// A report is issued after the entry's TOML write (for an imported entry)
/// and before the next entry is attempted, on the calling thread. The loop
/// never stops at a failing entry: per-entry failures and skips are reported,
/// not returned as errors.
///
/// # Errors
///
/// Returns the store error, before any entry is attempted or reported, when
/// the existing profiles cannot be listed: without that list every name would
/// look free and an import could overwrite an existing profile.
pub fn apply_lutris_import_with_progress(
    store: &ProfileStore,
    entries: Vec<LutrisImportEntry>,
    mut on_progress: impl FnMut(LutrisImportProgress),
) -> Result<LutrisImportResult, ProfileStoreError> {
    let total = entries.len();
    let mut results = Vec::with_capacity(total);
    let mut imported_count = 0usize;
    let mut skipped_count = 0usize;
    let mut failed_count = 0usize;
    let mut reserved_names = store.list()?;

    for (index, entry) in entries.into_iter().enumerate() {
        let result = apply_entry(store, &mut reserved_names, entry);
        match result.outcome {
            LutrisImportOutcome::Imported => imported_count += 1,
            LutrisImportOutcome::Skipped => skipped_count += 1,
            LutrisImportOutcome::Failed => failed_count += 1,
        }
        on_progress(LutrisImportProgress::of(index, total, &result));
        results.push(result);
    }

    Ok(LutrisImportResult {
        results,
        imported_count,
        skipped_count,
        failed_count,
    })
}

/// Imports one entry, reserving its written name in `reserved_names` so a
/// later entry of the same batch derives a different unique name.
fn apply_entry(
    store: &ProfileStore,
    reserved_names: &mut Vec<String>,
    mut entry: LutrisImportEntry,
) -> LutrisImportEntryResult {
    if !entry.importable {
        return LutrisImportEntryResult {
            entry,
            outcome: LutrisImportOutcome::Skipped,
            profile_name: None,
            profile_path: None,
            error: Some("Entry is not importable.".to_string()),
        };
    }

    // Validate and trim before the unique-name check: `reserved_names`
    // holds stored (trimmed) names, so a padded name would otherwise
    // pass as unique and then overwrite the trimmed profile on save.
    match ProfileStore::validate_profile_name(&entry.suggested_name) {
        Ok(name) => entry.suggested_name = name,
        Err(error) => {
            return LutrisImportEntryResult {
                entry,
                outcome: LutrisImportOutcome::Failed,
                profile_name: None,
                profile_path: None,
                error: Some(error.to_string()),
            };
        }
    }

    let profile_name = derive_unique_profile_name(
        &entry.suggested_name,
        reserved_names.iter().map(String::as_str),
    );
    // Every candidate name, the last fallback included, is already taken:
    // saving it would overwrite that profile.
    if reserved_names.contains(&profile_name) {
        return LutrisImportEntryResult {
            entry,
            outcome: LutrisImportOutcome::Failed,
            profile_name: None,
            profile_path: None,
            error: Some(NO_FREE_NAME_MESSAGE.to_string()),
        };
    }

    // An imported profile is new: every problem env entry is rejected.
    if let Err(issue) = gate_custom_env(&entry.mapped.launch.custom_env_vars, &Default::default()) {
        return LutrisImportEntryResult {
            entry,
            outcome: LutrisImportOutcome::Failed,
            profile_name: None,
            profile_path: None,
            error: Some(issue.to_string()),
        };
    }

    match store.save(&profile_name, &entry.mapped) {
        Ok(()) => {
            reserved_names.push(profile_name.clone());
            let profile_path = store
                .profile_path(&profile_name)
                .map(|path| path.to_path_buf())
                .ok();
            LutrisImportEntryResult {
                entry,
                outcome: LutrisImportOutcome::Imported,
                profile_name: Some(profile_name),
                profile_path,
                error: None,
            }
        }
        Err(error) => LutrisImportEntryResult {
            entry,
            outcome: LutrisImportOutcome::Failed,
            profile_name: None,
            profile_path: None,
            error: Some(error.to_string()),
        },
    }
}

fn yaml_indicates_wine_or_proton(config: &LutrisGameConfig) -> bool {
    config.wine.is_some()
        || config
            .runner
            .as_deref()
            .is_some_and(is_wine_or_proton_runner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    fn write_sample_lutris_tree(root: &Path) {
        let games_dir = root.join("games");
        fs::create_dir_all(&games_dir).unwrap();
        fs::write(
            games_dir.join("sample-game.yml"),
            r#"name: Sample Game
game:
  exe: /games/sample/game.exe
  prefix: ~/Games/sample-prefix
wine:
  version: lutris-GE-Proton8-14-x86_64
  esync: false
system:
  env:
    WINEDLLOVERRIDES: d3d11=
"#,
        )
        .unwrap();

        let db_path = root.join("pga.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE games (
                id INTEGER PRIMARY KEY,
                name TEXT,
                slug TEXT,
                runner TEXT,
                directory TEXT,
                configpath TEXT
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO games (name, slug, runner, directory, configpath)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                "Sample Game",
                "sample-game",
                "wine",
                "/games/sample",
                "sample-game"
            ],
        )
        .unwrap();
    }

    #[test]
    fn preview_is_read_only() {
        let temp = tempdir().unwrap();
        write_sample_lutris_tree(temp.path());

        let preview = preview_lutris_import(Some(temp.path().to_path_buf()), None).unwrap();
        assert_eq!(preview.entries.len(), 1);
        assert!(preview.lutris_root.is_some());
        assert!(!temp.path().join("profiles").exists());
    }

    #[test]
    fn apply_writes_importable_profiles() {
        let temp = tempdir().unwrap();
        write_sample_lutris_tree(temp.path());
        let profiles_dir = temp.path().join("profiles");
        fs::create_dir_all(&profiles_dir).unwrap();

        let preview = preview_lutris_import(Some(temp.path().to_path_buf()), None).unwrap();
        let store = ProfileStore::with_base_path(profiles_dir.clone());
        let result = apply_lutris_import_with_progress(&store, preview.entries, |_| {}).unwrap();
        assert_eq!(result.imported_count, 1);
        assert!(profiles_dir.join("sample-game.toml").exists());
    }
}
