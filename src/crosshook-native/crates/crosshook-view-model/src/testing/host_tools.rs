//! The Host Tools parity fixture: eight tool rows and five capability tiles,
//! with Classic's expected results recorded in the parity checklist
//! (`docs/internal/native-parity/host-tools.md`). Two rows are user-override
//! tools, so the Required group and the Runtime category are exercised;
//! `steam_runtime`'s category has surrounding spaces and a capital letter.

use crate::host_tools::{CapabilityState, CapabilityTile, HostToolsSnapshot, InstallHint};
use crate::onboarding::HostToolRow;

fn row(
    tool_id: &str,
    display_name: &str,
    category: &str,
    available: bool,
    required: bool,
    docs: Option<&str>,
) -> HostToolRow {
    HostToolRow {
        tool_id: tool_id.to_owned(),
        display_name: display_name.to_owned(),
        category: category.to_owned(),
        is_available: available,
        is_required: required,
        install_distro_family: None,
        install_command: None,
        alternatives: None,
        docs_url: docs.map(str::to_owned),
    }
}

fn guided(
    mut tool: HostToolRow,
    family: &str,
    command: Option<&str>,
    alternatives: Option<&str>,
) -> HostToolRow {
    tool.install_distro_family = Some(family.to_owned());
    tool.install_command = command.map(str::to_owned);
    tool.alternatives = alternatives.map(str::to_owned);
    tool
}

/// The eight fixture rows, in snapshot order.
#[must_use]
pub fn tools() -> Vec<HostToolRow> {
    vec![
        row(
            "gamescope",
            "Gamescope",
            "performance",
            true,
            false,
            Some("https://github.com/ValveSoftware/gamescope"),
        ),
        guided(
            row(
                "mangohud",
                "MangoHud",
                "overlay",
                false,
                false,
                Some("https://github.com/flightlessmango/MangoHud"),
            ),
            "Arch",
            Some("sudo pacman -S mangohud"),
            None,
        ),
        row(
            "gamemode",
            "GameMode",
            "performance",
            true,
            false,
            Some("https://github.com/FeralInteractive/gamemode"),
        ),
        guided(
            row(
                "winetricks",
                "Winetricks",
                "prefix_tools",
                false,
                false,
                Some("https://github.com/Winetricks/winetricks"),
            ),
            "Arch",
            Some("sudo pacman -S winetricks"),
            None,
        ),
        row(
            "protontricks",
            "Protontricks",
            "prefix_tools",
            true,
            false,
            Some("https://github.com/Matoking/protontricks"),
        ),
        row(
            "wine_wayland",
            "Wine (Wayland driver support)",
            "compatibility",
            false,
            false,
            Some("https://wiki.winehq.org/"),
        ),
        guided(
            row(
                "steam_runtime",
                "Steam Runtime",
                " Runtime ",
                false,
                true,
                None,
            ),
            "Unknown",
            None,
            Some("Install Steam from your distribution's repositories."),
        ),
        row(
            "vulkan_info",
            "vulkaninfo",
            "compatibility",
            true,
            true,
            Some("https://vulkan.lunarg.com/"),
        ),
    ]
}

fn tile(
    id: &str,
    label: &str,
    state: CapabilityState,
    required: (usize, usize),
    optional: (usize, usize),
    hint: Option<&str>,
    docs: Option<&str>,
) -> CapabilityTile {
    CapabilityTile {
        id: id.to_owned(),
        label: label.to_owned(),
        state,
        rationale: (state != CapabilityState::Available)
            .then(|| format!("{label} is {} on the host.", state.label().to_lowercase())),
        required_total: required.0,
        required_missing: required.1,
        optional_total: optional.0,
        optional_missing: optional.1,
        install_hint: hint.map(|command| InstallHint {
            distro_family: "Arch".to_owned(),
            command: command.to_owned(),
        }),
        docs_url: docs.map(str::to_owned),
    }
}

/// The five fixture tiles, in capability-map order.
#[must_use]
pub fn capabilities() -> Vec<CapabilityTile> {
    use CapabilityState::{Available, Degraded, Unavailable};
    vec![
        tile(
            "gamescope",
            "Gamescope",
            Available,
            (1, 0),
            (0, 0),
            None,
            None,
        ),
        tile(
            "mangohud",
            "MangoHud",
            Unavailable,
            (1, 1),
            (0, 0),
            Some("sudo pacman -S mangohud"),
            Some("https://github.com/flightlessmango/MangoHud"),
        ),
        tile(
            "gamemode",
            "GameMode",
            Available,
            (1, 0),
            (0, 0),
            None,
            None,
        ),
        tile(
            "prefix_tools",
            "Prefix tools",
            Degraded,
            (0, 0),
            (2, 1),
            Some("sudo pacman -S winetricks"),
            Some("https://github.com/Winetricks/winetricks"),
        ),
        tile(
            "non_steam_launch",
            "Non-Steam launch",
            Unavailable,
            (1, 1),
            (0, 0),
            Some("sudo pacman -S umu-launcher"),
            Some("https://github.com/Open-Wine-Components/umu-launcher"),
        ),
    ]
}

/// The fixture snapshot: Arch host, checked today, not stale.
#[must_use]
pub fn snapshot() -> HostToolsSnapshot {
    HostToolsSnapshot {
        tools: tools(),
        detected_distro_family: "Arch".to_owned(),
        capabilities: capabilities(),
        last_checked: "today".to_owned(),
        stale: false,
    }
}
