//! Recognizes Steam tools (Proton, Steam Linux Runtime, redistributables) that
//! have app manifests but are not games.

/// App IDs of Valve tools that ship as Steam apps.
#[rustfmt::skip]
const STEAM_TOOL_APP_IDS: &[&str] = &[
    "228980", // Steamworks Common Redistributables
    "1070560", // Steam Linux Runtime 1.0 (scout)
    "1391110", // Steam Linux Runtime 2.0 (soldier)
    "1628350", // Steam Linux Runtime 3.0 (sniper)
    "4183110", // Steam Linux Runtime 4.0
    "1493710", // Proton Experimental
    "2180100", // Proton Hotfix
    "1161040", // Proton BattlEye Runtime
    "1826330", // Proton EasyAntiCheat Runtime
    "250820", // SteamVR
    "858280", // Proton 3.7
    "930400", // Proton 3.7 Beta
    "961940", // Proton 3.16
    "996510", // Proton 3.16 Beta
    "1054830", // Proton 4.2
    "1113280", // Proton 4.11
    "1245040", // Proton 5.0
    "1420170", // Proton 5.13
    "1580130", // Proton 6.3
    "1887720", // Proton 7.0
    "2348590", // Proton 8.0
    "2805730", // Proton 9.0
    "3658110", // Proton 10.0
];

const TOOL_NAME_PREFIXES: &[&str] = &[
    "proton ",
    "steam linux runtime",
    "steamworks common redistributables",
];

const TOOL_NAMES: &[&str] = &["proton experimental", "proton hotfix"];

/// Returns true when the app is a Steam tool rather than a game.
pub(super) fn is_steam_tool(app_id: &str, name: &str) -> bool {
    if STEAM_TOOL_APP_IDS.contains(&app_id.trim()) {
        return true;
    }

    let name = name.trim().to_lowercase();
    TOOL_NAMES.contains(&name.as_str())
        || TOOL_NAME_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_tool_app_ids_are_tools_regardless_of_name() {
        for app_id in STEAM_TOOL_APP_IDS {
            assert!(is_steam_tool(app_id, "Anything"), "{app_id}");
        }
        assert!(is_steam_tool("228980", ""));
    }

    #[test]
    fn tool_names_are_tools_case_insensitively() {
        for name in [
            "Proton 9.0",
            "proton 9.0 (beta)",
            "PROTON EXPERIMENTAL",
            "Proton Hotfix",
            "Steam Linux Runtime 3.0 (sniper)",
            "Steamworks Common Redistributables",
        ] {
            assert!(is_steam_tool("999999999", name), "{name}");
        }
    }

    #[test]
    fn games_are_not_tools() {
        assert!(!is_steam_tool("1245620", "ELDEN RING"));
        assert!(!is_steam_tool("440", "Protonmail Simulator"));
        assert!(!is_steam_tool("570", "Proton"));
    }
}
