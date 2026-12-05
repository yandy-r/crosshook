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
//! A recorded value is set even after `env_clear()` (std offers no stable way
//! to see that). The native supervised-job commands that clear their
//! environment (install, update, run-executable, prefix dependencies;
//! YAN-1757) therefore still get the user's own original value of a recorded
//! variable: it is the user's session value, not one CrossHook set.
//!
//! The restore runs at the spawn points, not in the `host_command*` builders,
//! because builders' callers keep adding env after construction. A new spawn
//! path for a child that may load a GPU driver (games, Wine, installers,
//! helper scripts, anything that can open a window) must call it too; pure
//! probes (`which`, `ps`, `--version`, `lspci`) need not.
//! Under Flatpak, restoring values on the `flatpak-spawn --clear-env` proxy
//! does not change the host child's environment. The game and trainer launch
//! maps explicitly read the user's Mesa adapter selectors through
//! [`user_var_os`] before constructing the host command. Nothing is installed
//! in Classic or the CLI, where the restore is a no-op.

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

/// The user's own value of `key`: the recorded original when the UI shell
/// changed it on this process, else the process environment. Diagnostics read
/// through this so CrossHook's renderer mapping is not reported as an export.
pub fn user_var_os(key: &str) -> Option<OsString> {
    INSTALLED
        .get()
        .and_then(|restore| {
            restore
                .originals()
                .find(|(known, _)| *known == key)
                .map(|(_, original)| original.map(OsStr::to_os_string))
        })
        .unwrap_or_else(|| std::env::var_os(key))
}

/// Applies the installed record to `command`; a no-op when none is installed.
/// Every shared spawn path calls this (or [`restore_inherited_std_env`]) after
/// the command is fully built, right before spawning.
pub fn restore_inherited_env(command: &mut Command) {
    if let Some(restore) = INSTALLED.get() {
        restore.apply(command);
    }
}

/// [`restore_inherited_env`] for a synchronous [`std::process::Command`].
pub fn restore_inherited_std_env(command: &mut StdCommand) {
    if let Some(restore) = INSTALLED.get() {
        restore.apply_std(command);
    }
}

/// A process-wide record for tests of the shared spawn paths. The probe key is
/// never set in the test process, so a child sees [`test_probe::VALUE`] only
/// when its spawn path applied the restore.
#[cfg(test)]
pub(crate) mod test_probe {
    use super::{install, InheritedEnvRestore};
    use std::ffi::OsString;

    pub(crate) const KEY: &str = "CROSSHOOK_TEST_INHERITED_ENV_PROBE";
    pub(crate) const VALUE: &str = "restored-by-the-spawn-path";

    /// Installs the probe record; idempotent across tests in one binary.
    pub(crate) fn install_probe() {
        let mut restore = InheritedEnvRestore::new();
        restore.record(KEY, Some(OsString::from(VALUE)));
        let _ = install(restore);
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
    fn user_var_os_prefers_the_recorded_original() {
        test_probe::install_probe();
        // Never set in the process; the record holds the user's value.
        assert_eq!(
            user_var_os(test_probe::KEY).as_deref(),
            Some(OsStr::new(test_probe::VALUE))
        );
        // Unrecorded keys read the process environment.
        assert_eq!(user_var_os("CROSSHOOK_TEST_UNRECORDED_KEY_NEVER_SET"), None);
    }

    #[test]
    fn an_empty_record_changes_nothing() {
        let mut command = StdCommand::new("game");
        InheritedEnvRestore::new().apply_std(&mut command);
        assert!(envs(&command).is_empty());
    }
}
