//! Host capabilities as the launch sub-tabs read them: the cached host
//! readiness snapshot (never a probe on render), reduced to what a panel
//! gates on (Classic `useCapabilityGate`).
//!
//! A capability the snapshot does not list counts as unavailable, with no
//! rationale to show (Classic's `capability?.state ?? 'unavailable'`). All
//! state is runtime-only.

/// The capability banner's copy action (MangoHud and gamescope panels).
pub const COPY_INSTALL: &str = "Copy install command";
/// The capability banner's docs action.
pub const OPEN_DOCS: &str = "Open docs";

/// A host capability as the readiness snapshot reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapabilityStatus {
    /// Capability id (`gamescope`, `mangohud`, `gamemode`, …).
    pub id: String,
    /// Whether it is unavailable on this host.
    pub unavailable: bool,
    /// Why, when the backend says.
    pub rationale: Option<String>,
    /// Tool ids it misses, required then optional (`missingToolIds`).
    pub missing_tool_ids: Vec<String>,
    /// The first install hint's command, when it has one ("Copy install command").
    pub install_command: Option<String>,
    /// The first missing tool's docs URL ("Open docs").
    pub docs_url: Option<String>,
}

/// What a panel shows for one capability: the banner text and its actions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapabilityGate {
    /// Unavailable on this host (listed so, or not listed at all).
    pub unavailable: bool,
    /// The banner text; `None` hides the banner (Classic drops a blank one).
    pub rationale: Option<String>,
    /// Missing tool ids.
    pub missing_tool_ids: Vec<String>,
    /// "Copy install command", when the hint has a command.
    pub install_command: Option<String>,
    /// "Open docs", when a missing tool names a docs URL.
    pub docs_url: Option<String>,
}

impl CapabilityGate {
    /// The gate of capability `id` in `capabilities`.
    #[must_use]
    pub fn of(id: &str, capabilities: &[CapabilityStatus]) -> Self {
        let Some(capability) = capabilities.iter().find(|capability| capability.id == id) else {
            return Self {
                unavailable: true,
                ..Self::default()
            };
        };
        let present = |text: &Option<String>| {
            text.as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        Self {
            unavailable: capability.unavailable,
            rationale: present(&capability.rationale),
            missing_tool_ids: capability.missing_tool_ids.clone(),
            install_command: present(&capability.install_command),
            docs_url: present(&capability.docs_url),
        }
    }

    /// Whether tool `tool_id` is missing.
    #[must_use]
    pub fn misses(&self, tool_id: &str) -> bool {
        self.missing_tool_ids.iter().any(|id| id == tool_id)
    }
}

/// The capability a catalog `required_binary` belongs to
/// (`capabilityIdForRequiredBinary`).
#[must_use]
pub fn capability_for_binary(required_binary: &str) -> Option<&'static str> {
    match required_binary.trim() {
        "gamescope" => Some("gamescope"),
        "mangohud" => Some("mangohud"),
        "gamemoderun" => Some("gamemode"),
        "winetricks" | "protontricks" => Some("prefix_tools"),
        "umu-run" | "umu_run" => Some("non_steam_launch"),
        _ => None,
    }
}

/// The host tool id of a catalog `required_binary` (`toolIdForRequiredBinary`).
#[must_use]
pub fn tool_id_for_binary(required_binary: &str) -> Option<String> {
    match required_binary.trim() {
        "gamemoderun" => Some("gamemode".to_owned()),
        "umu-run" | "umu_run" => Some("umu_run".to_owned()),
        "" => None,
        other => Some(other.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(id: &str) -> CapabilityStatus {
        CapabilityStatus {
            id: id.to_owned(),
            unavailable: true,
            rationale: Some("  Gamescope is not installed.  ".to_owned()),
            missing_tool_ids: vec!["gamescope".to_owned()],
            install_command: Some(" ".to_owned()),
            docs_url: Some("https://example.invalid/gamescope".to_owned()),
        }
    }

    #[test]
    fn a_listed_capability_keeps_its_facts_and_drops_blank_text() {
        let gate = CapabilityGate::of("gamescope", &[status("gamescope")]);
        assert!(gate.unavailable);
        assert_eq!(
            gate.rationale.as_deref(),
            Some("Gamescope is not installed.")
        );
        assert_eq!(gate.install_command, None);
        assert_eq!(
            gate.docs_url.as_deref(),
            Some("https://example.invalid/gamescope")
        );
        assert!(gate.misses("gamescope"));
        assert!(!gate.misses("mangohud"));
    }

    #[test]
    fn an_unlisted_capability_is_unavailable_without_a_banner() {
        let gate = CapabilityGate::of("mangohud", &[status("gamescope")]);
        assert!(gate.unavailable);
        assert_eq!(gate.rationale, None);
        assert!(gate.missing_tool_ids.is_empty());
    }

    #[test]
    fn required_binaries_map_to_classic_capabilities_and_tools() {
        assert_eq!(capability_for_binary(" gamemoderun "), Some("gamemode"));
        assert_eq!(capability_for_binary("protontricks"), Some("prefix_tools"));
        assert_eq!(capability_for_binary("umu-run"), Some("non_steam_launch"));
        assert_eq!(capability_for_binary("dxvk"), None);
        assert_eq!(
            tool_id_for_binary("gamemoderun").as_deref(),
            Some("gamemode")
        );
        assert_eq!(tool_id_for_binary("umu-run").as_deref(), Some("umu_run"));
        assert_eq!(
            tool_id_for_binary(" mangohud ").as_deref(),
            Some("mangohud")
        );
        assert_eq!(tool_id_for_binary("  "), None);
    }
}
