//! The field enums: backend ids and the Classic Browse choosers.

use super::*;

#[test]
fn every_field_id_round_trips() {
    for field in InstallField::ALL {
        assert_eq!(InstallField::from_id(field.id()), Some(field));
        assert!(!field.label().is_empty());
    }
    for field in UpdateField::ALL {
        assert_eq!(UpdateField::from_id(field.id()), Some(field));
        assert!(!field.label().is_empty());
    }
    assert_eq!(InstallField::from_id("updater_path"), None);
    assert_eq!(UpdateField::from_id("installer_path"), None);
    assert_eq!(InstallField::ALL.len(), 14);
    assert_eq!(UpdateField::ALL.len(), 5);
    // The ids are the backend request keys.
    assert_eq!(InstallField::ALL[0].id(), "profile_name");
    assert_eq!(
        InstallField::InstalledGameExecutablePath.id(),
        "installed_game_executable_path"
    );
    assert_eq!(
        UpdateField::SteamClientInstallPath.id(),
        "steam_client_install_path"
    );
}

#[test]
fn path_fields_have_the_classic_pickers() {
    for field in InstallField::PICKABLE {
        let picker = field.picker().expect("pickable field has a picker");
        assert!(!picker.title.is_empty());
    }
    for field in InstallField::ALL {
        let pickable =
            InstallField::PICKABLE.contains(&field) || field == InstallField::WorkingDirectory;
        assert_eq!(field.picker().is_some(), pickable, "{field:?}");
    }
    for field in UpdateField::PICKABLE {
        assert!(field.picker().is_some(), "{field:?}");
    }
    assert!(UpdateField::ProfileName.picker().is_none());
    assert!(UpdateField::SteamClientInstallPath.picker().is_none());
    assert_eq!(
        InstallField::InstallerPath.picker().map(|p| p.title),
        Some("Select Installer Executable")
    );
    assert_eq!(
        InstallField::InstalledGameExecutablePath
            .picker()
            .map(|p| p.title),
        Some("Select Installed Game Executable")
    );
    assert_eq!(
        InstallField::PrefixPath.picker().map(|p| p.title),
        Some("Select Proton Prefix Directory")
    );
    assert_eq!(
        UpdateField::UpdaterPath.picker().map(|p| p.title),
        Some("Select Update Executable")
    );
    assert_eq!(
        UpdateField::PrefixPath.picker().map(|p| p.title),
        Some("Select Prefix Directory")
    );
    // Every placeholder and help text is set where the form shows one.
    assert_eq!(
        InstallField::InstallerPath.placeholder(),
        "/mnt/media/setup.exe"
    );
    assert_eq!(
        UpdateField::UpdaterPath.placeholder(),
        "/mnt/media/update.exe"
    );
    assert!(!InstallField::PrefixPath.help().is_empty());
}
