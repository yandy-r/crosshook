//! Community import runs the profile env gate (YAN-1581): an imported
//! profile is new, so a reserved key or an unsafe value rejects the import
//! before anything is written.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;

use super::{import_community_profile, CommunityExchangeError};
use crate::profile::{
    CommunityProfileManifest, CommunityProfileMetadata, GameProfile, ProfileStore,
};

/// Writes a manifest whose profile carries the single env entry `key=value`.
fn write_manifest(dir: &Path, key: &str, value: &str) -> PathBuf {
    let metadata = CommunityProfileMetadata {
        game_name: "Env Game".to_string(),
        ..CommunityProfileMetadata::default()
    };
    let mut profile = GameProfile::default();
    profile
        .launch
        .custom_env_vars
        .insert(key.to_string(), value.to_string());
    let manifest = CommunityProfileManifest::new(metadata, profile);
    let mut json = serde_json::to_value(&manifest).unwrap();
    json["schema_version"] = manifest.schema_version.into();
    let path = dir.join("tap").join("community.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, serde_json::to_string(&json).unwrap()).unwrap();
    path
}

fn assert_rejected(key: &str, value: &str, expected_fragment: &str) {
    let temp = tempdir().unwrap();
    let manifest = write_manifest(temp.path(), key, value);
    let import_dir = temp.path().join("imported");

    let error = import_community_profile(&manifest, &import_dir).unwrap_err();

    match error {
        CommunityExchangeError::InvalidManifest { message } => {
            assert!(message.contains(expected_fragment), "{message}");
        }
        other => panic!("expected InvalidManifest, got {other:?}"),
    }
    assert!(
        !import_dir.join("env-game.toml").exists(),
        "nothing is written"
    );
}

#[test]
fn community_import_rejects_a_reserved_env_key() {
    assert_rejected("LD_PRELOAD", "/tmp/evil.so", "'LD_PRELOAD' is reserved");
}

#[test]
fn community_import_rejects_an_unsafe_env_value() {
    assert_rejected("DXVK_HUD", "fps\0x", "cannot contain NUL");
}

#[test]
fn community_import_keeps_valid_env_entries() {
    let temp = tempdir().unwrap();
    let manifest = write_manifest(temp.path(), "DXVK_HUD", "fps");

    let imported = import_community_profile(&manifest, &temp.path().join("imported")).unwrap();

    assert_eq!(
        imported.profile.launch.custom_env_vars.get("DXVK_HUD"),
        Some(&"fps".to_string())
    );
}

#[test]
fn community_export_leaves_out_entries_the_import_would_reject() {
    let temp = tempdir().unwrap();
    let mut profile = GameProfile::default();
    profile.game.name = "Env Game".to_string();
    profile.launch.custom_env_vars = [
        ("LD_PRELOAD", "/tmp/x.so"),
        ("BAD", "a\0b"),
        ("DXVK_HUD", "fps"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    // Stored before the write gate existed: written straight to the store.
    let profiles_dir = temp.path().join("profiles");
    ProfileStore::with_base_path(profiles_dir.clone())
        .save("env-game", &profile)
        .unwrap();
    let path = temp.path().join("tap").join("community.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        super::community_profile_json(&profiles_dir, "env-game").unwrap(),
    )
    .unwrap();

    let imported = import_community_profile(&path, &temp.path().join("imported")).unwrap();

    assert_eq!(
        imported.profile.launch.custom_env_vars,
        [("DXVK_HUD".to_string(), "fps".to_string())].into()
    );
}
