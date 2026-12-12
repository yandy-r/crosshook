//! The install and update forms' fields: the backend request keys (also the
//! `AppErrorKind::Validation { field }` ids), and each field's Classic
//! label, placeholder, help text and Browse chooser.

use crate::profile::editor::{ArtKind, FileFilter, PickerSpec, PickerTarget};

const WINDOWS_EXECUTABLE: FileFilter = FileFilter {
    name: "Windows Executable",
    extensions: &["exe"],
    mime_types: &[],
};
const ICON_IMAGES: FileFilter = FileFilter {
    name: "Images",
    extensions: &["png", "jpg", "jpeg"],
    mime_types: &["image/png", "image/jpeg"],
};

/// One field of the install form ([`super::super::install_form::InstallGameForm`]).
/// [`InstallField::id`] is the request key the backend's
/// `AppErrorKind::Validation { field }` reports, so a backend validation
/// error lands on its field without parsing any message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallField {
    /// The name the generated profile is saved under (required).
    ProfileName,
    /// The game's display name on the generated profile.
    DisplayName,
    /// The installer media (required).
    InstallerPath,
    /// Optional trainer to attach.
    TrainerPath,
    /// The Proton `proton` script (required for `proton_run` and
    /// `steam_applaunch`).
    ProtonPath,
    /// The Wine prefix, or the Steam compatdata path under
    /// `steam_applaunch` (required for both); empty asks for the suggested
    /// default prefix.
    PrefixPath,
    /// The final game executable; optional before the install, confirmed
    /// in the review step after it.
    InstalledGameExecutablePath,
    /// Optional launcher icon.
    LauncherIconPath,
    /// Optional cover art for the library card.
    CustomCoverArtPath,
    /// `proton_run`, `steam_applaunch` or `native`.
    RunnerMethod,
    /// Steam App ID; required under `steam_applaunch`, optional otherwise.
    SteamAppId,
    /// Optional portrait art.
    CustomPortraitArtPath,
    /// Optional background art.
    CustomBackgroundArtPath,
    /// The process working directory; derived from the final executable.
    WorkingDirectory,
}

impl InstallField {
    /// Every field, in the backend request's declaration order.
    pub const ALL: [InstallField; 14] = [
        InstallField::ProfileName,
        InstallField::DisplayName,
        InstallField::InstallerPath,
        InstallField::TrainerPath,
        InstallField::ProtonPath,
        InstallField::PrefixPath,
        InstallField::InstalledGameExecutablePath,
        InstallField::LauncherIconPath,
        InstallField::CustomCoverArtPath,
        InstallField::RunnerMethod,
        InstallField::SteamAppId,
        InstallField::CustomPortraitArtPath,
        InstallField::CustomBackgroundArtPath,
        InstallField::WorkingDirectory,
    ];

    /// The path fields with a Browse button, in form order.
    pub const PICKABLE: [InstallField; 9] = [
        InstallField::InstallerPath,
        InstallField::TrainerPath,
        InstallField::ProtonPath,
        InstallField::PrefixPath,
        InstallField::InstalledGameExecutablePath,
        InstallField::LauncherIconPath,
        InstallField::CustomCoverArtPath,
        InstallField::CustomPortraitArtPath,
        InstallField::CustomBackgroundArtPath,
    ];

    /// Backend request key (also the `Validation { field }` id).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            InstallField::ProfileName => "profile_name",
            InstallField::DisplayName => "display_name",
            InstallField::InstallerPath => "installer_path",
            InstallField::TrainerPath => "trainer_path",
            InstallField::ProtonPath => "proton_path",
            InstallField::PrefixPath => "prefix_path",
            InstallField::InstalledGameExecutablePath => "installed_game_executable_path",
            InstallField::LauncherIconPath => "launcher_icon_path",
            InstallField::CustomCoverArtPath => "custom_cover_art_path",
            InstallField::RunnerMethod => "runner_method",
            InstallField::SteamAppId => "steam_app_id",
            InstallField::CustomPortraitArtPath => "custom_portrait_art_path",
            InstallField::CustomBackgroundArtPath => "custom_background_art_path",
            InstallField::WorkingDirectory => "working_directory",
        }
    }

    /// The field a backend id names, or `None` for any other text.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.id() == id)
    }

    /// The label above the field (Classic `InstallField` / profile sections).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            InstallField::ProfileName => "Profile Name",
            InstallField::DisplayName => "Game Name",
            InstallField::InstallerPath => "Installer EXE",
            InstallField::TrainerPath => "Trainer Path",
            InstallField::ProtonPath => "Proton Path",
            InstallField::PrefixPath => "Prefix Path",
            InstallField::InstalledGameExecutablePath => "Final Executable",
            InstallField::LauncherIconPath => "Icon Path",
            InstallField::CustomCoverArtPath => "Cover",
            InstallField::RunnerMethod => "Runner Method",
            InstallField::SteamAppId => "Steam App ID",
            InstallField::CustomPortraitArtPath => "Portrait",
            InstallField::CustomBackgroundArtPath => "Background",
            InstallField::WorkingDirectory => "Working Directory",
        }
    }

    /// The input's placeholder text.
    #[must_use]
    pub const fn placeholder(self) -> &'static str {
        match self {
            InstallField::ProfileName => "Enter or choose a profile name",
            InstallField::DisplayName => "God of War Ragnarok",
            InstallField::InstallerPath => "/mnt/media/setup.exe",
            InstallField::TrainerPath => "/path/to/trainer.exe",
            InstallField::ProtonPath => {
                "/home/user/.steam/root/steamapps/common/Proton - Experimental/proton"
            }
            InstallField::PrefixPath => "/path/to/prefix",
            InstallField::InstalledGameExecutablePath => {
                "/home/user/.local/share/crosshook/prefixes/example/drive_c/Game/Game.exe"
            }
            InstallField::LauncherIconPath => "/path/to/icon.png",
            InstallField::CustomCoverArtPath => "/path/to/cover-art.png",
            InstallField::RunnerMethod => "",
            InstallField::SteamAppId => "1245620",
            InstallField::CustomPortraitArtPath => "/path/to/portrait-art.png",
            InstallField::CustomBackgroundArtPath => "/path/to/background-art.png",
            InstallField::WorkingDirectory => "Optional override",
        }
    }

    /// The help text under the field.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            InstallField::ProfileName => "The name the generated profile is saved under.",
            InstallField::InstallerPath => "Choose the installer media, not the final game executable.",
            InstallField::ProtonPath => {
                "Pick a detected Proton install to fill this field automatically, or edit the path manually."
            }
            InstallField::PrefixPath => {
                "Leave empty to resolve the suggested default prefix from the profile name."
            }
            InstallField::InstalledGameExecutablePath => {
                "Selecting a candidate fills this field; it stays editable for the final review step."
            }
            InstallField::CustomCoverArtPath => "Full-width backdrop behind profile tabs (460×215 / ~2.14:1).",
            InstallField::CustomPortraitArtPath => "Library grid card (600×900 / 2:3).",
            InstallField::CustomBackgroundArtPath => "Wide hero banner (3840×1240 / ~3:1).",
            InstallField::DisplayName
            | InstallField::TrainerPath
            | InstallField::LauncherIconPath
            | InstallField::RunnerMethod
            | InstallField::SteamAppId
            | InstallField::WorkingDirectory => "",
        }
    }

    /// What the field's Browse button asks the chooser for; `None` for a
    /// field without Browse.
    #[must_use]
    pub const fn picker(self) -> Option<PickerSpec> {
        const fn file(title: &'static str, filter: Option<FileFilter>) -> Option<PickerSpec> {
            Some(PickerSpec {
                title,
                target: PickerTarget::File { filter },
                recent: None,
            })
        }
        const fn directory(title: &'static str) -> Option<PickerSpec> {
            Some(PickerSpec {
                title,
                target: PickerTarget::Directory,
                recent: None,
            })
        }
        match self {
            InstallField::InstallerPath => {
                file("Select Installer Executable", Some(WINDOWS_EXECUTABLE))
            }
            InstallField::TrainerPath => {
                file("Select Trainer Executable", Some(WINDOWS_EXECUTABLE))
            }
            InstallField::ProtonPath => file("Select Proton Executable", None),
            InstallField::PrefixPath => directory("Select Proton Prefix Directory"),
            InstallField::InstalledGameExecutablePath => {
                file("Select Installed Game Executable", Some(WINDOWS_EXECUTABLE))
            }
            InstallField::LauncherIconPath => file("Select Launcher Icon", Some(ICON_IMAGES)),
            InstallField::CustomCoverArtPath => Some(ArtKind::Cover.picker()),
            InstallField::CustomPortraitArtPath => Some(ArtKind::Portrait.picker()),
            InstallField::CustomBackgroundArtPath => Some(ArtKind::Background.picker()),
            InstallField::WorkingDirectory => directory("Select Working Directory"),
            InstallField::ProfileName
            | InstallField::DisplayName
            | InstallField::RunnerMethod
            | InstallField::SteamAppId => None,
        }
    }
}

/// One field of the update form ([`super::super::update_form::UpdateGameForm`]).
/// [`UpdateField::id`] is the backend's `Validation { field }` id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpdateField {
    /// The profile to update; set by selecting a profile.
    ProfileName,
    /// The updater executable (required).
    UpdaterPath,
    /// The Proton `proton` script (required).
    ProtonPath,
    /// The existing prefix (required).
    PrefixPath,
    /// Never edited: Classic always sends it empty.
    SteamClientInstallPath,
}

impl UpdateField {
    /// Every field, in the backend request's declaration order.
    pub const ALL: [UpdateField; 5] = [
        UpdateField::ProfileName,
        UpdateField::UpdaterPath,
        UpdateField::ProtonPath,
        UpdateField::PrefixPath,
        UpdateField::SteamClientInstallPath,
    ];

    /// The fields with a Browse button, in form order.
    pub const PICKABLE: [UpdateField; 3] = [
        UpdateField::UpdaterPath,
        UpdateField::ProtonPath,
        UpdateField::PrefixPath,
    ];

    /// Backend request key (also the `Validation { field }` id).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            UpdateField::ProfileName => "profile_name",
            UpdateField::UpdaterPath => "updater_path",
            UpdateField::ProtonPath => "proton_path",
            UpdateField::PrefixPath => "prefix_path",
            UpdateField::SteamClientInstallPath => "steam_client_install_path",
        }
    }

    /// The field a backend id names, or `None` for any other text.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.id() == id)
    }

    /// The label above the field (Classic `UpdateGamePanel`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            UpdateField::ProfileName => "Target Profile",
            UpdateField::UpdaterPath => "Update Executable",
            UpdateField::ProtonPath => "Proton Path",
            UpdateField::PrefixPath => "Prefix Path",
            UpdateField::SteamClientInstallPath => "Steam Client Install Path",
        }
    }

    /// The input's placeholder text.
    #[must_use]
    pub const fn placeholder(self) -> &'static str {
        match self {
            UpdateField::ProfileName => "Select a profile",
            UpdateField::UpdaterPath => "/mnt/media/update.exe",
            UpdateField::ProtonPath => {
                "/home/user/.steam/root/steamapps/common/Proton - Experimental/proton"
            }
            UpdateField::PrefixPath => "/home/user/.local/share/crosshook/prefixes/game-name",
            UpdateField::SteamClientInstallPath => "",
        }
    }

    /// The help text under the field.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            UpdateField::UpdaterPath => "The Windows .exe to run inside the Proton prefix.",
            UpdateField::ProtonPath => {
                "Pick a detected Proton install to fill this field automatically, or edit the path manually."
            }
            UpdateField::PrefixPath => "The existing Proton prefix directory for the selected profile.",
            UpdateField::ProfileName | UpdateField::SteamClientInstallPath => "",
        }
    }

    /// What the field's Browse button asks the chooser for; `None` for a
    /// field without Browse.
    #[must_use]
    pub const fn picker(self) -> Option<PickerSpec> {
        match self {
            UpdateField::UpdaterPath => Some(PickerSpec {
                title: "Select Update Executable",
                target: PickerTarget::File {
                    filter: Some(WINDOWS_EXECUTABLE),
                },
                recent: None,
            }),
            UpdateField::ProtonPath => Some(PickerSpec {
                title: "Select Proton Executable",
                target: PickerTarget::File { filter: None },
                recent: None,
            }),
            UpdateField::PrefixPath => Some(PickerSpec {
                title: "Select Prefix Directory",
                target: PickerTarget::Directory,
                recent: None,
            }),
            UpdateField::ProfileName | UpdateField::SteamClientInstallPath => None,
        }
    }
}
