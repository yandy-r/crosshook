//! Steam compatdata path helpers: the Steam client install root a compatdata
//! path belongs to, and whether a prefix lives in Steam's compatdata.
//!
//! Profiles store `steam.compatdata_path` (`<steam root>/steamapps/compatdata/<app id>`),
//! not the Steam client install path, so callers recover the root from it.

use std::path::Path;

const STEAM_COMPATDATA_MARKER: &str = "/steamapps/compatdata/";

/// Returns the Steam client root that owns `compatdata_path`, or an empty string when
/// the path does not contain `/steamapps/compatdata/`.
///
/// Surrounding whitespace is trimmed and `\` separators are normalized to `/` first.
#[must_use]
pub fn steam_client_install_path_from_compatdata(compatdata_path: &str) -> String {
    compatdata_path
        .trim()
        .replace('\\', "/")
        .split_once(STEAM_COMPATDATA_MARKER)
        .map(|(steam_root, _)| steam_root.to_string())
        .unwrap_or_default()
}

/// `true` for a Steam-managed prefix: `<…>/compatdata/<id>` or
/// `<…>/compatdata/<id>/pfx`. Path-only; the filesystem is not read.
#[must_use]
pub fn is_steam_compatdata_prefix(prefix: &Path) -> bool {
    let compat_dir = if prefix.file_name().and_then(|name| name.to_str()) == Some("pfx") {
        prefix.parent()
    } else {
        Some(prefix)
    };
    compat_dir
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        == Some("compatdata")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{is_steam_compatdata_prefix, steam_client_install_path_from_compatdata};

    #[test]
    fn recognises_compatdata_roots_and_their_pfx() {
        for path in [
            "/s/steamapps/compatdata/2322010",
            "/s/steamapps/compatdata/2322010/pfx",
        ] {
            assert!(is_steam_compatdata_prefix(Path::new(path)), "{path}");
        }
        for path in [
            "/s/steamapps/compatdata",
            "/home/u/Games/prefixes/game",
            "/home/u/Games/prefixes/game/pfx",
            "",
        ] {
            assert!(!is_steam_compatdata_prefix(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn derives_root_before_compatdata_marker() {
        assert_eq!(
            steam_client_install_path_from_compatdata(
                "  /home/user/.local/share/Steam/steamapps/compatdata/1245620  "
            ),
            "/home/user/.local/share/Steam"
        );
    }

    #[test]
    fn normalizes_backslash_separators() {
        assert_eq!(
            steam_client_install_path_from_compatdata(
                r"\home\user\.steam\root\steamapps\compatdata\42"
            ),
            "/home/user/.steam/root"
        );
    }

    #[test]
    fn returns_empty_without_marker() {
        assert_eq!(steam_client_install_path_from_compatdata(""), "");
        assert_eq!(
            steam_client_install_path_from_compatdata("/prefixes/alpha/pfx"),
            ""
        );
    }
}
