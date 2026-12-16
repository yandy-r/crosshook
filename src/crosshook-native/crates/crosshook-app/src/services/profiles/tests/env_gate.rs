//! The custom env gate on every profile write path (YAN-1581): a write may
//! not add or change a reserved key or an unsafe entry (nothing is written,
//! no event), while entries a profile already stores are preserved.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crosshook_core::profile::{
    CommunityProfileManifest, CommunityProfileMetadata, GameProfile, LutrisImportEntry,
    LutrisImportOutcome,
};
use crosshook_core::protondb::AcceptSuggestionRequest;

use super::helpers::{home, steam_profile, Harness, Metadata};
use crate::services::profiles::EnvironmentSave;
use crate::AppErrorKind;

const NAME: &str = "Alpha";
const RESERVED: (&str, &str) = ("LD_PRELOAD", "/tmp/evil.so");
const UNSAFE: (&str, &str) = ("DXVK_HUD", "fps\0x");
const ENV_FIELD: AppErrorKind = AppErrorKind::Validation {
    field: "custom_env_vars",
};

fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn profile_with(harness: &Harness, pairs: &[(&str, &str)]) -> GameProfile {
    let mut profile = steam_profile(&home(harness));
    profile.launch.custom_env_vars = env(pairs);
    profile
}

fn disk(harness: &Harness) -> Vec<u8> {
    fs::read(harness.profiles.base_path.join(format!("{NAME}.toml"))).unwrap()
}

fn stored_env(harness: &Harness) -> BTreeMap<String, String> {
    harness.profiles.load(NAME).unwrap().launch.custom_env_vars
}

/// A profile written straight to disk, as one saved before the gate existed.
async fn legacy_profile(pairs: &[(&str, &str)]) -> Harness {
    let harness = Harness::new(Metadata::Enabled);
    harness
        .profiles
        .save(NAME, &profile_with(&harness, pairs))
        .unwrap();
    harness
}

#[tokio::test]
async fn save_rejects_a_new_reserved_key_or_unsafe_value() {
    for entry in [RESERVED, UNSAFE] {
        let mut harness = legacy_profile(&[("BASE", "1")]).await;
        let before = disk(&harness);

        let error = harness
            .writer
            .save(
                NAME.to_owned(),
                profile_with(&harness, &[("BASE", "1"), entry]),
            )
            .await
            .unwrap_err();

        assert_eq!(error.kind(), ENV_FIELD, "{entry:?}");
        assert_eq!(disk(&harness), before);
        assert_eq!(harness.next_event().await, None);
    }
}

#[tokio::test]
async fn save_of_a_new_profile_rejects_a_reserved_key() {
    let mut harness = Harness::new(Metadata::Enabled);

    let error = harness
        .writer
        .create(NAME.to_owned(), profile_with(&harness, &[RESERVED]))
        .await
        .unwrap_err();

    assert_eq!(error.kind(), ENV_FIELD);
    assert!(!harness.profiles.profile_exists(NAME));
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn save_preserves_stored_problem_entries() {
    let harness = legacy_profile(&[RESERVED, UNSAFE]).await;
    let mut edited = profile_with(&harness, &[RESERVED, UNSAFE, ("NEW", "1")]);
    edited.game.name = "Renamed Game".to_owned();

    harness.writer.save(NAME.to_owned(), edited).await.unwrap();

    assert_eq!(stored_env(&harness), env(&[RESERVED, UNSAFE, ("NEW", "1")]));
    assert_eq!(
        harness.profiles.load(NAME).unwrap().game.name,
        "Renamed Game"
    );
}

#[tokio::test]
async fn save_rejects_changing_a_stored_reserved_value() {
    let harness = legacy_profile(&[RESERVED]).await;

    let error = harness
        .writer
        .save(
            NAME.to_owned(),
            profile_with(&harness, &[("LD_PRELOAD", "/tmp/other.so")]),
        )
        .await
        .unwrap_err();

    assert_eq!(error.kind(), ENV_FIELD);
    assert_eq!(stored_env(&harness), env(&[RESERVED]));
}

#[tokio::test]
async fn environment_save_rejects_a_new_reserved_key_or_unsafe_value() {
    for entry in [RESERVED, UNSAFE] {
        let mut harness = legacy_profile(&[("BASE", "1")]).await;
        let before = disk(&harness);

        let error = harness
            .writer
            .save_environment(NAME.to_owned(), env(&[("BASE", "1"), entry]), None)
            .await
            .unwrap_err();

        assert_eq!(error.kind(), ENV_FIELD, "{entry:?}");
        assert_eq!(disk(&harness), before);
        assert_eq!(harness.next_event().await, None);
    }
}

#[tokio::test]
async fn environment_save_preserves_stored_problem_entries() {
    let harness = legacy_profile(&[RESERVED, UNSAFE]).await;

    let saved = harness
        .writer
        .save_environment(
            NAME.to_owned(),
            env(&[RESERVED, UNSAFE, ("NEW", "1")]),
            Some(env(&[RESERVED, UNSAFE])),
        )
        .await
        .unwrap();

    assert_eq!(
        saved,
        EnvironmentSave::Saved {
            custom_env_vars: env(&[RESERVED, UNSAFE, ("NEW", "1")]),
        }
    );
}

#[tokio::test]
async fn rollback_restores_a_revision_with_problem_entries() {
    let mut harness = legacy_profile(&[RESERVED, UNSAFE]).await;
    // A preserved save records the revision holding the problem entries.
    let first = harness
        .writer
        .save(NAME.to_owned(), profile_with(&harness, &[RESERVED, UNSAFE]))
        .await
        .unwrap()
        .new_revision_id
        .expect("revision recorded");
    harness
        .writer
        .save_environment(NAME.to_owned(), env(&[("BASE", "1")]), None)
        .await
        .unwrap();
    while harness.next_event().await.is_some() {}

    let rolled_back = harness
        .writer
        .config_rollback(NAME.to_owned(), first)
        .await
        .unwrap();

    assert_eq!(
        rolled_back.output.profile.launch.custom_env_vars,
        env(&[RESERVED, UNSAFE])
    );
    assert_eq!(stored_env(&harness), env(&[RESERVED, UNSAFE]));
}

#[tokio::test]
async fn suggestion_accept_keeps_stored_problem_entries() {
    let harness = legacy_profile(&[RESERVED]).await;

    harness
        .writer
        .accept_protondb_suggestion(AcceptSuggestionRequest::EnvVar {
            profile_name: NAME.to_owned(),
            env_key: "DXVK_ASYNC".to_owned(),
            env_value: "1".to_owned(),
        })
        .await
        .unwrap();

    assert_eq!(stored_env(&harness), env(&[RESERVED, ("DXVK_ASYNC", "1")]));
}

#[tokio::test]
async fn suggestion_accept_rejects_a_reserved_key_or_unsafe_value() {
    for (key, value) in [RESERVED, UNSAFE] {
        let mut harness = legacy_profile(&[]).await;
        let before = disk(&harness);

        harness
            .writer
            .accept_protondb_suggestion(AcceptSuggestionRequest::EnvVar {
                profile_name: NAME.to_owned(),
                env_key: key.to_owned(),
                env_value: value.to_owned(),
            })
            .await
            .unwrap_err();

        assert_eq!(disk(&harness), before, "{key}");
        assert_eq!(harness.next_event().await, None);
    }
}

fn community_manifest(harness: &Harness, entry: (&str, &str)) -> (PathBuf, String) {
    let metadata = CommunityProfileMetadata {
        game_name: "Community Game".to_owned(),
        ..CommunityProfileMetadata::default()
    };
    let manifest = CommunityProfileManifest::new(metadata, profile_with(harness, &[entry]));
    let mut value = serde_json::to_value(&manifest).unwrap();
    value["schema_version"] = manifest.schema_version.into();
    let path = harness.root.path().join("tap").join("community.json");
    (path, serde_json::to_string(&value).unwrap())
}

#[tokio::test]
async fn community_import_rejects_a_reserved_key_or_unsafe_value() {
    for entry in [RESERVED, UNSAFE] {
        let mut harness = Harness::new(Metadata::Enabled);
        let (path, contents) = community_manifest(&harness, entry);

        let error = harness
            .writer
            .import_community(path, contents)
            .await
            .unwrap_err();

        assert_eq!(
            error.kind(),
            AppErrorKind::Validation {
                field: "community_profile"
            },
            "{entry:?}"
        );
        assert!(harness.profiles.list().unwrap().is_empty());
        assert_eq!(harness.next_event().await, None);
    }
}

#[tokio::test]
async fn lutris_import_fails_entries_with_a_reserved_key_or_unsafe_value() {
    let mut harness = Harness::new(Metadata::Enabled);
    let entries = [RESERVED, UNSAFE]
        .into_iter()
        .enumerate()
        .map(|(index, entry)| LutrisImportEntry {
            source_path: PathBuf::from(format!("/lutris/game-{index}.yml")),
            suggested_name: format!("game-{index}"),
            game_name: format!("game-{index}"),
            runner: "wine".to_owned(),
            mapped: profile_with(&harness, &[entry]),
            warnings: Vec::new(),
            importable: true,
        })
        .collect();

    let result = harness
        .writer
        .import_lutris_with_progress(entries, |_| {})
        .await
        .unwrap()
        .into_output();

    assert!(result
        .results
        .iter()
        .all(|entry| entry.outcome == LutrisImportOutcome::Failed));
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}
