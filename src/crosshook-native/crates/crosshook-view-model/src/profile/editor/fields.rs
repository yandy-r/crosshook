//! The editor's fields: ids, sections, labels, placeholders, help text,
//! pickers and per-launch-method visibility.
//!
//! Parity oracle: the Classic React editor sections
//! (`ProfileIdentitySection.tsx`, `GameSection.tsx`, `RunnerMethodSection.tsx`,
//! `RuntimeSection.tsx`, `TrainerSection.tsx`, `MediaSection.tsx`,
//! `PrefixDependencyEditor.tsx`, `LauncherMetadataFields.tsx`). Every string
//! here is copied verbatim from those files.

use crate::file_dialog::RecentList;
use crate::launch::LaunchMethod;

/// One editable field of the profile editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProfileField {
    /// Profile name (the TOML file name), backend id `"profile"`.
    ProfileName,
    /// `game.name`.
    GameName,
    /// `game.executable_path`.
    ExecutablePath,
    /// `launch.method` (the Runner Method select).
    LaunchMethod,
    /// `steam.app_id` (`steam_applaunch`).
    SteamAppId,
    /// `steam.compatdata_path` (`steam_applaunch` prefix).
    SteamCompatdataPath,
    /// `steam.launcher.display_name`.
    LauncherDisplayName,
    /// `steam.proton_path` (`steam_applaunch`).
    SteamProtonPath,
    /// `runtime.prefix_path` (`proton_run`).
    RuntimePrefixPath,
    /// `runtime.steam_app_id` (`proton_run`).
    RuntimeSteamAppId,
    /// `runtime.umu_store`.
    UmuStore,
    /// `runtime.umu_codename`.
    UmuCodename,
    /// `runtime.working_directory`.
    WorkingDirectory,
    /// `runtime.umu_preference` (the Runner select).
    UmuPreference,
    /// `runtime.proton_path` (`proton_run`).
    RuntimeProtonPath,
    /// `trainer.path`.
    TrainerPath,
    /// `trainer.trainer_type`.
    TrainerType,
    /// `trainer.loading_mode`.
    TrainerLoadingMode,
    /// `trainer.required_protontricks`.
    PrefixDependencies,
    /// `launch.network_isolation`.
    NetworkIsolation,
    /// `launch.trainer_gamescope.enabled`.
    TrainerGamescope,
    /// `game.custom_cover_art_path`.
    CoverArtPath,
    /// `game.custom_portrait_art_path`.
    PortraitArtPath,
    /// `game.custom_background_art_path`.
    BackgroundArtPath,
    /// `steam.launcher.icon_path`.
    LauncherIconPath,
}

/// Every field in display order (section by section). The first invalid
/// field in this order takes focus after a failed save.
pub const ALL_FIELDS: &[ProfileField] = &[
    ProfileField::ProfileName,
    ProfileField::GameName,
    ProfileField::ExecutablePath,
    ProfileField::LaunchMethod,
    ProfileField::SteamAppId,
    ProfileField::SteamCompatdataPath,
    ProfileField::LauncherDisplayName,
    ProfileField::SteamProtonPath,
    ProfileField::RuntimePrefixPath,
    ProfileField::RuntimeSteamAppId,
    ProfileField::UmuStore,
    ProfileField::UmuCodename,
    ProfileField::WorkingDirectory,
    ProfileField::UmuPreference,
    ProfileField::RuntimeProtonPath,
    ProfileField::TrainerPath,
    ProfileField::TrainerType,
    ProfileField::TrainerLoadingMode,
    ProfileField::PrefixDependencies,
    ProfileField::NetworkIsolation,
    ProfileField::TrainerGamescope,
    ProfileField::CoverArtPath,
    ProfileField::PortraitArtPath,
    ProfileField::BackgroundArtPath,
    ProfileField::LauncherIconPath,
];

/// The editor's sections (its tabs), in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum EditorSection {
    /// Profile name, game name and game executable.
    #[default]
    Identity,
    /// Runner method and the method's runtime fields.
    Runtime,
    /// Trainer fields (hidden for `native`).
    Trainer,
    /// Art paths and the launcher icon.
    Media,
}

impl EditorSection {
    /// Every section, in display order.
    pub const ALL: &'static [Self] = &[Self::Identity, Self::Runtime, Self::Trainer, Self::Media];

    /// Tab label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Identity => "Identity",
            Self::Runtime => "Runtime",
            Self::Trainer => "Trainer",
            Self::Media => "Media",
        }
    }

    /// Whether the section applies to `method` (Classic hides the trainer
    /// section for native launches).
    pub fn available(self, method: LaunchMethod) -> bool {
        self != Self::Trainer || method != LaunchMethod::Native
    }

    /// Fields of the section shown for `method`, in display order.
    pub fn fields(self, method: LaunchMethod) -> &'static [ProfileField] {
        use ProfileField as F;
        match (self, method) {
            (Self::Identity, _) => &[F::ProfileName, F::GameName, F::ExecutablePath],
            (Self::Runtime, LaunchMethod::SteamApplaunch) => &[
                F::LaunchMethod,
                F::SteamAppId,
                F::SteamCompatdataPath,
                F::LauncherDisplayName,
                F::SteamProtonPath,
            ],
            (Self::Runtime, LaunchMethod::ProtonRun) => &[
                F::LaunchMethod,
                F::RuntimePrefixPath,
                F::RuntimeSteamAppId,
                F::UmuStore,
                F::UmuCodename,
                F::LauncherDisplayName,
                F::WorkingDirectory,
                F::UmuPreference,
                F::RuntimeProtonPath,
            ],
            (Self::Runtime, LaunchMethod::Native) => &[F::LaunchMethod, F::WorkingDirectory],
            (Self::Trainer, LaunchMethod::Native) => &[],
            (Self::Trainer, _) => &[
                F::TrainerPath,
                F::TrainerType,
                F::TrainerLoadingMode,
                F::PrefixDependencies,
                F::NetworkIsolation,
                F::TrainerGamescope,
            ],
            (Self::Media, LaunchMethod::Native) => {
                &[F::CoverArtPath, F::PortraitArtPath, F::BackgroundArtPath]
            }
            (Self::Media, _) => &[
                F::CoverArtPath,
                F::PortraitArtPath,
                F::BackgroundArtPath,
                F::LauncherIconPath,
            ],
        }
    }
}

/// How a field is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// A single-line text input.
    Text,
    /// A text input with a Browse button.
    Path,
    /// A detected-install select above a path input with Browse.
    ProtonPath,
    /// A select.
    Select,
    /// A checkbox.
    Toggle,
    /// A list of prefix dependency verbs with an add input.
    List,
}

/// What a Browse button asks the file chooser for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerTarget {
    /// One existing file, optionally filtered.
    File {
        /// Name and extensions of the only filter, if any.
        filter: Option<FileFilter>,
    },
    /// One directory.
    Directory,
}

/// A file chooser filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFilter {
    /// Filter name shown in the chooser.
    pub name: &'static str,
    /// Extensions without the dot.
    pub extensions: &'static [&'static str],
    /// MIME types offered alongside the extension globs.
    pub mime_types: &'static [&'static str],
}

/// A Browse request: the chooser title and what to pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickerSpec {
    /// Chooser title.
    pub title: &'static str,
    /// File or directory.
    pub target: PickerTarget,
    /// The recent-files list a confirmed pick is added to, if any.
    pub recent: Option<RecentList>,
}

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

impl ProfileField {
    /// Backend id, as `AppErrorKind::Validation { field }` reports it.
    /// `ProfileWriter::save` reports name errors as `"profile"` and Steam App
    /// ID errors as `"runtime.steam_app_id"`; the rest use their TOML path.
    pub fn id(self) -> &'static str {
        match self {
            Self::ProfileName => "profile",
            Self::GameName => "game.name",
            Self::ExecutablePath => "game.executable_path",
            Self::LaunchMethod => "launch.method",
            Self::SteamAppId => "steam.app_id",
            Self::SteamCompatdataPath => "steam.compatdata_path",
            Self::LauncherDisplayName => "steam.launcher.display_name",
            Self::SteamProtonPath => "steam.proton_path",
            Self::RuntimePrefixPath => "runtime.prefix_path",
            Self::RuntimeSteamAppId => "runtime.steam_app_id",
            Self::UmuStore => "runtime.umu_store",
            Self::UmuCodename => "runtime.umu_codename",
            Self::WorkingDirectory => "runtime.working_directory",
            Self::UmuPreference => "runtime.umu_preference",
            Self::RuntimeProtonPath => "runtime.proton_path",
            Self::TrainerPath => "trainer.path",
            Self::TrainerType => "trainer.trainer_type",
            Self::TrainerLoadingMode => "trainer.loading_mode",
            Self::PrefixDependencies => "trainer.required_protontricks",
            Self::NetworkIsolation => "launch.network_isolation",
            Self::TrainerGamescope => "launch.trainer_gamescope",
            Self::CoverArtPath => "game.custom_cover_art_path",
            Self::PortraitArtPath => "game.custom_portrait_art_path",
            Self::BackgroundArtPath => "game.custom_background_art_path",
            Self::LauncherIconPath => "steam.launcher.icon_path",
        }
    }

    /// Section the field belongs to.
    pub fn section(self) -> EditorSection {
        match self {
            Self::ProfileName | Self::GameName | Self::ExecutablePath => EditorSection::Identity,
            Self::LaunchMethod
            | Self::SteamAppId
            | Self::SteamCompatdataPath
            | Self::LauncherDisplayName
            | Self::SteamProtonPath
            | Self::RuntimePrefixPath
            | Self::RuntimeSteamAppId
            | Self::UmuStore
            | Self::UmuCodename
            | Self::WorkingDirectory
            | Self::UmuPreference
            | Self::RuntimeProtonPath => EditorSection::Runtime,
            Self::TrainerPath
            | Self::TrainerType
            | Self::TrainerLoadingMode
            | Self::PrefixDependencies
            | Self::NetworkIsolation
            | Self::TrainerGamescope => EditorSection::Trainer,
            Self::CoverArtPath
            | Self::PortraitArtPath
            | Self::BackgroundArtPath
            | Self::LauncherIconPath => EditorSection::Media,
        }
    }

    /// Whether the field is shown for `method`.
    pub fn visible(self, method: LaunchMethod) -> bool {
        self.section().fields(method).contains(&self)
    }

    /// How the field is edited.
    pub fn kind(self) -> FieldKind {
        match self {
            Self::ProfileName
            | Self::GameName
            | Self::SteamAppId
            | Self::LauncherDisplayName
            | Self::RuntimeSteamAppId
            | Self::UmuStore
            | Self::UmuCodename
            | Self::CoverArtPath
            | Self::PortraitArtPath
            | Self::BackgroundArtPath => FieldKind::Text,
            Self::ExecutablePath
            | Self::SteamCompatdataPath
            | Self::RuntimePrefixPath
            | Self::WorkingDirectory
            | Self::TrainerPath
            | Self::LauncherIconPath => FieldKind::Path,
            Self::SteamProtonPath | Self::RuntimeProtonPath => FieldKind::ProtonPath,
            Self::LaunchMethod
            | Self::UmuPreference
            | Self::TrainerType
            | Self::TrainerLoadingMode => FieldKind::Select,
            Self::NetworkIsolation | Self::TrainerGamescope => FieldKind::Toggle,
            Self::PrefixDependencies => FieldKind::List,
        }
    }

    /// Whether the field holds free text (`ProfileDraft::text` returns it).
    pub fn is_text(self) -> bool {
        matches!(
            self.kind(),
            FieldKind::Text | FieldKind::Path | FieldKind::ProtonPath
        )
    }

    /// Visible label. Media slots use the slot name (Classic labels the slot,
    /// not its input).
    pub fn label(self) -> &'static str {
        match self {
            Self::ProfileName => "Profile Name",
            Self::GameName => "Game Name",
            Self::ExecutablePath => "Game Path",
            Self::LaunchMethod => "Runner Method",
            Self::SteamAppId | Self::RuntimeSteamAppId => "Steam App ID",
            Self::SteamCompatdataPath | Self::RuntimePrefixPath => "Prefix Path",
            Self::LauncherDisplayName => "Launcher Name",
            Self::SteamProtonPath | Self::RuntimeProtonPath => "Proton Path",
            Self::UmuStore => "umu store",
            Self::UmuCodename => "umu codename",
            Self::WorkingDirectory => "Working Directory",
            Self::UmuPreference => "Runner",
            Self::TrainerPath => "Trainer Path",
            Self::TrainerType => "Trainer type (offline scoring)",
            Self::TrainerLoadingMode => "Trainer Loading Mode",
            Self::PrefixDependencies => "Prefix dependencies",
            Self::NetworkIsolation => "Network isolation",
            Self::TrainerGamescope => "Trainer gamescope",
            Self::CoverArtPath => "Cover",
            Self::PortraitArtPath => "Portrait",
            Self::BackgroundArtPath => "Background",
            Self::LauncherIconPath => "Icon Path",
        }
    }

    /// Input placeholder, if any.
    pub fn placeholder(self) -> Option<&'static str> {
        Some(match self {
            Self::ProfileName => "Enter or choose a profile name",
            Self::GameName | Self::LauncherDisplayName => "God of War Ragnarok",
            Self::ExecutablePath => "/path/to/game.exe",
            Self::SteamAppId => "1245620",
            Self::SteamCompatdataPath => {
                "/home/user/.local/share/Steam/steamapps/compatdata/1245620"
            }
            Self::SteamProtonPath => {
                "/home/user/.steam/root/steamapps/common/Proton - Experimental/proton"
            }
            Self::RuntimePrefixPath => "/path/to/prefix",
            Self::RuntimeSteamAppId => "Optional — used for art and metadata lookup",
            Self::UmuStore => "gog",
            Self::UmuCodename => "cyberpunk_2077",
            Self::WorkingDirectory => "Optional override",
            Self::RuntimeProtonPath => "/path/to/proton",
            Self::TrainerPath => "/path/to/trainer.exe",
            Self::PrefixDependencies => "dotnet48",
            Self::CoverArtPath => "/path/to/cover-art.png",
            Self::PortraitArtPath => "/path/to/portrait-art.png",
            Self::BackgroundArtPath => "/path/to/background-art.png",
            Self::LauncherIconPath => "/path/to/icon.png",
            Self::LaunchMethod
            | Self::UmuPreference
            | Self::TrainerType
            | Self::TrainerLoadingMode
            | Self::NetworkIsolation
            | Self::TrainerGamescope => return None,
        })
    }

    /// Help text under the control, if any. The trainer type and network
    /// isolation help depend on the trainer catalog; see the editor
    /// selectors.
    pub fn help(self) -> Option<&'static str> {
        Some(match self {
            Self::LaunchMethod => {
                "Choose the runner explicitly so CrossHook saves the correct launch method and only shows the relevant fields."
            }
            Self::LauncherDisplayName => {
                "CrossHook appends \" - Trainer\" to the exported launcher title. Enter only the base launcher name here."
            }
            Self::UmuStore | Self::UmuCodename => {
                "Used only when Settings -> umu GAMEID lookup is enabled; leave blank to skip store/codename lookup."
            }
            Self::UmuPreference => {
                "Override the app-wide runner for this profile. Leave on \"Use global default\" to inherit the Settings value."
            }
            Self::SteamProtonPath | Self::RuntimeProtonPath => {
                "Pick a detected Proton install to fill this field automatically, or edit the path manually."
            }
            Self::TrainerType => {
                "Used for offline readiness scoring. Separate from the display \"type\" label in exported metadata."
            }
            Self::TrainerLoadingMode => {
                "Use the original trainer location by default so stateful bundles like Aurora keep one shared install. Switch to copy mode only when a trainer requires prefix-local files."
            }
            Self::PrefixDependencies => {
                "Declare Winetricks or Protontricks verbs required by this trainer. CrossHook checks and installs them into the selected profile prefix before launch."
            }
            Self::TrainerGamescope => super::select::TRAINER_GAMESCOPE_ENABLE_HINT,
            Self::CoverArtPath => "Full-width backdrop behind profile tabs (460×215 / ~2.14:1).",
            Self::PortraitArtPath => "Library grid card (600×900 / 2:3).",
            Self::BackgroundArtPath => "Wide hero banner (3840×1240 / ~3:1).",
            _ => return None,
        })
    }

    /// The Browse picker of a path field for `method`; `None` for fields
    /// without Browse. Art fields import through `ImportArt` with the
    /// chooser of `ArtKind::picker` (YAN-819), so they are typed paths here.
    pub fn picker(self, method: LaunchMethod) -> Option<PickerSpec> {
        let file = |title, filter| PickerSpec {
            title,
            target: PickerTarget::File { filter },
            recent: None,
        };
        let directory = |title| PickerSpec {
            title,
            target: PickerTarget::Directory,
            recent: None,
        };
        let remembered = |spec: PickerSpec, list| PickerSpec {
            recent: Some(list),
            ..spec
        };
        Some(match self {
            Self::ExecutablePath if method == LaunchMethod::Native => {
                remembered(file("Select Linux Game Executable", None), RecentList::Game)
            }
            Self::ExecutablePath => remembered(
                file("Select Game Executable", Some(WINDOWS_EXECUTABLE)),
                RecentList::Game,
            ),
            Self::SteamCompatdataPath => directory("Select Steam Prefix Directory"),
            Self::RuntimePrefixPath => directory("Select Proton Prefix Directory"),
            Self::WorkingDirectory => directory("Select Working Directory"),
            Self::SteamProtonPath | Self::RuntimeProtonPath => {
                file("Select Proton Executable", None)
            }
            Self::TrainerPath => remembered(
                file("Select Trainer Executable", Some(WINDOWS_EXECUTABLE)),
                RecentList::Trainer,
            ),
            Self::LauncherIconPath => file("Select Launcher Icon", Some(ICON_IMAGES)),
            _ => return None,
        })
    }
}

/// Runner Method choices `(method, label)`, in Classic's order.
pub const LAUNCH_METHOD_OPTIONS: &[(LaunchMethod, &str)] = &[
    (LaunchMethod::SteamApplaunch, "Steam app launch"),
    (LaunchMethod::ProtonRun, "Proton runtime launch"),
    (LaunchMethod::Native, "Native Linux launch"),
];

/// Backend id of a launch method (`launch.method` in TOML).
pub fn launch_method_id(method: LaunchMethod) -> &'static str {
    match method {
        LaunchMethod::SteamApplaunch => "steam_applaunch",
        LaunchMethod::ProtonRun => "proton_run",
        LaunchMethod::Native => "native",
    }
}

/// Runtime section title for `method`.
pub fn runtime_title(method: LaunchMethod) -> &'static str {
    match method {
        LaunchMethod::SteamApplaunch => "Steam Runtime",
        LaunchMethod::ProtonRun => "Proton Runtime",
        LaunchMethod::Native => "Native Runtime",
    }
}
