//! Plain data of the Host Tools page.

use crate::onboarding::HostToolRow;

/// How much of a capability the host covers (Classic `CapabilityState`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CapabilityState {
    /// Every required and optional tool is present.
    Available,
    /// Every required tool is present; an optional one is missing.
    Degraded,
    /// A required tool is missing.
    Unavailable,
}

impl CapabilityState {
    /// The tile's state line.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Available",
            Self::Degraded => "Degraded",
            Self::Unavailable => "Unavailable",
        }
    }

    /// Classic `STATE_PRIORITY`: unavailable tiles first, available last.
    #[must_use]
    pub fn priority(self) -> u8 {
        match self {
            Self::Unavailable => 0,
            Self::Degraded => 1,
            Self::Available => 2,
        }
    }
}

/// The first install hint of a capability, kept only when its command is a
/// plain, non-blank command (no control, separator or bidi character).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstallHint {
    /// The distro family the command is for (the button's description).
    pub distro_family: String,
    /// The exact command the Copy button places on the clipboard.
    pub command: String,
}

/// One capability tile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityTile {
    /// Capability id from the capability map.
    pub id: String,
    /// Display label (untrusted: a user override can set it).
    pub label: String,
    /// Coverage state.
    pub state: CapabilityState,
    /// Why the capability is degraded or unavailable.
    pub rationale: Option<String>,
    /// Required tools defined for the capability.
    pub required_total: usize,
    /// Required tools missing on the host.
    pub required_missing: usize,
    /// Optional tools defined for the capability.
    pub optional_total: usize,
    /// Optional tools missing on the host.
    pub optional_missing: usize,
    /// The first install hint (Classic `install_hints[0]`).
    pub install_hint: Option<InstallHint>,
    /// The first `https://` docs link among the missing tools.
    pub docs_url: Option<String>,
}

/// The version and path a details probe read for one tool. Both are display
/// text already flattened to one line by the bridge.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ToolDetails {
    /// The detected version, when the tool reports one.
    pub version: Option<String>,
    /// The detected path (`~`-redacted), as shown.
    pub path: Option<String>,
    /// The path to copy: set only when the shown path is the exact path.
    pub copy_path: Option<String>,
}

impl ToolDetails {
    /// Whether the probe found anything to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.version.is_none() && self.path.is_none()
    }
}

/// One persisted (or live) readiness snapshot, ready to draw.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HostToolsSnapshot {
    /// Tool rows in catalog order.
    pub tools: Vec<HostToolRow>,
    /// The detected distro family key (`Arch`, `SteamOS`, …); may be blank.
    pub detected_distro_family: String,
    /// Capability tiles in capability-map order.
    pub capabilities: Vec<CapabilityTile>,
    /// "Last checked" text (`today`, `3 days ago`, …).
    pub last_checked: String,
    /// The snapshot is older than [`super::STALE_AFTER_HOURS`].
    pub stale: bool,
}

/// The Category filter (Classic `HostToolFilterBar`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CategoryFilter {
    /// Every category.
    #[default]
    All,
    /// `runtime`.
    Runtime,
    /// `performance`.
    Performance,
    /// `overlay`.
    Overlay,
    /// `compatibility`.
    Compatibility,
    /// `prefix_tools`.
    PrefixTools,
}

impl CategoryFilter {
    /// The options in menu order.
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Runtime,
        Self::Performance,
        Self::Overlay,
        Self::Compatibility,
        Self::PrefixTools,
    ];

    /// The catalog category key; `None` for All.
    #[must_use]
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Runtime => Some("runtime"),
            Self::Performance => Some("performance"),
            Self::Overlay => Some("overlay"),
            Self::Compatibility => Some("compatibility"),
            Self::PrefixTools => Some("prefix_tools"),
        }
    }

    /// The menu label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All categories",
            Self::Runtime => "Runtime",
            Self::Performance => "Performance",
            Self::Overlay => "Overlay",
            Self::Compatibility => "Compatibility",
            Self::PrefixTools => "Prefix tools",
        }
    }
}

/// The Availability filter.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum AvailabilityFilter {
    /// Every tool.
    #[default]
    All,
    /// Installed tools.
    Available,
    /// Missing tools.
    Missing,
    /// Missing required tools.
    RequiredMissing,
}

impl AvailabilityFilter {
    /// The options in menu order.
    pub const ALL: [Self; 4] = [
        Self::All,
        Self::Available,
        Self::Missing,
        Self::RequiredMissing,
    ];

    /// The menu label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All availability",
            Self::Available => "Available",
            Self::Missing => "Missing",
            Self::RequiredMissing => "Required missing",
        }
    }
}

/// The inventory filters. Page-local, runtime-only; a refresh keeps them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Filters {
    /// Category filter.
    pub category: CategoryFilter,
    /// Availability filter.
    pub availability: AvailabilityFilter,
    /// Raw search text (matching trims and lowercases it).
    pub query: String,
}

impl Filters {
    /// Whether Clear filters would change anything.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.category != CategoryFilter::All
            || self.availability != AvailabilityFilter::All
            || !self.query.trim().is_empty()
    }
}
