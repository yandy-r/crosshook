//! Health-check path probes: the shared sandbox-or-host view in
//! [`crate::platform`] (see `platform/host_view.rs`), plus display formatting.

use crate::platform::normalize_flatpak_host_path;
pub(super) use crate::platform::{
    path_exists_visible_or_host, path_is_dir_visible_or_host, path_is_executable_visible_or_host,
    path_is_file_visible_or_host,
};

pub(super) fn display_path(raw_path: &str) -> String {
    let original = raw_path.trim();
    if !original.is_empty() {
        return original.to_string();
    }
    normalize_flatpak_host_path(raw_path).trim().to_string()
}
