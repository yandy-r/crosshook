//! Classic's Environment autosave (`ProfileWriter::save_environment`): it
//! replaces only the Environment record of the file under the writer lock,
//! keeps concurrent edits to other fields, and declines a stale record.

use std::collections::BTreeMap;

use super::helpers::{steam_profile, Harness, Metadata};
use crate::services::profiles::{CommandArgumentsPayload, EnvironmentSave};
use crate::{AppErrorKind, AppEvent, ProfileChangeReason};

const NAME: &str = "Alpha";

fn record(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

async fn seeded(metadata: Metadata) -> Harness {
    let mut harness = Harness::new(metadata);
    let home = harness.root.path().to_string_lossy().into_owned();
    let mut profile = steam_profile(&home);
    profile.launch.custom_env_vars = record(&[("BASE", "1")]);
    harness.writer.save(NAME.to_owned(), profile).await.unwrap();
    while harness.next_event().await.is_some() {}
    harness
}

fn custom_args(args: &[&str]) -> CommandArgumentsPayload {
    CommandArgumentsPayload {
        enabled_argument_ids: Vec::new(),
        custom_args: args.iter().map(ToString::to_string).collect(),
    }
}

#[tokio::test]
async fn an_environment_save_keeps_a_concurrent_edit_to_another_section() {
    let mut harness = seeded(Metadata::Enabled).await;
    // Another writer changes a different section after Classic loaded the profile.
    harness
        .writer
        .save_command_arguments(NAME.to_owned(), custom_args(&["--other"]), None)
        .await
        .unwrap();
    while harness.next_event().await.is_some() {}

    let saved = harness
        .writer
        .save_environment(
            format!("  {NAME} "),
            record(&[("BASE", "1"), ("FOO", "2")]),
            Some(record(&[("BASE", "1")])),
        )
        .await
        .unwrap();

    assert_eq!(
        saved,
        EnvironmentSave::Saved {
            custom_env_vars: record(&[("BASE", "1"), ("FOO", "2")]),
        }
    );
    let stored = harness.profiles.load(NAME).unwrap();
    assert_eq!(stored.launch.command_arguments.custom_args, ["--other"]);
    assert_eq!(
        stored.launch.custom_env_vars,
        record(&[("BASE", "1"), ("FOO", "2")])
    );
    // An untagged full save, like `profile_save`.
    assert_eq!(
        harness.next_event().await,
        Some(AppEvent::ProfilesChanged {
            reason: ProfileChangeReason::Saved,
            names: vec![NAME.to_owned()],
            origin: None,
        })
    );
    let profile_id = harness.metadata.lookup_profile_id(NAME).unwrap().unwrap();
    let sources: Vec<String> = harness
        .metadata
        .list_config_revisions(&profile_id, None)
        .unwrap()
        .into_iter()
        .map(|row| row.source)
        .collect();
    assert_eq!(sources.first().map(String::as_str), Some("manual_save"));
}

#[tokio::test]
async fn a_concurrently_changed_environment_record_is_a_conflict() {
    let mut harness = seeded(Metadata::Disabled).await;
    let mut other = harness.profiles.load(NAME).unwrap();
    other.launch.custom_env_vars = record(&[("BASE", "elsewhere")]);
    harness.writer.save(NAME.to_owned(), other).await.unwrap();
    while harness.next_event().await.is_some() {}
    let before =
        std::fs::read_to_string(harness.profiles.base_path.join(format!("{NAME}.toml"))).unwrap();

    let saved = harness
        .writer
        .save_environment(
            NAME.to_owned(),
            record(&[("BASE", "mine")]),
            Some(record(&[("BASE", "1")])),
        )
        .await
        .unwrap();

    assert_eq!(
        saved,
        EnvironmentSave::Conflict {
            custom_env_vars: record(&[("BASE", "elsewhere")]),
        }
    );
    let after =
        std::fs::read_to_string(harness.profiles.base_path.join(format!("{NAME}.toml"))).unwrap();
    assert_eq!(before, after, "a declined save writes nothing");
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn competing_section_and_environment_saves_both_survive() {
    let harness = seeded(Metadata::Disabled).await;
    let section = harness.writer.clone();
    let environment = harness.writer.clone();
    let (section, environment) = tokio::join!(
        tokio::spawn(async move {
            section
                .save_command_arguments(NAME.to_owned(), custom_args(&["--race"]), None)
                .await
        }),
        tokio::spawn(async move {
            environment
                .save_environment(
                    NAME.to_owned(),
                    record(&[("BASE", "1"), ("RACE", "1")]),
                    Some(record(&[("BASE", "1")])),
                )
                .await
        }),
    );
    section.unwrap().unwrap();
    assert!(matches!(
        environment.unwrap().unwrap(),
        EnvironmentSave::Saved { .. }
    ));

    let stored = harness.profiles.load(NAME).unwrap();
    assert_eq!(stored.launch.command_arguments.custom_args, ["--race"]);
    assert_eq!(
        stored.launch.custom_env_vars,
        record(&[("BASE", "1"), ("RACE", "1")])
    );
}

#[tokio::test]
async fn an_environment_save_never_recreates_a_missing_profile() {
    let harness = Harness::new(Metadata::Disabled);
    let error = harness
        .writer
        .save_environment(NAME.to_owned(), record(&[("FOO", "1")]), None)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::NotFound);
    assert!(harness.profiles.load(NAME).is_err());
}
