use tempfile::tempdir;

use crate::profile::toml_store::{ProfileStore, ProfileStoreError};

const LEGACY_GAME_ONLY: &str = "GamePath=Z:\\games\\elden-ring\\eldenring.exe\n";

#[test]
fn import_legacy_content_refuses_to_overwrite_an_existing_profile() {
    let temp_dir = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    std::fs::create_dir_all(&store.base_path).unwrap();
    let existing_path = store.base_path.join("elden-ring.toml");
    let existing = "# user edits\n[game]\nname = \"Edited\"\n";
    std::fs::write(&existing_path, existing).unwrap();

    let error = store
        .import_legacy_content("elden-ring", LEGACY_GAME_ONLY)
        .unwrap_err();

    assert!(
        matches!(&error, ProfileStoreError::AlreadyExists(name) if name == "elden-ring"),
        "{error:?}"
    );
    assert_eq!(std::fs::read_to_string(&existing_path).unwrap(), existing);
}

#[cfg(unix)]
#[test]
fn import_legacy_content_treats_a_dangling_symlink_as_an_existing_profile() {
    let temp_dir = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    std::fs::create_dir_all(&store.base_path).unwrap();
    let target = temp_dir.path().join("missing-target.toml");
    std::os::unix::fs::symlink(&target, store.base_path.join("elden-ring.toml")).unwrap();

    let error = store
        .import_legacy_content("elden-ring", LEGACY_GAME_ONLY)
        .unwrap_err();

    assert!(
        matches!(&error, ProfileStoreError::AlreadyExists(name) if name == "elden-ring"),
        "{error:?}"
    );
    assert!(
        !target.exists(),
        "import must not write through the symlink"
    );
}

#[test]
fn import_legacy_content_converts_windows_paths_and_saves_toml() {
    let temp_dir = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));

    let imported = store
        .import_legacy_content(
            "elden-ring",
            "GamePath=Z:\\games\\elden-ring\\eldenring.exe\nTrainerPath=Z:/trainers/elden-ring.exe\nDll1Path=\nDll2Path=\nLaunchInject1=True\nLaunchInject2=false\nLaunchMethod=proton_run\nUseSteamMode=True\nSteamAppId=1245620\nSteamCompatDataPath=Z:\\steam\\compatdata\\1245620\nSteamProtonPath=Z:/steam/proton/proton\nSteamLauncherIconPath=Z:\\icons\\elden-ring.png\n",
        )
        .unwrap();
    assert_eq!(
        imported.game.executable_path,
        "/games/elden-ring/eldenring.exe"
    );
    assert_eq!(imported.trainer.path, "/trainers/elden-ring.exe");
    assert_eq!(imported.steam.compatdata_path, "/steam/compatdata/1245620");
    assert_eq!(imported.steam.launcher.icon_path, "/icons/elden-ring.png");
    assert_eq!(imported.launch.method, "steam_applaunch");
    assert!(store.base_path.join("elden-ring.toml").exists());
}

#[test]
fn import_legacy_content_never_overwrites_and_rejects_invalid_names() {
    let content = "GamePath=Z:\\games\\elden-ring\\eldenring.exe\nTrainerPath=Z:/trainers/t.exe\nLaunchMethod=proton_run\nSteamAppId=1245620\n";
    let temp_dir = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));

    store.import_legacy_content("elden-ring", content).unwrap();
    let saved = std::fs::read(store.base_path.join("elden-ring.toml")).unwrap();

    let error = store
        .import_legacy_content("elden-ring", "GamePath=/other.exe\n")
        .unwrap_err();
    assert!(
        matches!(error, ProfileStoreError::AlreadyExists(_)),
        "{error:?}"
    );
    assert_eq!(
        std::fs::read(store.base_path.join("elden-ring.toml")).unwrap(),
        saved
    );
    assert!(matches!(
        store.import_legacy_content("../escape", content),
        Err(ProfileStoreError::InvalidName(_))
    ));
}

#[test]
fn import_legacy_content_does_not_replace_a_profile_created_before_publication() {
    let temp_dir = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    let racing = "# created by another process\n[game]\nname = \"Racing\"\n";
    crate::profile::toml_store::publish_hook::before_next_publish(move |path| {
        std::fs::write(path, racing).unwrap();
    });

    let error = store
        .import_legacy_content("elden-ring", LEGACY_GAME_ONLY)
        .unwrap_err();

    assert!(
        matches!(&error, ProfileStoreError::AlreadyExists(name) if name == "elden-ring"),
        "{error:?}"
    );
    assert_eq!(
        std::fs::read_to_string(store.base_path.join("elden-ring.toml")).unwrap(),
        racing
    );
}

#[cfg(unix)]
#[test]
fn save_new_reports_a_symlink_created_before_publication_as_existing() {
    let temp_dir = tempdir().unwrap();
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    let target = temp_dir.path().join("missing-target.toml");
    let link_target = target.clone();
    crate::profile::toml_store::publish_hook::before_next_publish(move |path| {
        std::os::unix::fs::symlink(&link_target, path).unwrap();
    });

    let error = store
        .save_new("elden-ring", &crate::profile::GameProfile::default())
        .unwrap_err();

    assert!(
        matches!(&error, ProfileStoreError::AlreadyExists(name) if name == "elden-ring"),
        "{error:?}"
    );
    assert!(
        !target.exists(),
        "save_new must not write through the symlink"
    );
}
