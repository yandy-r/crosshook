//! The host home a launcher export targets, derived from the Steam client
//! install path the way Classic does (`deriveTargetHomePath`).

/// The home directory holding `steam_client_install_path` when it ends in
/// `/.local/share/Steam` or `/.steam/root` (backslashes read as `/`), else
/// `""`. An empty home lets core fall back to `$HOME`, as in Classic.
pub fn derive_target_home_path(steam_client_install_path: &str) -> String {
    let normalized = steam_client_install_path.trim().replace('\\', "/");
    ["/.local/share/Steam", "/.steam/root"]
        .iter()
        .find_map(|suffix| normalized.strip_suffix(suffix))
        .map(str::to_owned)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::derive_target_home_path;

    #[test]
    fn strips_the_steam_suffixes_like_classic() {
        assert_eq!(
            derive_target_home_path(" /home/u/.local/share/Steam "),
            "/home/u"
        );
        assert_eq!(derive_target_home_path("/home/u/.steam/root"), "/home/u");
        assert_eq!(
            derive_target_home_path("\\home\\u\\.steam\\root"),
            "/home/u"
        );
        assert_eq!(derive_target_home_path("/opt/steam"), "");
        assert_eq!(derive_target_home_path(""), "");
    }
}
