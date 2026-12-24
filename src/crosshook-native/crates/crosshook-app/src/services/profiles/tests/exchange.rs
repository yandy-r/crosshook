//! Legacy import, TOML file export and known-good marking (YAN-861): the
//! import refuses symlinks, other file types, oversized files and name
//! conflicts before any write; the export is byte-identical to
//! `profile_export_toml`; known-good tags the newest revision and is
//! unavailable without metadata, with the same text as `mark_known_good`.

use std::fs;
use std::path::PathBuf;

use super::helpers::{revision_sources, steam_profile, sync_row, Harness, Metadata};
use crate::services::profiles::exchange::fingerprint;
use crate::services::profiles::MAX_LEGACY_PROFILE_BYTES;
use crate::{AppErrorKind, AppEvent, ProfileChangeReason};

const LEGACY: &str = "GamePath=Z:\\games\\elden-ring\\eldenring.exe\nTrainerPath=Z:/trainers/t.exe\nLaunchMethod=proton_run\nSteamAppId=1245620\n";

fn legacy_file(harness: &Harness, file_name: &str, content: &str) -> PathBuf {
    let dir = harness.root.path().join("legacy");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file_name);
    fs::write(&path, content).unwrap();
    path
}

fn validation(kind: AppErrorKind) -> bool {
    matches!(kind, AppErrorKind::Validation { field: "path" })
}

#[tokio::test]
async fn legacy_import_matches_the_core_import_and_records_an_import_revision() {
    let mut harness = Harness::new(Metadata::Enabled);
    let path = legacy_file(&harness, "elden-ring.profile", LEGACY);

    let preview = harness.writer.preview_legacy(path.clone()).await.unwrap();
    assert_eq!(preview.name, "elden-ring");
    assert!(!preview.name_taken);
    assert_eq!(harness.next_event().await, None, "a preview writes nothing");
    assert!(!harness.profiles.profile_exists("elden-ring"));

    let commit = harness
        .writer
        .import_legacy(path.clone(), preview.fingerprint)
        .await
        .unwrap();
    let imported = commit.into_output();
    assert_eq!(imported.name, "elden-ring");
    assert_eq!(imported.profile, preview.profile);
    assert_eq!(
        harness.next_event().await,
        Some(AppEvent::ProfilesChanged {
            reason: ProfileChangeReason::Imported,
            names: vec!["elden-ring".to_owned()],
            origin: None,
        })
    );
    assert_eq!(
        revision_sources(&harness.metadata, "elden-ring"),
        ["import"]
    );
    // YAN-3553: its own sync source, not the community import one.
    assert_eq!(
        sync_row(&harness.metadata, "elden-ring").0,
        "exchange_import"
    );

    // Same bytes on disk as the core conversion of the same file.
    let oracle =
        crosshook_core::profile::ProfileStore::with_base_path(harness.root.path().join("oracle"));
    oracle
        .import_legacy_content("elden-ring", &fs::read_to_string(&path).unwrap())
        .unwrap();
    assert_eq!(
        fs::read(harness.profiles.base_path.join("elden-ring.toml")).unwrap(),
        fs::read(oracle.base_path.join("elden-ring.toml")).unwrap()
    );
}

#[tokio::test]
async fn legacy_import_never_replaces_a_profile_of_the_same_name() {
    let mut harness = Harness::new(Metadata::Enabled);
    harness
        .writer
        .save("elden-ring".into(), steam_profile("/home/deck"))
        .await
        .unwrap();
    harness.next_event().await;
    let before = fs::read(harness.profiles.base_path.join("elden-ring.toml")).unwrap();
    let path = legacy_file(&harness, "elden-ring.profile", LEGACY);

    let preview = harness.writer.preview_legacy(path.clone()).await.unwrap();
    assert!(preview.name_taken);
    let error = harness
        .writer
        .import_legacy(path, preview.fingerprint)
        .await
        .unwrap_err();

    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert_eq!(
        fs::read(harness.profiles.base_path.join("elden-ring.toml")).unwrap(),
        before
    );
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn legacy_import_rejects_unsafe_files_before_any_write() {
    let mut harness = Harness::new(Metadata::Enabled);
    let real = legacy_file(&harness, "real.profile", LEGACY);
    let dir = harness.root.path().join("legacy");
    let link = dir.join("link.profile");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let json = legacy_file(&harness, "game.json", "{}");
    let big = legacy_file(
        &harness,
        "big.profile",
        &"x".repeat(usize::try_from(MAX_LEGACY_PROFILE_BYTES).unwrap() + 1),
    );
    let folder = dir.join("folder.profile");
    fs::create_dir(&folder).unwrap();
    let binary = dir.join("binary.profile");
    fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
    let bad_name = legacy_file(&harness, "a:b.profile", LEGACY);
    let fifo = dir.join("fifo.profile");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();

    for path in [
        link,
        json,
        big,
        folder,
        binary,
        bad_name,
        fifo,
        PathBuf::from("rel.profile"),
    ] {
        let shown = path.display().to_string();
        let error = harness
            .writer
            .import_legacy(path.clone(), 0)
            .await
            .unwrap_err();
        assert!(validation(error.kind()), "{shown}: {error:?}");
        assert!(
            !error.message().contains(&shown) && !error.message().contains('/'),
            "{shown}: error leaks a path: {}",
            error.message()
        );
        assert!(harness.writer.preview_legacy(path).await.is_err());
    }
    let missing = harness
        .writer
        .import_legacy(dir.join("gone.profile"), 0)
        .await;
    assert_eq!(missing.unwrap_err().kind(), AppErrorKind::NotFound);
    assert_eq!(harness.next_event().await, None);
    assert!(harness.profiles.list().unwrap().is_empty());
}

#[tokio::test]
async fn legacy_import_rejects_a_malformed_steam_app_id_before_any_write() {
    let mut harness = Harness::new(Metadata::Enabled);

    for (app_id, leaked) in [("../../1245620", "1245620"), ("1234567890123", "123456")] {
        let content = format!("GamePath=/games/game.exe\nSteamAppId={app_id}\n");
        let path = legacy_file(&harness, "game.profile", &content);

        let previewed = harness.writer.preview_legacy(path.clone()).await;
        let imported = harness
            .writer
            .import_legacy(path, fingerprint(&content))
            .await;

        for error in [previewed.unwrap_err(), imported.unwrap_err()] {
            assert_eq!(
                error.kind(),
                AppErrorKind::Validation {
                    field: "steam.app_id"
                },
                "{app_id}: {error:?}"
            );
            assert!(!error.message().contains(leaked), "{error:?}");
        }
        assert!(harness.profiles.list().unwrap().is_empty(), "{app_id}");
        assert_eq!(harness.next_event().await, None, "{app_id}");
    }
}

#[tokio::test]
async fn legacy_import_accepts_a_missing_or_padded_steam_app_id() {
    let harness = Harness::new(Metadata::Enabled);

    for (name, line, expected) in [
        ("none", "", ""),
        ("empty", "SteamAppId=\n", ""),
        ("padded", "SteamAppId= 1245620 \n", "1245620"),
    ] {
        let content = format!("GamePath=/games/game.exe\n{line}");
        let path = legacy_file(&harness, &format!("{name}.profile"), &content);
        let preview = harness.writer.preview_legacy(path.clone()).await.unwrap();
        harness
            .writer
            .import_legacy(path, preview.fingerprint)
            .await
            .unwrap();
        assert_eq!(
            harness.profiles.load(name).unwrap().steam.app_id,
            expected,
            "{name}"
        );
    }
}

#[tokio::test]
async fn toml_export_is_byte_identical_to_the_classic_preview() {
    let mut harness = Harness::new(Metadata::Enabled);
    harness
        .writer
        .save("Export Game".into(), steam_profile("/home/deck"))
        .await
        .unwrap();
    harness.next_event().await;
    let output = harness.root.path().join("out/export-game.toml");
    fs::create_dir_all(output.parent().unwrap()).unwrap();

    let written = harness
        .writer
        .export_toml_file(" Export Game ".into(), output.clone(), false)
        .await
        .unwrap();

    assert_eq!(written, output);
    let saved = harness.profiles.load("Export Game").unwrap();
    let classic = harness
        .writer
        .export_toml("Export Game".into(), saved, false)
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), classic);
    assert_eq!(
        harness.next_event().await,
        None,
        "an export publishes nothing"
    );
}

#[tokio::test]
async fn toml_export_refuses_the_profiles_folder_and_other_file_types() {
    let harness = Harness::new(Metadata::Enabled);
    harness
        .writer
        .save("game".into(), steam_profile("/home/deck"))
        .await
        .unwrap();
    let profiles = harness.profiles.base_path.clone();
    let alias = harness.root.path().join("alias");
    std::os::unix::fs::symlink(&profiles, &alias).unwrap();

    for output in [
        profiles.join("planted.toml"),
        alias.join("planted.toml"),
        harness.root.path().join("game.json"),
        PathBuf::from("relative.toml"),
    ] {
        let error = harness
            .writer
            .export_toml_file("game".into(), output.clone(), false)
            .await
            .unwrap_err();
        assert!(validation(error.kind()), "{}: {error:?}", output.display());
    }
    assert_eq!(harness.profiles.list().unwrap(), ["game"]);
    let missing_folder = harness.root.path().join("nope/game.toml");
    let error = harness
        .writer
        .export_toml_file("game".into(), missing_folder, false)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::NotFound);
}

#[tokio::test]
async fn known_good_tags_the_newest_revision_without_publishing() {
    let mut harness = Harness::new(Metadata::Enabled);
    let mut profile = steam_profile("/home/deck");
    harness
        .writer
        .save("game".into(), profile.clone())
        .await
        .unwrap();
    profile.game.name = "Renamed Game".into();
    harness.writer.save("game".into(), profile).await.unwrap();
    while harness.next_event().await.is_some() {}

    let id = harness
        .writer
        .mark_latest_known_good("game".into())
        .await
        .unwrap();

    let history = harness
        .writer
        .config_history("game".into(), None)
        .await
        .unwrap();
    assert_eq!(history[0].id, id);
    assert!(history[0].is_last_known_working);
    assert!(!history[1].is_last_known_working);
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn known_good_is_unavailable_without_metadata_with_classic_text() {
    let harness = Harness::new(Metadata::Disabled);
    let error = harness
        .writer
        .mark_latest_known_good("game".into())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Unavailable);
    let classic = harness
        .writer
        .mark_known_good("game".into(), 1)
        .await
        .unwrap_err();
    assert_eq!(error.message(), classic.message());

    let fresh = Harness::new(Metadata::Enabled);
    let error = fresh
        .writer
        .mark_latest_known_good("never-saved".into())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::NotFound);
}

#[tokio::test]
async fn legacy_import_refuses_a_file_that_changed_after_the_review() {
    let mut harness = Harness::new(Metadata::Enabled);
    let path = legacy_file(&harness, "swapped.profile", LEGACY);
    let preview = harness.writer.preview_legacy(path.clone()).await.unwrap();
    fs::write(&path, "GamePath=/somewhere/else.exe\n").unwrap();

    let error = harness
        .writer
        .import_legacy(path, preview.fingerprint)
        .await
        .unwrap_err();

    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert!(!harness.profiles.profile_exists("swapped"));
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn toml_export_never_replaces_settings_or_other_store_files() {
    let harness = Harness::new(Metadata::Enabled);
    harness
        .writer
        .save("game".into(), steam_profile("/home/deck"))
        .await
        .unwrap();
    let settings = harness.settings.settings_path();
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "offline_mode = true\n").unwrap();

    let error = harness
        .writer
        .export_toml_file("game".into(), settings.clone(), false)
        .await
        .unwrap_err();

    assert!(validation(error.kind()), "{error:?}");
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        "offline_mode = true\n"
    );
}

#[tokio::test]
async fn known_good_refuses_invalid_names_and_deleted_profiles() {
    let harness = Harness::new(Metadata::Enabled);
    let error = harness
        .writer
        .mark_latest_known_good("../x".into())
        .await
        .unwrap_err();
    assert!(
        matches!(error.kind(), AppErrorKind::Validation { .. }),
        "{error:?}"
    );

    harness
        .writer
        .save("gone".into(), steam_profile("/home/deck"))
        .await
        .unwrap();
    harness.writer.delete("gone".into()).await.unwrap();
    let error = harness
        .writer
        .mark_latest_known_good("gone".into())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::NotFound);
}
