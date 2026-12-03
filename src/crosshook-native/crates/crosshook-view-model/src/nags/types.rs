//! The nag registry's plain data: surfaces, nag ids, the probe and platform
//! inputs, and the active nags.

use std::collections::BTreeSet;

use crate::settings::runtime_services::BackgroundProtection;

/// Where nags and banners are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Surface {
    /// The Library page.
    Library,
    /// The Host tools page (YAN-791).
    HostTools,
    /// The launch area: Hero Detail's Launch options tab and its panels.
    Launch,
    /// Settings shows no nag; its Reset dismissed tips action reads the
    /// registry.
    Settings,
}

/// The most characters of one guidance line a banner shows (a description,
/// an install command or a link). The bridge offers no install command longer
/// than this, so the Copy button never puts text on the clipboard that the
/// banner cut off.
pub const MAX_GUIDANCE_LINE: usize = 240;

/// Stable id of a dismissible nag and the key the service persists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NagId {
    /// Missing umu-run guidance (`umu_run`).
    UmuInstall,
    /// Steam Deck caveats (`steam_deck_caveats`).
    SteamDeckCaveats,
    /// A missing host tool, by catalog tool id.
    Tool(String),
    /// The nested-gamescope notice; never persisted.
    GamescopeSession,
}

impl NagId {
    /// The key the service writes: the SQLite `tool_id` (the umu and Steam
    /// Deck keys are also the settings timestamps).
    ///
    /// [`Self::GamescopeSession`] is never sent to the service and has no key.
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::UmuInstall => Some("umu_run"),
            Self::SteamDeckCaveats => Some("steam_deck_caveats"),
            Self::Tool(id) => Some(id),
            Self::GamescopeSession => None,
        }
    }

    /// Whether the service persists a dismissal of this nag. A nag that is
    /// not persisted is dismissed for this session only.
    #[must_use]
    pub fn persists(&self) -> bool {
        !matches!(self, Self::GamescopeSession)
    }
}

/// Actionable install guidance (the umu nag and tool nags). Untrusted text
/// from the catalog: the bridge keeps only single-line commands and
/// allow-listed links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallGuidance {
    /// Human-readable description of what to install.
    pub description: String,
    /// Host shell command to run, when the catalog has one.
    pub install_command: Option<String>,
    /// Documentation link, when it passed the bridge's allow-list.
    pub docs_url: Option<String>,
}

/// The known limitations on Steam Deck (SteamOS 3.7+ Game Mode): the
/// wizard's plain type, shared so both surfaces read one shape (YAN-2814).
pub use crate::onboarding::DeckCaveats;

/// A missing host tool the user can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolNag {
    /// Catalog tool id; the dismissal key.
    pub tool_id: String,
    /// Display name from the catalog.
    pub display_name: String,
    /// Whether the readiness catalog marks the tool required.
    pub is_required: bool,
    /// Install guidance, when one applies (Flatpak) and was not dismissed.
    pub guidance: Option<InstallGuidance>,
    /// The catalog's documentation link, when it passed the `https://`
    /// check. Set with or without guidance: a tool whose catalog entry has
    /// no command for the host's distro still links its docs.
    pub docs_url: Option<String>,
}

impl ToolNag {
    /// The nag's id.
    #[must_use]
    pub fn id(&self) -> NagId {
        NagId::Tool(self.tool_id.clone())
    }
}

/// Platform facts, runtime-only, read by the bridge off the UI thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatformFacts {
    /// Running inside the Flatpak sandbox.
    pub flatpak: bool,
    /// Steam Deck (SteamOS), Desktop or Game Mode.
    pub steam_deck: bool,
    /// Inside a gamescope session (`GAMESCOPE_WAYLAND_DISPLAY` is set).
    pub gamescope: bool,
    /// `unshare --net` works for this user (network isolation).
    pub unshare_net: bool,
    /// Flatpak background protection (the compact indicator).
    pub background: BackgroundProtection,
}

/// The facts re-read between probes: an environment read and the
/// background-portal holder, no host command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatformLive {
    /// Inside a gamescope session now.
    pub gamescope: bool,
    /// The background-protection state now.
    pub background: BackgroundProtection,
}

/// What the readiness probe reported, as a filtered view of the wizard's
/// `onboarding::ReadinessSnapshot` ([`Readiness::from_snapshot`]).
/// Persisted dismissals are already applied by the service: guidance that
/// was dismissed is absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readiness {
    /// When the probe ran, as a display label.
    pub checked_at: Option<String>,
    /// umu-run is missing and an install command applies (Flatpak).
    pub umu: Option<InstallGuidance>,
    /// The host is a Steam Deck and the caveats were not dismissed.
    pub deck_caveats: Option<DeckCaveats>,
    /// The missing tools, in catalog order.
    pub tools: Vec<ToolNag>,
    /// A Steam installation was found.
    pub steam_client: bool,
    /// umu-run resolves on the host.
    pub umu_available: bool,
}

/// What the platform status banner shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatformStatus {
    /// Running inside the Flatpak sandbox.
    pub flatpak: bool,
    /// Steam Deck (SteamOS).
    pub steam_deck: bool,
    /// Inside a gamescope session.
    pub gamescope: bool,
    /// `unshare --net` works for this user.
    pub unshare_net: bool,
    /// A Steam installation was found.
    pub steam_client: bool,
    /// umu-run resolves on the host.
    pub umu_available: bool,
    /// Flatpak background protection (the compact indicator).
    pub background: BackgroundProtection,
}

/// Everything the registry decides from, as the bridge loads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NagInputs {
    /// The readiness probe.
    pub readiness: Readiness,
    /// The platform facts.
    pub platform: PlatformFacts,
    /// Keys with a persisted dismissal: the settings timestamps and the
    /// active SQLite rows, as one set of `tool_id`s.
    pub persisted_dismissals: BTreeSet<String>,
}

impl NagInputs {
    /// The banner's view of the inputs.
    #[must_use]
    pub fn platform_status(&self) -> PlatformStatus {
        PlatformStatus {
            flatpak: self.platform.flatpak,
            steam_deck: self.platform.steam_deck,
            gamescope: self.platform.gamescope,
            unshare_net: self.platform.unshare_net,
            steam_client: self.readiness.steam_client,
            umu_available: self.readiness.umu_available,
            background: self.platform.background,
        }
    }
}

/// One active nag, with what its banner shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nag {
    /// Install umu-launcher on the host.
    UmuInstall(InstallGuidance),
    /// The Steam Deck caveats.
    SteamDeckCaveats(DeckCaveats),
    /// A missing host tool.
    Tool(ToolNag),
}

impl Nag {
    /// The nag's id.
    #[must_use]
    pub fn id(&self) -> NagId {
        match self {
            Self::UmuInstall(_) => NagId::UmuInstall,
            Self::SteamDeckCaveats(_) => NagId::SteamDeckCaveats,
            Self::Tool(tool) => tool.id(),
        }
    }

    /// The install guidance, for nags that have one.
    #[must_use]
    pub fn guidance(&self) -> Option<&InstallGuidance> {
        match self {
            Self::UmuInstall(guidance) => Some(guidance),
            Self::Tool(tool) => tool.guidance.as_ref(),
            Self::SteamDeckCaveats(_) => None,
        }
    }
}
