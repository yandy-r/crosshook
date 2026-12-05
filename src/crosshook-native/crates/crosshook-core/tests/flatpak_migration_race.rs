//! Two first-run Flatpak migrations racing on the same host source and sandbox
//! target (YAN-1938): for example two launches when the instance lock is
//! unavailable. Exactly one of them imports each item, nothing is lost or
//! half-copied, and no staging directory is left behind.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::thread;

use crosshook_core::flatpak_migration::{run_for_roots, MigrationOutcome, DATA_INCLUDE_SUBTREES};
use tempfile::TempDir;

/// Enough files per subtree that each copy takes long enough to overlap.
const FILES_PER_SUBTREE: usize = 200;
const ROUNDS: usize = 8;

fn write(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, content).expect("write fixture file");
}

fn populate_host(home: &Path) {
    for i in 0..FILES_PER_SUBTREE {
        write(
            &home.join(format!(".config/crosshook/profiles/p{i}.toml")),
            format!("[profile]\nname = \"p{i}\"\n").as_bytes(),
        );
        for subtree in DATA_INCLUDE_SUBTREES {
            write(
                &home.join(format!(".local/share/{subtree}/d{}/f{i}.txt", i % 7)),
                format!("{subtree}:{i}").as_bytes(),
            );
        }
    }
    write(
        &home.join(".local/share/crosshook/metadata.db"),
        b"SQLite format 3\0",
    );
    write(&home.join(".local/share/crosshook/metadata.db-wal"), b"wal");
}

/// Relative paths and contents of every regular file under `root`.
fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_path_buf();
                out.push((rel, fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// Any staging leftover (`*.migrating*`) anywhere under `root`.
fn leftover_stages(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.to_string_lossy().contains(".migrating") {
                out.push(path.clone());
            }
            if path.is_dir() {
                walk(&path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

#[test]
fn two_migrations_racing_on_the_same_source_and_target_import_once() {
    let home = TempDir::new().unwrap();
    populate_host(home.path());

    for round in 0..ROUNDS {
        let sandbox_config = TempDir::new().unwrap();
        let sandbox_data = TempDir::new().unwrap();
        let config_inner = sandbox_config.path().join("crosshook");

        let barrier = Arc::new(Barrier::new(2));
        let racers: Vec<_> = (0..2)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                let home = home.path().to_path_buf();
                let config_inner = config_inner.clone();
                let data = sandbox_data.path().to_path_buf();
                thread::spawn(move || {
                    barrier.wait();
                    run_for_roots(&home, &config_inner, &data)
                })
            })
            .collect();
        let outcomes: Vec<MigrationOutcome> = racers
            .into_iter()
            .map(|racer| racer.join().unwrap().expect("each migration returns Ok"))
            .collect();

        let config_imports = outcomes.iter().filter(|o| o.imported_config).count();
        assert_eq!(
            config_imports, 1,
            "round {round}: config imported exactly once"
        );

        let mut imported: Vec<&str> = outcomes
            .iter()
            .flat_map(|o| o.imported_subtrees.iter().copied())
            .collect();
        imported.sort_unstable();
        let mut expected: Vec<&str> = DATA_INCLUDE_SUBTREES.to_vec();
        expected.push("crosshook/metadata.db");
        expected.sort_unstable();
        assert_eq!(
            imported, expected,
            "round {round}: each item imported exactly once"
        );

        assert_eq!(
            snapshot(&config_inner),
            snapshot(&home.path().join(".config/crosshook")),
            "round {round}: config tree matches the host"
        );
        for subtree in DATA_INCLUDE_SUBTREES {
            assert_eq!(
                snapshot(&sandbox_data.path().join(subtree)),
                snapshot(&home.path().join(".local/share").join(subtree)),
                "round {round}: {subtree} matches the host"
            );
        }
        assert!(
            leftover_stages(sandbox_config.path()).is_empty()
                && leftover_stages(sandbox_data.path()).is_empty(),
            "round {round}: no staging directory left behind"
        );
    }
}
