//! Variables this process changed on itself that its children must not
//! inherit (YAN-2521).
//!
//! A UI shell may set loader variables on its own process before any thread
//! starts (the native UI's renderer override sets `VK_ICD_FILENAMES`,
//! `LIBGL_ALWAYS_SOFTWARE`, …). Natively spawned children inherit the parent
//! environment, so a game launched from a UI running on llvmpipe would run
//! without a GPU driver. The shell records, for each variable it changed, the
//! value the user had before ([`InheritedEnvRestore`]), installs that record
//! once ([`install`]), and every shared spawn path calls
//! [`restore_inherited_env`] (or the `std` variant) right before spawning:
//! each recorded variable gets the user's original value back, or is removed
//! when the user had none.
//!
//! A variable the command sets or removes explicitly is left alone, so profile
//! `custom_env_vars`, optimization env and builder-provided values still win.
//! Under Flatpak the spawned program is `flatpak-spawn --clear-env`, whose
//! host child never sees these variables; restoring them on the proxy is
//! harmless. Nothing is installed in Classic or the CLI, where the restore is
//! a no-op.

use std::ffi::{OsStr, OsString};
use std::process::Command as StdCommand;
use std::sync::OnceLock;

use tokio::process::Command;

/// For each variable the process changed on itself, the value the user had
/// before the change (`None`: it was unset).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InheritedEnvRestore {
    originals: Vec<(String, Option<OsString>)>,
}

impl InheritedEnvRestore {
    /// An empty record: restores nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `key` had `original` before the process changed it. The
    /// first record for a key wins, since later changes start from a value
    /// the process set itself.
    pub fn record(&mut self, key: &str, original: Option<OsString>) {
        if !self.originals.iter().any(|(known, _)| known == key) {
            self.originals.push((key.to_owned(), original));
        }
    }

    /// Whether nothing is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.originals.is_empty()
    }

    /// The recorded `(key, original)` pairs, in record order.
    pub fn originals(&self) -> impl Iterator<Item = (&str, Option<&OsStr>)> {
        self.originals
            .iter()
            .map(|(key, original)| (key.as_str(), original.as_deref()))
    }

    /// Restores every recorded variable on `command` unless the command
    /// already sets or removes it explicitly.
    pub fn apply(&self, command: &mut Command) {
        for (key, original) in self.pending(command.as_std()) {
            match original {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
    }

    /// [`Self::apply`] for a synchronous [`std::process::Command`].
    pub fn apply_std(&self, command: &mut StdCommand) {
        for (key, original) in self.pending(command) {
            match original {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
    }

    /// Recorded variables the command does not set or remove explicitly.
    fn pending(&self, command: &StdCommand) -> Vec<(&str, Option<&OsStr>)> {
        let explicit: Vec<&OsStr> = command.get_envs().map(|(key, _)| key).collect();
        self.originals()
            .filter(|(key, _)| !explicit.contains(&OsStr::new(key)))
            .collect()
    }
}

static INSTALLED: OnceLock<InheritedEnvRestore> = OnceLock::new();

/// Installs the process-wide record. Call once, from the UI shell, right after
/// it changed its own environment and before anything spawns.
///
/// # Errors
/// Returns the rejected record when one is already installed.
pub fn install(restore: InheritedEnvRestore) -> Result<(), InheritedEnvRestore> {
    INSTALLED.set(restore)
}

/// The installed record, if any.
#[must_use]
pub fn installed() -> Option<&'static InheritedEnvRestore> {
    INSTALLED.get()
}

/// Applies the installed record to `command`; a no-op when none is installed.
/// Every shared spawn path calls this (or [`restore_inherited_std_env`]) after
/// the command is fully built, right before spawning.
pub fn restore_inherited_env(command: &mut Command) {
    if let Some(restore) = installed() {
        restore.apply(command);
    }
}

/// [`restore_inherited_env`] for a synchronous [`std::process::Command`].
pub fn restore_inherited_std_env(command: &mut StdCommand) {
    if let Some(restore) = installed() {
        restore.apply_std(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envs(command: &StdCommand) -> Vec<(String, Option<String>)> {
        command
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect()
    }

    fn value(command: &StdCommand, key: &str) -> Option<Option<String>> {
        envs(command)
            .into_iter()
            .find(|(known, _)| known == key)
            .map(|(_, value)| value)
    }

    fn llvmpipe_over_user_icd() -> InheritedEnvRestore {
        let mut restore = InheritedEnvRestore::new();
        restore.record("VK_ICD_FILENAMES", Some(OsString::from("/user/icd.json")));
        restore.record("LIBGL_ALWAYS_SOFTWARE", None);
        restore
    }

    #[test]
    fn removes_variables_the_user_never_had_and_restores_the_ones_they_did() {
        let mut command = StdCommand::new("game");
        llvmpipe_over_user_icd().apply_std(&mut command);
        assert_eq!(
            value(&command, "VK_ICD_FILENAMES"),
            Some(Some("/user/icd.json".to_owned()))
        );
        assert_eq!(value(&command, "LIBGL_ALWAYS_SOFTWARE"), Some(None));
    }

    #[test]
    fn explicit_command_values_win() {
        let mut command = StdCommand::new("game");
        command
            .env("VK_ICD_FILENAMES", "/profile/icd.json")
            .env_remove("LIBGL_ALWAYS_SOFTWARE");
        llvmpipe_over_user_icd().apply_std(&mut command);
        assert_eq!(
            value(&command, "VK_ICD_FILENAMES"),
            Some(Some("/profile/icd.json".to_owned()))
        );
        assert_eq!(value(&command, "LIBGL_ALWAYS_SOFTWARE"), Some(None));
    }

    #[test]
    fn first_record_for_a_key_wins() {
        let mut restore = InheritedEnvRestore::new();
        restore.record("ZED_DEVICE_ID", Some(OsString::from("0x1234")));
        restore.record("ZED_DEVICE_ID", None);
        assert_eq!(
            restore.originals().collect::<Vec<_>>(),
            [("ZED_DEVICE_ID", Some(OsStr::new("0x1234")))]
        );
    }

    #[test]
    fn tokio_commands_get_the_same_restore() {
        let mut command = Command::new("game");
        command.env("LIBGL_ALWAYS_SOFTWARE", "0");
        llvmpipe_over_user_icd().apply(&mut command);
        assert_eq!(
            value(command.as_std(), "VK_ICD_FILENAMES"),
            Some(Some("/user/icd.json".to_owned()))
        );
        assert_eq!(
            value(command.as_std(), "LIBGL_ALWAYS_SOFTWARE"),
            Some(Some("0".to_owned()))
        );
    }

    #[test]
    fn an_empty_record_changes_nothing() {
        let mut command = StdCommand::new("game");
        InheritedEnvRestore::new().apply_std(&mut command);
        assert!(envs(&command).is_empty());
    }
}
