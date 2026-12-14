use std::env;
use std::ffi::OsString;
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::{Mutex, OnceLock};

use crate::platform;

use super::super::runtime_helpers::DEFAULT_HOST_PATH;

pub fn is_command_available(binary: &str) -> bool {
    #[cfg(test)]
    {
        let guard = test_command_search_path()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(search_path) = guard.as_ref() {
            return platform::is_executable_file_sync(&search_path.join(binary));
        }
    }

    if platform::is_flatpak() {
        return platform::host_command_exists(binary);
    }

    let path_value = env::var_os("PATH").unwrap_or_else(|| OsString::from(DEFAULT_HOST_PATH));

    env::split_paths(&path_value)
        .any(|directory| platform::is_executable_file_sync(&directory.join(binary)))
}

#[cfg(test)]
fn test_command_search_path() -> &'static Mutex<Option<PathBuf>> {
    static SEARCH_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    SEARCH_PATH.get_or_init(|| Mutex::new(None))
}

#[cfg(test)]
pub(crate) fn swap_test_command_search_path(next: Option<PathBuf>) -> Option<PathBuf> {
    let mut guard = test_command_search_path()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::replace(&mut *guard, next)
}

/// In test mode, check if the test command search path is active and probe for `umu-run`.
///
/// Returns `Some(Some(path))` if found under test path, `Some(None)` if test path active but
/// umu-run absent, and `None` if no test path override is active (caller uses real PATH).
#[cfg(test)]
pub(crate) fn resolve_umu_run_path_for_test() -> Option<Option<String>> {
    let guard = test_command_search_path()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let search_path = guard.as_ref()?;
    let candidate = search_path.join("umu-run");
    Some(if platform::is_executable_file_sync(&candidate) {
        Some(candidate.to_string_lossy().into_owned())
    } else {
        None
    })
}
