use std::path::Path;

use crate::platform::{
    host_command_exists, normalize_flatpak_host_path, normalized_path_is_executable_file_on_host,
};

use super::models::{BinaryDetectionResult, PrefixDepsTool};

/// Return the binary name when it resolves on PATH.
fn resolve_binary_on_path(name: &str) -> Option<String> {
    host_command_exists(name).then(|| name.to_string())
}

/// Detect the best available winetricks/protontricks binary.
///
/// Priority: (1) settings override path if non-empty and executable,
/// (2) `winetricks` on PATH, (3) `protontricks` on PATH.
pub fn detect_binary(settings_path: &str) -> BinaryDetectionResult {
    detect_binary_with(
        settings_path,
        crate::platform::is_flatpak(),
        normalized_path_is_executable_file_on_host,
        host_command_exists,
    )
}

fn detect_binary_with(
    settings_path: &str,
    flatpak: bool,
    path_is_executable: impl Fn(&str) -> bool,
    command_exists: impl Fn(&str) -> bool,
) -> BinaryDetectionResult {
    // Priority 1: Settings override
    if !settings_path.is_empty() {
        let normalized_settings_path = normalize_flatpak_host_path(settings_path);
        let p = Path::new(&normalized_settings_path);
        if path_is_executable(&normalized_settings_path) {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "winetricks".to_string());
            let tool_type = if name.contains("protontricks") {
                PrefixDepsTool::Protontricks
            } else {
                PrefixDepsTool::Winetricks
            };
            return BinaryDetectionResult {
                found: true,
                binary_path: Some(normalized_settings_path),
                binary_name: name,
                tool_type: Some(tool_type),
                source: "settings".to_string(),
            };
        }
    }

    // Priority 2: winetricks on PATH
    if command_exists("winetricks") {
        return BinaryDetectionResult {
            found: true,
            binary_path: Some("winetricks".to_string()),
            binary_name: "winetricks".to_string(),
            tool_type: Some(PrefixDepsTool::Winetricks),
            source: if flatpak {
                "host_path".to_string()
            } else {
                "path".to_string()
            },
        };
    }

    // Priority 3: protontricks on PATH
    if command_exists("protontricks") {
        return BinaryDetectionResult {
            found: true,
            binary_path: Some("protontricks".to_string()),
            binary_name: "protontricks".to_string(),
            tool_type: Some(PrefixDepsTool::Protontricks),
            source: if flatpak {
                "host_path".to_string()
            } else {
                "path".to_string()
            },
        };
    }

    BinaryDetectionResult {
        found: false,
        binary_path: None,
        binary_name: String::new(),
        tool_type: None,
        source: "not_found".to_string(),
    }
}

/// Resolve winetricks binary on PATH.
pub fn resolve_winetricks_path() -> Option<String> {
    resolve_binary_on_path("winetricks")
}

/// Resolve protontricks binary on PATH.
pub fn resolve_protontricks_path() -> Option<String> {
    resolve_binary_on_path("protontricks")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::command_exists_on_search_path;
    use crate::test_support::make_fake_binary;
    use std::ffi::OsStr;
    use tempfile::tempdir;

    /// Native detection over `search_path` instead of the process `PATH`,
    /// so these tests never mutate the process environment (YAN-3283).
    fn detect_on(settings_path: &str, search_path: &OsStr) -> BinaryDetectionResult {
        detect_binary_with(
            settings_path,
            false,
            normalized_path_is_executable_file_on_host,
            |name| command_exists_on_search_path(name, search_path),
        )
    }

    #[test]
    fn detect_binary_returns_not_found_when_no_tool_on_path() {
        let result = detect_on("", OsStr::new(""));
        assert!(!result.found);
        assert!(result.binary_path.is_none());
        assert_eq!(result.source, "not_found");
    }

    #[test]
    fn detect_binary_prefers_settings_override() {
        let tmp = tempdir().unwrap();
        let exe = make_fake_binary(tmp.path(), "my-winetricks", "#!/bin/sh\n");
        let result = detect_on(&exe, tmp.path().as_os_str());
        assert!(result.found);
        assert_eq!(result.source, "settings");
        assert_eq!(result.binary_name, "my-winetricks");
    }

    #[test]
    fn detect_binary_finds_winetricks_on_path() {
        let tmp = tempdir().unwrap();
        make_fake_binary(tmp.path(), "winetricks", "#!/bin/sh\n");
        let result = detect_on("", tmp.path().as_os_str());
        assert!(result.found);
        assert_eq!(result.binary_name, "winetricks");
        assert_eq!(result.source, "path");
    }

    #[test]
    fn detect_binary_falls_back_to_protontricks() {
        let tmp = tempdir().unwrap();
        make_fake_binary(tmp.path(), "protontricks", "#!/bin/sh\n");
        let result = detect_on("", tmp.path().as_os_str());
        assert!(result.found);
        assert_eq!(result.binary_name, "protontricks");
        assert_eq!(result.source, "path");
    }

    #[test]
    fn detect_binary_uses_host_lookup_inside_flatpak() {
        let result = detect_binary_with("", true, |_| false, |name| name == "winetricks");

        assert!(result.found);
        assert_eq!(result.binary_path.as_deref(), Some("winetricks"));
        assert_eq!(result.tool_type, Some(PrefixDepsTool::Winetricks));
        assert_eq!(result.source, "host_path");
    }
}
