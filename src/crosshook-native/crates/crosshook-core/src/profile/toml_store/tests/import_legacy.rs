use tempfile::tempdir;

use crate::profile::toml_store::{ProfileStore, ProfileStoreError};

#[test]
fn import_legacy_refuses_to_overwrite_an_existing_profile() {
    let temp_dir = tempdir().unwrap();
    let legacy_path = temp_dir.path().join("elden-ring.profile");
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    std::fs::write(
        &legacy_path,
        "GamePath=Z:\\games\\elden-ring\\eldenring.exe\n",
    )
    .unwrap();
    std::fs::create_dir_all(&store.base_path).unwrap();
    let existing_path = store.base_path.join("elden-ring.toml");
    let existing = "# user edits\n[game]\nname = \"Edited\"\n";
    std::fs::write(&existing_path, existing).unwrap();

    let error = store.import_legacy(&legacy_path).unwrap_err();

    assert!(
        matches!(&error, ProfileStoreError::AlreadyExists(name) if name == "elden-ring"),
        "{error:?}"
    );
    assert_eq!(std::fs::read_to_string(&existing_path).unwrap(), existing);
}

#[cfg(unix)]
#[test]
fn import_legacy_treats_a_dangling_symlink_as_an_existing_profile() {
    let temp_dir = tempdir().unwrap();
    let legacy_path = temp_dir.path().join("elden-ring.profile");
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));
    std::fs::write(
        &legacy_path,
        "GamePath=Z:\\games\\elden-ring\\eldenring.exe\n",
    )
    .unwrap();
    std::fs::create_dir_all(&store.base_path).unwrap();
    let target = temp_dir.path().join("missing-target.toml");
    std::os::unix::fs::symlink(&target, store.base_path.join("elden-ring.toml")).unwrap();

    let error = store.import_legacy(&legacy_path).unwrap_err();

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
fn import_legacy_converts_windows_paths_and_saves_toml() {
    let temp_dir = tempdir().unwrap();
    let legacy_path = temp_dir.path().join("elden-ring.profile");
    let store = ProfileStore::with_base_path(temp_dir.path().join("profiles"));

    std::fs::write(
        &legacy_path,
        "GamePath=Z:\\games\\elden-ring\\eldenring.exe\nTrainerPath=Z:/trainers/elden-ring.exe\nDll1Path=\nDll2Path=\nLaunchInject1=True\nLaunchInject2=false\nLaunchMethod=proton_run\nUseSteamMode=True\nSteamAppId=1245620\nSteamCompatDataPath=Z:\\steam\\compatdata\\1245620\nSteamProtonPath=Z:/steam/proton/proton\nSteamLauncherIconPath=Z:\\icons\\elden-ring.png\n",
    )
    .unwrap();

    let imported = store.import_legacy(&legacy_path).unwrap();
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
fn import_legacy_content_matches_the_path_import_and_never_overwrites() {
    let content = "GamePath=Z:\\games\\elden-ring\\eldenring.exe\nTrainerPath=Z:/trainers/t.exe\nLaunchMethod=proton_run\nSteamAppId=1245620\n";
    let temp_dir = tempdir().unwrap();
    let legacy_path = temp_dir.path().join("elden-ring.profile");
    std::fs::write(&legacy_path, content).unwrap();
    let by_path = ProfileStore::with_base_path(temp_dir.path().join("a"));
    let by_content = ProfileStore::with_base_path(temp_dir.path().join("b"));

    let from_path = by_path.import_legacy(&legacy_path).unwrap();
    let from_content = by_content
        .import_legacy_content("elden-ring", content)
        .unwrap();

    assert_eq!(from_path, from_content);
    assert_eq!(
        std::fs::read(by_path.base_path.join("elden-ring.toml")).unwrap(),
        std::fs::read(by_content.base_path.join("elden-ring.toml")).unwrap()
    );
    let error = by_content
        .import_legacy_content("elden-ring", "GamePath=/other.exe\n")
        .unwrap_err();
    assert!(
        matches!(error, ProfileStoreError::AlreadyExists(_)),
        "{error:?}"
    );
    assert!(matches!(
        by_content.import_legacy_content("../escape", content),
        Err(ProfileStoreError::InvalidName(_))
    ));
}
