//! Validation mirrors of the install and update services (YAN-901), ported
//! from Classic's TypeScript tables: the backend's
//! `InstallGameValidationError` (25 variants) and `UpdateGameValidationError`
//! (13) with their fixed texts and request fields (`types/install.ts`,
//! `types/update.ts`), the exact-match-then-keyword fallback of
//! `hooks/install/installValidationMapping.ts` and `useUpdateGame.ts`, the
//! `AppError::Validation { field }` shortcut that needs no parsing, and the
//! required-field gate of `components/install/installValidation.ts` (the
//! wizard gate plus the installer; see [`required`]).
//!
//! The backend stays authoritative: nothing here looks at a path. The texts
//! are the backend's own (the `app`-feature tests pin them against core), so
//! a native field shows the error Classic would. Where a backend error shows
//! is decided by [`install_validation_target`] / [`update_validation_target`]:
//! the structured field id when it names a form field, else the message
//! tables, else the general banner.

use crate::{ServiceError, ServiceErrorKind};

#[cfg(feature = "app")]
mod app;
mod fields;
mod required;
#[cfg(test)]
mod tests;

pub use fields::{InstallField, UpdateField};

pub use required::{
    evaluate_install_required_fields, InstallRequiredArgs, RequiredField, RequiredFields,
};
/// The snake_case discriminants of the backend's
/// `InstallGameValidationError`, in its declaration order. The UI never
/// matches on the wire name; the bridge converts the typed variant, and
/// [`InstallValidationError::message`] is the backend's own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallValidationError {
    /// `profile_name_required`
    ProfileNameRequired,
    /// `profile_name_invalid`
    ProfileNameInvalid,
    /// `installer_path_required`
    InstallerPathRequired,
    /// `installer_path_not_absolute`
    InstallerPathNotAbsolute,
    /// `installer_path_missing`
    InstallerPathMissing,
    /// `installer_path_not_file`
    InstallerPathNotFile,
    /// `installer_path_not_windows_executable`
    InstallerPathNotWindowsExecutable,
    /// `trainer_path_missing`
    TrainerPathMissing,
    /// `trainer_path_not_file`
    TrainerPathNotFile,
    /// `proton_path_required`
    ProtonPathRequired,
    /// `proton_path_not_absolute`
    ProtonPathNotAbsolute,
    /// `proton_path_missing`
    ProtonPathMissing,
    /// `proton_path_not_executable`
    ProtonPathNotExecutable,
    /// `prefix_path_required`
    PrefixPathRequired,
    /// `prefix_path_not_absolute`
    PrefixPathNotAbsolute,
    /// `prefix_path_missing`
    PrefixPathMissing,
    /// `prefix_path_not_directory`
    PrefixPathNotDirectory,
    /// `installed_game_executable_path_missing`
    InstalledGameExecutablePathMissing,
    /// `installed_game_executable_path_not_file`
    InstalledGameExecutablePathNotFile,
    /// `custom_cover_art_path_missing`
    CustomCoverArtPathMissing,
    /// `custom_cover_art_path_not_file`
    CustomCoverArtPathNotFile,
    /// `custom_portrait_art_path_missing`
    CustomPortraitArtPathMissing,
    /// `custom_portrait_art_path_not_file`
    CustomPortraitArtPathNotFile,
    /// `custom_background_art_path_missing`
    CustomBackgroundArtPathMissing,
    /// `custom_background_art_path_not_file`
    CustomBackgroundArtPathNotFile,
}

impl InstallValidationError {
    /// Every variant, in the backend enum's order.
    pub const ALL: [InstallValidationError; 25] = [
        Self::ProfileNameRequired,
        Self::ProfileNameInvalid,
        Self::InstallerPathRequired,
        Self::InstallerPathNotAbsolute,
        Self::InstallerPathMissing,
        Self::InstallerPathNotFile,
        Self::InstallerPathNotWindowsExecutable,
        Self::TrainerPathMissing,
        Self::TrainerPathNotFile,
        Self::ProtonPathRequired,
        Self::ProtonPathNotAbsolute,
        Self::ProtonPathMissing,
        Self::ProtonPathNotExecutable,
        Self::PrefixPathRequired,
        Self::PrefixPathNotAbsolute,
        Self::PrefixPathMissing,
        Self::PrefixPathNotDirectory,
        Self::InstalledGameExecutablePathMissing,
        Self::InstalledGameExecutablePathNotFile,
        Self::CustomCoverArtPathMissing,
        Self::CustomCoverArtPathNotFile,
        Self::CustomPortraitArtPathMissing,
        Self::CustomPortraitArtPathNotFile,
        Self::CustomBackgroundArtPathMissing,
        Self::CustomBackgroundArtPathNotFile,
    ];

    /// The variant whose backend text is exactly `message`, or `None`.
    /// A service `AppError` carries only a field id and a text, so this is
    /// how a bridge recovers the typed variant.
    #[must_use]
    pub fn from_message(message: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|variant| variant.message() == message)
    }

    /// The field the error is about (the backend's `validation_field`).
    #[must_use]
    pub const fn field(self) -> InstallField {
        use InstallValidationError as V;
        match self {
            V::ProfileNameRequired | V::ProfileNameInvalid => InstallField::ProfileName,
            V::InstallerPathRequired
            | V::InstallerPathNotAbsolute
            | V::InstallerPathMissing
            | V::InstallerPathNotFile
            | V::InstallerPathNotWindowsExecutable => InstallField::InstallerPath,
            V::TrainerPathMissing | V::TrainerPathNotFile => InstallField::TrainerPath,
            V::ProtonPathRequired
            | V::ProtonPathNotAbsolute
            | V::ProtonPathMissing
            | V::ProtonPathNotExecutable => InstallField::ProtonPath,
            V::PrefixPathRequired
            | V::PrefixPathNotAbsolute
            | V::PrefixPathMissing
            | V::PrefixPathNotDirectory => InstallField::PrefixPath,
            V::InstalledGameExecutablePathMissing | V::InstalledGameExecutablePathNotFile => {
                InstallField::InstalledGameExecutablePath
            }
            V::CustomCoverArtPathMissing | V::CustomCoverArtPathNotFile => {
                InstallField::CustomCoverArtPath
            }
            V::CustomPortraitArtPathMissing | V::CustomPortraitArtPathNotFile => {
                InstallField::CustomPortraitArtPath
            }
            V::CustomBackgroundArtPathMissing | V::CustomBackgroundArtPathNotFile => {
                InstallField::CustomBackgroundArtPath
            }
        }
    }

    /// The user-facing text: the backend's own wording
    /// (`INSTALL_GAME_VALIDATION_MESSAGES`).
    #[must_use]
    pub const fn message(self) -> &'static str {
        use InstallValidationError as V;
        match self {
            V::ProfileNameRequired => "An install profile name is required.",
            V::ProfileNameInvalid => "The install profile name contains invalid characters.",
            V::InstallerPathRequired => "An installer path is required.",
            V::InstallerPathNotAbsolute => "The installer path must be an absolute path.",
            V::InstallerPathMissing => "The installer path does not exist.",
            V::InstallerPathNotFile => "The installer path must be a file.",
            V::InstallerPathNotWindowsExecutable => {
                "The installer path must point to a Windows .exe file."
            }
            V::TrainerPathMissing => "The trainer path does not exist.",
            V::TrainerPathNotFile => "The trainer path must be a file.",
            V::ProtonPathRequired => "A Proton path is required.",
            V::ProtonPathNotAbsolute => "The Proton path must be an absolute path.",
            V::ProtonPathMissing => "The Proton path does not exist.",
            V::ProtonPathNotExecutable => "The Proton path must be executable.",
            V::PrefixPathRequired => "A prefix path is required.",
            V::PrefixPathNotAbsolute => "The prefix path must be an absolute path.",
            V::PrefixPathMissing => "The prefix path does not exist.",
            V::PrefixPathNotDirectory => "The prefix path must be a directory.",
            V::InstalledGameExecutablePathMissing => {
                "The final game executable path does not exist."
            }
            V::InstalledGameExecutablePathNotFile => {
                "The final game executable path must be a file."
            }
            V::CustomCoverArtPathMissing => "The custom cover art path does not exist.",
            V::CustomCoverArtPathNotFile => "The custom cover art path must be a file.",
            V::CustomPortraitArtPathMissing => "The custom portrait art path does not exist.",
            V::CustomPortraitArtPathNotFile => "The custom portrait art path must be a file.",
            V::CustomBackgroundArtPathMissing => "The custom background art path does not exist.",
            V::CustomBackgroundArtPathNotFile => "The custom background art path must be a file.",
        }
    }
}

/// The snake_case discriminants of the backend's
/// `UpdateGameValidationError`, in its declaration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateValidationError {
    /// `updater_path_required`
    UpdaterPathRequired,
    /// `updater_path_not_absolute`
    UpdaterPathNotAbsolute,
    /// `updater_path_missing`
    UpdaterPathMissing,
    /// `updater_path_not_file`
    UpdaterPathNotFile,
    /// `updater_path_not_windows_executable`
    UpdaterPathNotWindowsExecutable,
    /// `proton_path_required`
    ProtonPathRequired,
    /// `proton_path_not_absolute`
    ProtonPathNotAbsolute,
    /// `proton_path_missing`
    ProtonPathMissing,
    /// `proton_path_not_executable`
    ProtonPathNotExecutable,
    /// `prefix_path_required`
    PrefixPathRequired,
    /// `prefix_path_not_absolute`
    PrefixPathNotAbsolute,
    /// `prefix_path_missing`
    PrefixPathMissing,
    /// `prefix_path_not_directory`
    PrefixPathNotDirectory,
}

impl UpdateValidationError {
    /// Every variant, in the backend enum's order.
    pub const ALL: [UpdateValidationError; 13] = [
        Self::UpdaterPathRequired,
        Self::UpdaterPathNotAbsolute,
        Self::UpdaterPathMissing,
        Self::UpdaterPathNotFile,
        Self::UpdaterPathNotWindowsExecutable,
        Self::ProtonPathRequired,
        Self::ProtonPathNotAbsolute,
        Self::ProtonPathMissing,
        Self::ProtonPathNotExecutable,
        Self::PrefixPathRequired,
        Self::PrefixPathNotAbsolute,
        Self::PrefixPathMissing,
        Self::PrefixPathNotDirectory,
    ];

    /// The variant whose backend text is exactly `message`, or `None`
    /// (see [`InstallValidationError::from_message`]).
    #[must_use]
    pub fn from_message(message: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|variant| variant.message() == message)
    }

    /// The field the error is about (the backend's `validation_error`).
    #[must_use]
    pub const fn field(self) -> UpdateField {
        use UpdateValidationError as V;
        match self {
            V::UpdaterPathRequired
            | V::UpdaterPathNotAbsolute
            | V::UpdaterPathMissing
            | V::UpdaterPathNotFile
            | V::UpdaterPathNotWindowsExecutable => UpdateField::UpdaterPath,
            V::ProtonPathRequired
            | V::ProtonPathNotAbsolute
            | V::ProtonPathMissing
            | V::ProtonPathNotExecutable => UpdateField::ProtonPath,
            V::PrefixPathRequired
            | V::PrefixPathNotAbsolute
            | V::PrefixPathMissing
            | V::PrefixPathNotDirectory => UpdateField::PrefixPath,
        }
    }

    /// The user-facing text: the backend's own wording
    /// (`UPDATE_GAME_VALIDATION_MESSAGES`).
    #[must_use]
    pub const fn message(self) -> &'static str {
        use UpdateValidationError as V;
        match self {
            V::UpdaterPathRequired => "The updater executable path is required.",
            V::UpdaterPathNotAbsolute => "The updater executable path must be an absolute path.",
            V::UpdaterPathMissing => "The updater executable path does not exist.",
            V::UpdaterPathNotFile => "The updater executable path must be a file.",
            V::UpdaterPathNotWindowsExecutable => {
                "The updater executable path must point to a Windows .exe file."
            }
            V::ProtonPathRequired => "A Proton path is required.",
            V::ProtonPathNotAbsolute => "The Proton path must be an absolute path.",
            V::ProtonPathMissing => "The Proton path does not exist.",
            V::ProtonPathNotExecutable => "The Proton path does not point to an executable file.",
            V::PrefixPathRequired => "A prefix path is required.",
            V::PrefixPathNotAbsolute => "The prefix path must be an absolute path.",
            V::PrefixPathMissing => "The prefix path does not exist.",
            V::PrefixPathNotDirectory => "The prefix path must be a directory.",
        }
    }
}

/// Classic `mapValidationErrorToField` (install): the field a validation
/// message belongs to, or `None` when it belongs to none (the general
/// banner). A message that is exactly one of the backend's texts maps by the
/// table; anything else is matched case-insensitively on its keywords, in
/// Classic's order, so an unprefixed backend message maps the same either
/// way.
#[must_use]
pub fn map_install_validation_message(message: &str) -> Option<InstallField> {
    if let Some(variant) = InstallValidationError::ALL
        .into_iter()
        .find(|variant| variant.message() == message)
    {
        return Some(variant.field());
    }
    let normalized = message.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| normalized.contains(needle));
    if has(&["profile name", "invalid profile name", "invalid characters"]) {
        Some(InstallField::ProfileName)
    } else if has(&["installer path", "windows .exe", "installer media"]) {
        Some(InstallField::InstallerPath)
    } else if has(&["trainer path"]) {
        Some(InstallField::TrainerPath)
    } else if has(&["custom cover art path"]) {
        Some(InstallField::CustomCoverArtPath)
    } else if has(&["custom portrait art path"]) {
        Some(InstallField::CustomPortraitArtPath)
    } else if has(&["custom background art path"]) {
        Some(InstallField::CustomBackgroundArtPath)
    } else if has(&["proton path"]) {
        Some(InstallField::ProtonPath)
    } else if has(&["prefix path"]) {
        Some(InstallField::PrefixPath)
    } else if has(&["final game executable path"]) {
        Some(InstallField::InstalledGameExecutablePath)
    } else {
        None
    }
}

/// Classic `mapValidationErrorToField` (update). Note its order: `windows
/// .exe` maps to the updater even in a sentence about the Proton path.
#[must_use]
pub fn map_update_validation_message(message: &str) -> Option<UpdateField> {
    if let Some(variant) = UpdateValidationError::ALL
        .into_iter()
        .find(|variant| variant.message() == message)
    {
        return Some(variant.field());
    }
    let normalized = message.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| normalized.contains(needle));
    if has(&["updater", "update executable", "windows .exe"]) {
        Some(UpdateField::UpdaterPath)
    } else if has(&["proton path"]) {
        Some(UpdateField::ProtonPath)
    } else if has(&["prefix path"]) {
        Some(UpdateField::PrefixPath)
    } else {
        None
    }
}

/// Where an install service error shows: the field named by a structured
/// `Validation { field }` when it is a form field (no parsing), else the
/// field Classic's message mapping finds, else `None` for the general
/// banner. Any error kind is parsed, as Classic does, so a re-validated start
/// failure lands on its field too.
#[must_use]
pub fn install_validation_target(error: &ServiceError) -> Option<InstallField> {
    if let ServiceErrorKind::Validation { field } = error.kind {
        if let Some(field) = InstallField::from_id(field) {
            return Some(field);
        }
    }
    map_install_validation_message(&error.message)
}

/// Where an update service error shows (see [`install_validation_target`]).
#[must_use]
pub fn update_validation_target(error: &ServiceError) -> Option<UpdateField> {
    if let ServiceErrorKind::Validation { field } = error.kind {
        if let Some(field) = UpdateField::from_id(field) {
            return Some(field);
        }
    }
    map_update_validation_message(&error.message)
}

/// Where validation errors show: at most one per field, plus one general
/// error. A field error and the general error never show at once (Classic
/// clears the whole state before each start, then sets exactly one). Edits
/// clear their field's error through [`ValidationState::clear_field`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationState<F> {
    field_errors: Vec<(F, String)>,
    general_error: Option<String>,
}

impl<F> Default for ValidationState<F> {
    fn default() -> Self {
        Self {
            field_errors: Vec::new(),
            general_error: None,
        }
    }
}

impl<F: Copy + Eq> ValidationState<F> {
    /// The field's error, if any.
    #[must_use]
    pub fn field_error(&self, field: F) -> Option<&str> {
        self.field_errors
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, message)| message.as_str())
    }

    /// The error that belongs to no field.
    #[must_use]
    pub fn general_error(&self) -> Option<&str> {
        self.general_error.as_deref()
    }

    /// Puts an error on `field` and clears the general error.
    pub fn set_field_error(&mut self, field: F, message: impl Into<String>) {
        self.clear_field(field);
        self.field_errors.push((field, message.into()));
        self.general_error = None;
    }

    /// Removes the field's error (an edit clears it).
    pub fn clear_field(&mut self, field: F) {
        self.field_errors.retain(|(f, _)| *f != field);
    }

    /// Shows `message` under no field and clears every field error.
    pub fn set_general_error(&mut self, message: impl Into<String>) {
        self.field_errors.clear();
        self.general_error = Some(message.into());
    }

    /// Routes `error` to its field or the general banner.
    pub fn show(&mut self, target: Option<F>, error: &ServiceError) {
        match target {
            Some(field) => self.set_field_error(field, error.message.clone()),
            None => self.set_general_error(error.message.clone()),
        }
    }

    /// Removes every error.
    pub fn clear(&mut self) {
        self.field_errors.clear();
        self.general_error = None;
    }

    /// Whether any error shows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.field_errors.is_empty() && self.general_error.is_none()
    }
}
