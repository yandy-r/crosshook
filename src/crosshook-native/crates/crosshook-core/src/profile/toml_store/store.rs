use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::profile::{legacy, GameProfile};
use crate::settings::{resolve_profiles_directory_from_config, AppSettingsData};

use super::error::ProfileStoreError;
use super::utils::{strip_copy_suffix, validate_name};
use crate::profile::mangohud;

/// Result of a successful profile duplication, returned across the Tauri IPC boundary.
///
/// The frontend uses `name` to navigate to the newly created profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateProfileResult {
    /// The generated name for the duplicate profile (e.g. "MyGame (Copy)" or "MyGame (Copy 2)").
    pub name: String,
    /// A byte-for-byte clone of the source profile's `GameProfile` data.
    pub profile: GameProfile,
}

#[derive(Debug, Clone)]
pub struct ProfileStore {
    pub base_path: PathBuf,
}

impl ProfileStore {
    /// Profiles directory from `settings` relative to `crosshook_config_dir` (`~/.config/crosshook`).
    pub fn try_new_with_settings_data(
        settings: &AppSettingsData,
        crosshook_config_dir: &std::path::Path,
    ) -> Result<Self, String> {
        let base_path = resolve_profiles_directory_from_config(settings, crosshook_config_dir)?;
        fs::create_dir_all(&base_path).map_err(|e| format!("profiles directory: {e}"))?;
        Ok(Self { base_path })
    }

    pub fn with_base_path(base_path: PathBuf) -> Self {
        Self { base_path }
    }

    pub fn load(&self, name: &str) -> Result<GameProfile, ProfileStoreError> {
        let path = self.profile_path(name)?;
        if !path.exists() {
            return Err(ProfileStoreError::NotFound(path));
        }

        let content = fs::read_to_string(&path)?;
        let profile: GameProfile = toml::from_str(&content)?;
        let mut effective = profile.effective_profile();
        effective.local_override = profile.portable_profile().local_override;
        // Keep the machine-local verbs local: saves write them back to `local_override` and
        // community exports drop them. `GameProfile::prefix_dependencies` merges them for use.
        effective.local_override.trainer.extra_protontricks = profile.local_only_protontricks();
        effective.launch.normalize_preset_selection();
        effective.normalize_hooks();
        effective.normalize_injection();
        Ok(effective)
    }

    /// Persists `profile` and refreshes its MangoHud companion config.
    ///
    /// The TOML write is [`save_without_companion`](Self::save_without_companion); a companion
    /// write failure is logged and does not fail the save.
    pub fn save(&self, name: &str, profile: &GameProfile) -> Result<(), ProfileStoreError> {
        self.save_without_companion(name, profile)?;
        self.write_companion(name, profile);
        Ok(())
    }

    /// Persists `profile` as a new profile named `name` and writes its MangoHud companion
    /// config, never replacing anything already at `<name>.toml`.
    ///
    /// The file is published with a no-replace rename, so a profile (or any other entry, a
    /// dangling symlink included) created by another process after a caller's existence check
    /// is left untouched.
    ///
    /// # Errors
    /// - `ProfileStoreError::InvalidName` if `name` is not a valid profile name.
    /// - `ProfileStoreError::AlreadyExists` if anything occupies `<name>.toml` at publication.
    /// - `ProfileStoreError::Io` or `ProfileStoreError::TomlSer` on write failure.
    pub fn save_new(&self, name: &str, profile: &GameProfile) -> Result<(), ProfileStoreError> {
        let name = validate_name(name)?;
        let path = self.profile_path(&name)?;
        fs::create_dir_all(&self.base_path)?;
        let bytes = toml::to_string_pretty(&profile.storage_profile())?;
        #[cfg(test)]
        super::publish_hook::run(&path);
        match crate::fs_util::write_atomic_regular_file(&path, bytes.as_bytes(), false) {
            Ok(()) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::AlreadyExists
                    || (error.kind() == std::io::ErrorKind::InvalidInput
                        && self.name_taken(&name)) =>
            {
                return Err(ProfileStoreError::AlreadyExists(name));
            }
            Err(error) => return Err(error.into()),
        }
        self.write_companion(&name, profile);
        Ok(())
    }

    /// Writes the MangoHud companion config for `name`; a failure is logged, not returned.
    fn write_companion(&self, name: &str, profile: &GameProfile) {
        if let Err(err) =
            mangohud::write_mangohud_conf(&self.base_path, name, &profile.launch.mangohud)
        {
            tracing::warn!(
                profile = name,
                error = %err,
                "failed to write MangoHud companion config; profile save succeeded"
            );
        }
    }

    /// Serializes the storage form of `profile` as pretty TOML and writes it atomically, without
    /// touching the MangoHud companion config.
    pub fn save_without_companion(
        &self,
        name: &str,
        profile: &GameProfile,
    ) -> Result<(), ProfileStoreError> {
        let path = self.profile_path(name)?;
        fs::create_dir_all(&self.base_path)?;
        let storage_profile = profile.storage_profile();
        let command_argument_count = storage_profile
            .launch
            .command_arguments
            .enabled_argument_ids
            .len()
            + storage_profile.launch.command_arguments.custom_args.len();
        tracing::debug!(
            profile = name,
            command_argument_count,
            path = %path.display(),
            "profile_store: full save"
        );
        crate::fs_util::write_atomic(&path, toml::to_string_pretty(&storage_profile)?.as_bytes())?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<String>, ProfileStoreError> {
        fs::create_dir_all(&self.base_path)?;

        let mut names = Vec::new();
        for entry in fs::read_dir(&self.base_path)? {
            let entry = entry?;
            let path = entry.path();

            if path.extension().and_then(|value| value.to_str()) != Some("toml") {
                continue;
            }

            if let Some(name) = path.file_stem().and_then(|value| value.to_str()) {
                names.push(name.to_string());
            }
        }

        names.sort_unstable();
        Ok(names)
    }

    pub fn delete(&self, name: &str) -> Result<(), ProfileStoreError> {
        let path = self.profile_path(name)?;
        if !path.exists() {
            return Err(ProfileStoreError::NotFound(path));
        }

        fs::remove_file(path)?;

        let mangohud_path = mangohud::mangohud_conf_path(&self.base_path, name);
        if mangohud_path.exists() {
            if let Err(err) = fs::remove_file(&mangohud_path) {
                tracing::warn!(
                    profile = name,
                    path = %mangohud_path.display(),
                    error = %err,
                    "failed to remove MangoHud companion config"
                );
            }
        }

        Ok(())
    }

    pub fn rename(&self, old_name: &str, new_name: &str) -> Result<(), ProfileStoreError> {
        let old_name = validate_name(old_name)?;
        let new_name = validate_name(new_name)?;
        let old_path = self.profile_path(&old_name)?;
        let new_path = self.profile_path(&new_name)?;
        if !old_path.exists() {
            return Err(ProfileStoreError::NotFound(old_path));
        }
        if old_name == new_name {
            return Ok(()); // no-op
        }
        if new_path.exists() {
            return Err(ProfileStoreError::AlreadyExists(new_name.to_string()));
        }
        fs::rename(&old_path, &new_path)?;

        let old_mangohud = mangohud::mangohud_conf_path(&self.base_path, &old_name);
        if old_mangohud.exists() {
            let new_mangohud = mangohud::mangohud_conf_path(&self.base_path, &new_name);
            if let Err(err) = fs::rename(&old_mangohud, &new_mangohud) {
                tracing::warn!(
                    old_profile = old_name,
                    new_profile = new_name,
                    error = %err,
                    "failed to rename MangoHud companion config; attempting copy fallback"
                );
                if let Err(copy_err) = fs::copy(&old_mangohud, &new_mangohud) {
                    tracing::warn!(
                        old_profile = old_name,
                        new_profile = new_name,
                        error = %copy_err,
                        "failed to copy MangoHud companion config during rename fallback"
                    );
                } else if let Err(remove_err) = fs::remove_file(&old_mangohud) {
                    tracing::warn!(
                        old_profile = old_name,
                        new_profile = new_name,
                        error = %remove_err,
                        "failed to remove old MangoHud companion config after copy fallback"
                    );
                }
            }
        }

        Ok(())
    }

    /// Converts already-read legacy `.profile` `content` and saves it as
    /// `name`. The caller reads the file (so it can refuse symlinks and
    /// oversized files on one open handle).
    ///
    /// # Errors
    /// - `ProfileStoreError::InvalidName` if `name` is not a valid profile name.
    /// - `ProfileStoreError::AlreadyExists` if a profile of that name exists, also one
    ///   another process creates before the file is published; it is left untouched
    ///   (import never overwrites).
    /// - `ProfileStoreError::Io` or `ProfileStoreError::TomlSer` on write failure.
    pub fn import_legacy_content(
        &self,
        name: &str,
        content: &str,
    ) -> Result<GameProfile, ProfileStoreError> {
        let profile_name = validate_name(name)?;
        if self.name_taken(&profile_name) {
            return Err(ProfileStoreError::AlreadyExists(profile_name));
        }
        let profile = GameProfile::from(legacy::parse(content));
        self.save_new(&profile_name, &profile)?;
        Ok(profile)
    }

    /// Duplicates an existing profile under a new, unique copy name.
    ///
    /// Loads the source profile, generates a collision-free name via
    /// `generate_unique_copy_name`, and saves the cloned `GameProfile` to disk.
    /// The source profile is never modified.
    ///
    /// # Safety constraints
    /// - The generated name is always validated through [`validate_name`] before saving,
    ///   preventing path traversal or filesystem-unsafe characters.
    /// - `save()` will overwrite an existing file if one exists at the target path, but
    ///   `generate_unique_copy_name` ensures the name is not already present in the store,
    ///   so overwrites cannot occur under normal operation.
    ///
    /// # Errors
    /// - `ProfileStoreError::InvalidName` if `source_name` fails validation.
    /// - `ProfileStoreError::NotFound` if no profile file exists for `source_name`.
    /// - `ProfileStoreError::Io` or `ProfileStoreError::TomlSer` on filesystem/serialization failure.
    pub fn duplicate(
        &self,
        source_name: &str,
    ) -> Result<DuplicateProfileResult, ProfileStoreError> {
        let source_name = validate_name(source_name)?;
        let profile = self.load(&source_name)?;
        let new_name = self.unique_copy_name_for_validated(&source_name)?;
        self.save(&new_name, &profile)?;
        Ok(DuplicateProfileResult {
            name: new_name,
            profile,
        })
    }

    fn unique_copy_name_for_validated(
        &self,
        source_name: &str,
    ) -> Result<String, ProfileStoreError> {
        let existing_names = self.list()?;
        Self::generate_unique_copy_name(source_name, &existing_names)
    }

    /// Generates a unique copy name that does not collide with any existing profile.
    ///
    /// # Algorithm
    /// 1. Strip any existing `(Copy)` or `(Copy N)` suffix from `source_name` via
    ///    [`strip_copy_suffix`] to recover the original base name. If stripping produces
    ///    an empty string (e.g. source is literally `"(Copy)"`), the full source name is
    ///    used as the base to guarantee a non-empty result.
    /// 2. Try `"{base} (Copy)"` first.
    /// 3. If that collides, iterate `"{base} (Copy 2)"` through `"{base} (Copy 1000)"`.
    /// 4. If all 1000 candidates collide, return `InvalidName`.
    ///
    /// This means duplicating `"MyGame (Copy)"` produces `"MyGame (Copy 2)"` rather than
    /// `"MyGame (Copy) (Copy)"`, keeping names clean across repeated duplications.
    fn generate_unique_copy_name(
        source_name: &str,
        existing_names: &[String],
    ) -> Result<String, ProfileStoreError> {
        let stripped_base = strip_copy_suffix(source_name);
        let base = if stripped_base.is_empty() {
            source_name.trim()
        } else {
            stripped_base
        };
        let candidate = format!("{base} (Copy)");
        if !existing_names.iter().any(|n| n == &candidate) {
            return validate_name(&candidate);
        }

        for i in 2..=1000 {
            let candidate = format!("{base} (Copy {i})");
            if !existing_names.iter().any(|n| n == &candidate) {
                return validate_name(&candidate);
            }
        }

        Err(ProfileStoreError::InvalidName(format!(
            "cannot generate unique copy name for '{source_name}'"
        )))
    }

    /// Validates a profile name with the store's file-name rules (rejects empty, `.`/`..`,
    /// the anonymous-launch sentinel, control characters, path separators and
    /// Windows-reserved characters) and returns the trimmed name.
    pub fn validate_profile_name(name: &str) -> Result<String, ProfileStoreError> {
        validate_name(name)
    }

    pub(crate) fn profile_path(&self, name: &str) -> Result<PathBuf, ProfileStoreError> {
        let validated_name = validate_name(name)?;
        Ok(self.base_path.join(format!("{validated_name}.toml")))
    }

    /// Returns whether a profile TOML already exists for `name` (follows symlinks).
    pub fn profile_exists(&self, name: &str) -> bool {
        match self.profile_path(name) {
            Ok(path) => path.exists(),
            Err(_) => false,
        }
    }

    /// Returns whether anything occupies `<name>.toml`, including a dangling symlink, so a
    /// create-only write (import) never replaces it. Invalid names count as not taken; the
    /// subsequent save rejects them.
    pub(crate) fn name_taken(&self, name: &str) -> bool {
        self.profile_path(name)
            .is_ok_and(|path| fs::symlink_metadata(path).is_ok())
    }

    /// Returns the validated `base` when nothing occupies it ([`name_taken`](Self::name_taken)),
    /// else the first free `<base>-2` … `<base>-<max_suffix>`; `None` when all are taken.
    ///
    /// # Errors
    /// `ProfileStoreError::InvalidName` if `base` or a suffixed candidate is not a valid name.
    pub(crate) fn first_free_name(
        &self,
        base: &str,
        max_suffix: u32,
    ) -> Result<Option<String>, ProfileStoreError> {
        let base = validate_name(base)?;
        if !self.name_taken(&base) {
            return Ok(Some(base));
        }
        for suffix in 2..=max_suffix {
            let candidate = validate_name(&format!("{base}-{suffix}"))?;
            if !self.name_taken(&candidate) {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    }
}
