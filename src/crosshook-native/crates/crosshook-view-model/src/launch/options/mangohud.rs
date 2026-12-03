//! The MangoHud sub-tab's pure rules (M3-02): the record it edits
//! (`launch.mangohud` without its unknown TOML keys), the overlay positions,
//! the built-in display presets with Classic's active-preset detection, the
//! FPS limit's text rules and the hint and note predicates.
//!
//! Parity oracle: React `MangoHudConfigPanel.tsx` (`POSITION_OPTIONS`,
//! `parseMangoHudPosition`, `parseOptionalInt`, `detectActivePreset`,
//! `applyPreset`) and `MangoHudTabContent.tsx`. All state is runtime-only.

#[cfg(feature = "app")]
mod app;
#[cfg(test)]
mod tests;

use super::capability::CapabilityGate;
use crate::launch::LaunchMethod;

/// The section's eyebrow (Classic `DashboardPanelSection`).
pub const EYEBROW: &str = "MangoHud";
/// The section's title.
pub const TITLE: &str = "MangoHud Configuration";
/// The enable checkbox's label.
pub const ENABLE_LABEL: &str = "Enable per-profile MangoHud config";
/// The capability the panel gates on.
pub const CAPABILITY_ID: &str = "mangohud";
/// The launch optimization that turns the overlay on.
pub const OVERLAY_OPTION_ID: &str = "show_mangohud_overlay";
/// The hint shown while the config is on but the overlay option is off.
pub const ACTIVATION_HINT: &str =
    "Enable \u{201c}MangoHud overlay\u{201d} in Launch Optimizations for this config to take effect.";
/// The note shown for `steam_applaunch` profiles.
pub const METHOD_NOTE: &str =
    "Per-profile MangoHud config is only supported with the proton_run launch method.";
/// The capability banner's copy action.
pub const COPY_INSTALL: &str = "Copy install command";
/// The capability banner's docs action.
pub const OPEN_DOCS: &str = "Open docs";
/// The preset section's title.
pub const PRESET_SECTION: &str = "Preset";
/// The preset select's label.
pub const PRESET_LABEL: &str = "Quick Preset";
/// The preset select's first option (no preset matches).
pub const CUSTOM: &str = "Custom";
/// The display section's title.
pub const DISPLAY_SECTION: &str = "Display";
/// The position select's label.
pub const POSITION_LABEL: &str = "Position";
/// The position select's first option (no position set).
pub const POSITION_DEFAULT: &str = "Default";
/// The FPS limit field's label.
pub const FPS_LABEL: &str = "FPS Limit";
/// The FPS limit field's placeholder.
pub const FPS_PLACEHOLDER: &str = "no limit";
/// The FPS limit field's help.
pub const FPS_HELP: &str = "Set to 0 or leave empty for no FPS limit.";
/// The FPS limit field's error for text that is not a whole number.
pub const FPS_INVALID: &str = "Enter a whole number of 0 or more.";
/// The stats section's title.
pub const STATS_SECTION: &str = "Displayed Stats";

/// Where the overlay is drawn (core `MangoHudPosition`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MangoHudPosition {
    /// `top-left`.
    TopLeft,
    /// `top-center`.
    TopCenter,
    /// `top-right`.
    TopRight,
    /// `bottom-left`.
    BottomLeft,
    /// `bottom-center`.
    BottomCenter,
    /// `bottom-right`.
    BottomRight,
}

impl MangoHudPosition {
    /// Every position, in Classic's select order.
    pub const ALL: [Self; 6] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    /// The TOML value (kebab-case).
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopCenter => "top-center",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomCenter => "bottom-center",
            Self::BottomRight => "bottom-right",
        }
    }

    /// The select label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::TopCenter => "Top Center",
            Self::TopRight => "Top Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomCenter => "Bottom Center",
            Self::BottomRight => "Bottom Right",
        }
    }

    /// `value` as a position; an unknown or empty string is none
    /// (`parseMangoHudPosition`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|position| position.value() == value)
    }
}

/// One of the six displayed-stat flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MangoHudStat {
    /// `gpu_stats`.
    Gpu,
    /// `cpu_stats`.
    Cpu,
    /// `ram`.
    Ram,
    /// `frametime`.
    Frametime,
    /// `battery`.
    Battery,
    /// `watt`.
    Watt,
}

impl MangoHudStat {
    /// Every flag, in Classic's order.
    pub const ALL: [Self; 6] = [
        Self::Gpu,
        Self::Cpu,
        Self::Ram,
        Self::Frametime,
        Self::Battery,
        Self::Watt,
    ];

    /// The checkbox label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Gpu => "GPU stats",
            Self::Cpu => "CPU stats",
            Self::Ram => "RAM usage",
            Self::Frametime => "Frame time",
            Self::Battery => "Battery",
            Self::Watt => "Power draw (watts)",
        }
    }

    /// A stable id for focus ids and selectors (the TOML key).
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Gpu => "gpu_stats",
            Self::Cpu => "cpu_stats",
            Self::Ram => "ram",
            Self::Frametime => "frametime",
            Self::Battery => "battery",
            Self::Watt => "watt",
        }
    }
}

/// The six flags a record and a preset share, in [`MangoHudStat::ALL`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MangoHudStats {
    /// `gpu_stats`.
    pub gpu_stats: bool,
    /// `cpu_stats`.
    pub cpu_stats: bool,
    /// `ram`.
    pub ram: bool,
    /// `frametime`.
    pub frametime: bool,
    /// `battery`.
    pub battery: bool,
    /// `watt`.
    pub watt: bool,
}

impl MangoHudStats {
    /// Whether `stat` is shown.
    #[must_use]
    pub fn get(&self, stat: MangoHudStat) -> bool {
        match stat {
            MangoHudStat::Gpu => self.gpu_stats,
            MangoHudStat::Cpu => self.cpu_stats,
            MangoHudStat::Ram => self.ram,
            MangoHudStat::Frametime => self.frametime,
            MangoHudStat::Battery => self.battery,
            MangoHudStat::Watt => self.watt,
        }
    }

    fn slot(&mut self, stat: MangoHudStat) -> &mut bool {
        match stat {
            MangoHudStat::Gpu => &mut self.gpu_stats,
            MangoHudStat::Cpu => &mut self.cpu_stats,
            MangoHudStat::Ram => &mut self.ram,
            MangoHudStat::Frametime => &mut self.frametime,
            MangoHudStat::Battery => &mut self.battery,
            MangoHudStat::Watt => &mut self.watt,
        }
    }
}

/// `launch.mangohud` as the tab holds it (core `MangoHudConfig` without its
/// unknown keys, which stay with the backend profile).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MangoHudRecord {
    /// "Enable per-profile MangoHud config".
    pub enabled: bool,
    /// `fps_limit`; `None` is no limit.
    pub fps_limit: Option<u32>,
    /// The displayed stats.
    pub stats: MangoHudStats,
    /// `position`; `None` is MangoHud's default.
    pub position: Option<MangoHudPosition>,
}

/// A built-in display preset (core `MangoHudPreset`, `get_mangohud_presets`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MangoHudPreset {
    /// Catalog id.
    pub id: String,
    /// Select label.
    pub label: String,
    /// Help text shown while it is active.
    pub description: String,
    /// Its FPS limit.
    pub fps_limit: Option<u32>,
    /// Its stats.
    pub stats: MangoHudStats,
    /// Its position as the catalog spells it; parsed on use.
    pub position: Option<String>,
}

impl MangoHudPreset {
    /// The preset's position, parsed (an unknown string is none).
    #[must_use]
    pub fn parsed_position(&self) -> Option<MangoHudPosition> {
        self.position.as_deref().and_then(MangoHudPosition::parse)
    }
}

impl MangoHudRecord {
    /// The record with `stat` set to `on`.
    #[must_use]
    pub fn with_stat(&self, stat: MangoHudStat, on: bool) -> Self {
        let mut next = self.clone();
        *next.stats.slot(stat) = on;
        next
    }

    /// The record with `preset`'s FPS limit, stats and position; `enabled`
    /// stays (`applyPreset`).
    #[must_use]
    pub fn with_preset(&self, preset: &MangoHudPreset) -> Self {
        Self {
            enabled: self.enabled,
            fps_limit: preset.fps_limit,
            stats: preset.stats,
            position: preset.parsed_position(),
        }
    }

    /// Whether the record shows exactly `preset`'s FPS limit, stats and position.
    #[must_use]
    pub fn matches(&self, preset: &MangoHudPreset) -> bool {
        self.fps_limit == preset.fps_limit
            && self.stats == preset.stats
            && self.position == preset.parsed_position()
    }

    /// The first preset the record matches, else none ("Custom";
    /// `detectActivePreset`).
    #[must_use]
    pub fn active_preset<'a>(&self, presets: &'a [MangoHudPreset]) -> Option<&'a MangoHudPreset> {
        presets.iter().find(|preset| self.matches(preset))
    }

    /// The activation hint: the config is on but the overlay option is off.
    #[must_use]
    pub fn activation_hint(&self, overlay_enabled: bool) -> Option<&'static str> {
        (self.enabled && !overlay_enabled).then_some(ACTIVATION_HINT)
    }

    /// Whether the body's controls are disabled: the config is off or the
    /// host lacks MangoHud.
    #[must_use]
    pub fn body_disabled(&self, gate: &CapabilityGate) -> bool {
        !self.enabled || gate.unavailable
    }
}

/// Whether the enabled optimization ids turn the overlay on.
#[must_use]
pub fn overlay_enabled(enabled_option_ids: &[String]) -> bool {
    enabled_option_ids.iter().any(|id| id == OVERLAY_OPTION_ID)
}

/// The launch method note: Steam launches ignore the per-profile config.
#[must_use]
pub fn method_note(method: LaunchMethod) -> Option<&'static str> {
    matches!(method, LaunchMethod::SteamApplaunch).then_some(METHOD_NOTE)
}

/// The FPS limit field's text: empty for none.
#[must_use]
pub fn fps_text(fps_limit: Option<u32>) -> String {
    fps_limit.map(|limit| limit.to_string()).unwrap_or_default()
}

/// The FPS limit `text` stands for: empty (or blank) is none, ASCII digits
/// are a limit. Anything else (a sign, a fraction, letters, more than
/// `u32::MAX`) is refused with [`FPS_INVALID`], and nothing is saved; Classic
/// would send it and the save would fail.
///
/// # Errors
/// [`FPS_INVALID`] for text that is not a whole number that fits a `u32`.
pub fn parse_fps_limit(text: &str) -> Result<Option<u32>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(FPS_INVALID);
    }
    text.parse::<u32>().map(Some).map_err(|_| FPS_INVALID)
}
