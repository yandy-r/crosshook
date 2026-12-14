//! Byte-identical TOML golden tests for `crosshook_core::profile::normalize_profile`.
//!
//! Each `*.input.json` fixture under `tests/fixtures/profile_normalize/` has an
//! `*.expected.toml` next to it: the exact bytes `ProfileStore::save` writes for the
//! normalized profile. Running `normalize_profile` on the input and saving it into a
//! tempdir must reproduce those bytes. Set `UPDATE_PROFILE_NORMALIZE_GOLDEN=1` (refused
//! in CI) to rewrite the `*.expected.toml` files, then review the diff.

use std::fs;
use std::path::{Path, PathBuf};

use crosshook_core::profile::{normalize_profile, GameProfile, ProfileStore};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/profile_normalize")
}

fn input_fixture_paths() -> Vec<PathBuf> {
    let dir = fixture_dir();
    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("read {}: {err}", dir.display()))
        .map(|entry| entry.expect("fixture entry").path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".input.json"))
        })
        .collect();
    paths.sort();
    paths
}

fn save_profile_to_bytes(profile: &GameProfile) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ProfileStore::with_base_path(dir.path().to_path_buf());
    store.save("golden", profile).expect("save golden profile");
    fs::read(dir.path().join("golden.toml")).expect("read saved golden TOML")
}

fn stem_of(input_path: &Path) -> String {
    let name = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .expect("utf-8 fixture filename");
    name.strip_suffix(".input.json")
        .expect("input fixture suffix")
        .to_string()
}

#[test]
fn profile_normalize_matches_expected_toml_byte_for_byte() {
    let update = std::env::var_os("UPDATE_PROFILE_NORMALIZE_GOLDEN").is_some();
    if update {
        assert!(
            std::env::var_os("CI").is_none(),
            "UPDATE_PROFILE_NORMALIZE_GOLDEN must not be set in CI: it would hide golden drift"
        );
    }

    let inputs = input_fixture_paths();
    assert!(
        inputs.len() >= 8,
        "expected at least 8 profile_normalize fixtures, found {}",
        inputs.len()
    );

    let dir = fixture_dir();
    for input_path in inputs {
        let stem = stem_of(&input_path);
        let expected_path = dir.join(format!("{stem}.expected.toml"));

        let input_json = fs::read_to_string(&input_path)
            .unwrap_or_else(|err| panic!("read {}: {err}", input_path.display()));
        let draft_profile: GameProfile = serde_json::from_str(&input_json)
            .unwrap_or_else(|err| panic!("parse {}: {err}", input_path.display()));
        let actual_bytes = save_profile_to_bytes(&normalize_profile(draft_profile));

        if update {
            fs::write(&expected_path, &actual_bytes)
                .unwrap_or_else(|err| panic!("write {}: {err}", expected_path.display()));
        }

        let expected_bytes = fs::read(&expected_path).unwrap_or_else(|err| {
            panic!(
                "read {}: {err}; run with UPDATE_PROFILE_NORMALIZE_GOLDEN=1 and review it",
                expected_path.display()
            )
        });
        if actual_bytes != expected_bytes {
            let actual_str = String::from_utf8_lossy(&actual_bytes);
            let expected_str = String::from_utf8_lossy(&expected_bytes);
            panic!(
                "{stem}: normalize_profile TOML differs from {stem}.expected.toml; review and \
                 rerun with UPDATE_PROFILE_NORMALIZE_GOLDEN=1\n\
                 --- expected ---\n{expected_str}\n\
                 --- actual ---\n{actual_str}"
            );
        }
    }
}
