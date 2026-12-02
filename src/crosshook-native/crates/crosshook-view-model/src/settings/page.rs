//! Settings page model (M3-06): section navigation, per-section drafts,
//! typed partial updates, restart detection and layout reset.
//!
//! The page owns nine M3-06 sections and three placeholder slots
//! (M3-09 storage health / diagnostic export, M4-08 manage launchers).
//! Placeholders render in the section list but have no editable fields;
//! their content lands with the owning issue. Every edit updates a draft
//! and emits a [`PageEffect::SaveSection`] with a [`SettingsPatch`] holding
//! only the changed fields of that section; the bridge coalesces saves
//! (short debounce) through `SettingsService::update`, so a save never
//! clobbers layout keys or another section's values. Save status is kept
//! per section. The SteamGridDB key is a [`Secret`], saved only through
//! [`PageEffect::SaveSteamKey`], and never appears in `Debug` output.

/// One entry in the Settings section list, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingsSection {
    /// Startup + new-profile defaults (Classic `StartupSection` +
    /// `NewProfileDefaultsSection`).
    General,
    /// Global runner (Classic `RunnerSection`).
    Runner,
    /// Proton Manager defaults (Classic `ProtonManagerDefaultsSection`).
    ProtonDefaults,
    /// UI scale/density, renderer, log level, layout reset, recent files
    /// (Classic `LoggingAndUiSection` + `RecentFilesColumn`).
    Appearance,
    /// High contrast, motion, controller mode (Classic
    /// `AccessibilitySection` + `[ui] controller_mode`).
    Accessibility,
    /// Winetricks/protontricks defaults (Classic `PrefixDependenciesSection`).
    PrefixDeps,
    /// Profile storage directory (Classic `ProfilesSection`).
    Profiles,
    /// SteamGridDB API key (Classic `SteamGridDbSection`).
    SteamGridDb,
    /// Advanced shell; content lands in M3-10.
    Advanced,
    /// Placeholder for M4-08 (Classic `ManageLaunchersSection`).
    ManageLaunchers,
    /// Placeholder for M3-09 (Classic `PrefixStorageHealthSection`).
    StorageHealth,
    /// Placeholder for M3-09 (Classic `DiagnosticExportSection`).
    DiagnosticExport,
}

impl SettingsSection {
    /// Every section, in list order.
    pub const ALL: &'static [Self] = &[
        Self::General,
        Self::Runner,
        Self::ProtonDefaults,
        Self::Appearance,
        Self::Accessibility,
        Self::PrefixDeps,
        Self::Profiles,
        Self::SteamGridDb,
        Self::Advanced,
        Self::ManageLaunchers,
        Self::StorageHealth,
        Self::DiagnosticExport,
    ];

    /// Stable id (focus ids, history, logs). Matches the Classic section
    /// slug where one exists.
    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Runner => "runner",
            Self::ProtonDefaults => "proton-defaults",
            Self::Appearance => "appearance",
            Self::Accessibility => "accessibility",
            Self::PrefixDeps => "prefix-deps",
            Self::Profiles => "profiles",
            Self::SteamGridDb => "steamgriddb",
            Self::Advanced => "advanced",
            Self::ManageLaunchers => "manage-launchers",
            Self::StorageHealth => "storage-health",
            Self::DiagnosticExport => "diagnostic-export",
        }
    }

    /// Section list label, matching Classic's section titles.
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Runner => "Runner",
            Self::ProtonDefaults => "Proton Manager",
            Self::Appearance => "Appearance",
            Self::Accessibility => "Accessibility",
            Self::PrefixDeps => "Prefix Dependencies",
            Self::Profiles => "Profiles",
            Self::SteamGridDb => "SteamGridDB",
            Self::Advanced => "Advanced",
            Self::ManageLaunchers => "Manage Launchers",
            Self::StorageHealth => "Storage Health",
            Self::DiagnosticExport => "Diagnostic Export",
        }
    }

    /// Whether this slot is filled by a later issue (M3-09 / M3-10 /
    /// M4-08). Placeholders list but expose no editable controls.
    /// `Advanced` is a shell here: navigable, with placeholder content.
    pub fn is_placeholder(self) -> bool {
        matches!(
            self,
            Self::ManageLaunchers | Self::StorageHealth | Self::DiagnosticExport
        )
    }

    /// The issue that fills a placeholder (`None` for owned sections and
    /// the Advanced shell, whose content issue is M3-10).
    pub fn placeholder_owner(self) -> Option<&'static str> {
        match self {
            Self::ManageLaunchers => Some("M4-08"),
            Self::StorageHealth | Self::DiagnosticExport => Some("M3-09"),
            Self::Advanced => Some("M3-10"),
            _ => None,
        }
    }

    /// Parses an [`id`](Self::id).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.id() == id)
    }
}

/// Spacing density (`[ui] density`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DensityChoice {
    /// `compact`
    Compact,
    /// `comfortable`
    #[default]
    Comfortable,
    /// `spacious`
    Spacious,
}

impl DensityChoice {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[Self::Compact, Self::Comfortable, Self::Spacious];
    /// Persisted value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
    }
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
            Self::Spacious => "Spacious",
        }
    }
    /// Parses a persisted value; `None` for anything else.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == value)
    }
}

/// Preferred renderer (`[ui] renderer`, ADR-0006 spellings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RendererChoice {
    /// `auto`
    #[default]
    Auto,
    /// `vulkan`
    Vulkan,
    /// `gl`
    Gl,
    /// `lavapipe` (CPU Vulkan)
    Lavapipe,
    /// `llvmpipe-gl` (CPU GL)
    LlvmpipeGl,
}

impl RendererChoice {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[
        Self::Auto,
        Self::Vulkan,
        Self::Gl,
        Self::Lavapipe,
        Self::LlvmpipeGl,
    ];
    /// Persisted value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Gl => "gl",
            Self::Lavapipe => "lavapipe",
            Self::LlvmpipeGl => "llvmpipe-gl",
        }
    }
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Vulkan => "Vulkan",
            Self::Gl => "OpenGL (EGL)",
            Self::Lavapipe => "Software — lavapipe (CPU Vulkan)",
            Self::LlvmpipeGl => "Software — llvmpipe (CPU OpenGL)",
        }
    }
    /// Whether this renderer draws on the CPU.
    pub fn is_cpu(self) -> bool {
        matches!(self, Self::Lavapipe | Self::LlvmpipeGl)
    }
    /// Parses a persisted value; legacy `wgpu`/`tiny-skia` read as
    /// `Vulkan`/`LlvmpipeGl`, mirroring core.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "wgpu" => Some(Self::Vulkan),
            "tiny-skia" => Some(Self::LlvmpipeGl),
            _ => Self::ALL.iter().copied().find(|c| c.as_str() == value),
        }
    }
}

/// Where the effective renderer request came from (highest precedence
/// first), mirroring the bridge renderer plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RendererSource {
    /// Internal CPU-fallback relaunch.
    Fallback,
    /// `--renderer` flag.
    Flag,
    /// `CROSSHOOK_RENDERER` environment variable.
    Env,
    /// `[ui].renderer` in `settings.toml`.
    Settings,
    /// Nothing asked; `auto`.
    Default,
}

impl RendererSource {
    /// Stable name for display and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Settings => "settings",
            Self::Default => "default",
        }
    }
    /// Whether a settings change cannot take effect until the override
    /// is removed (flag or env wins over the persisted value).
    pub fn overrides_settings(self) -> bool {
        matches!(self, Self::Flag | Self::Env | Self::Fallback)
    }
}

/// Controller navigation preference (`[ui] controller_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ControllerChoice {
    /// `auto`
    #[default]
    Auto,
    /// `on`
    On,
    /// `off`
    Off,
}

impl ControllerChoice {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[Self::Auto, Self::On, Self::Off];
    /// Persisted value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto — on Steam Deck or in gamescope",
            Self::On => "On — always enable controller navigation",
            Self::Off => "Off — keyboard and mouse only",
        }
    }
    /// Parses a persisted value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == value)
    }
}

/// High-contrast preference (top-level `high_contrast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ContrastChoice {
    /// `auto`
    #[default]
    Auto,
    /// `on`
    On,
    /// `off`
    Off,
}

impl ContrastChoice {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[Self::Auto, Self::On, Self::Off];
    /// Persisted value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto — follow system contrast preference",
            Self::On => "On — always high contrast",
            Self::Off => "Off — never high contrast",
        }
    }
    /// Parses a persisted value (legacy `true`/`false` handled by core).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == value)
    }
}

/// Reduced-motion preference (top-level `reduced_motion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MotionChoice {
    /// `auto`
    #[default]
    Auto,
    /// `reduced`
    Reduced,
    /// `full`
    Full,
}

impl MotionChoice {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[Self::Auto, Self::Reduced, Self::Full];
    /// Persisted value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Reduced => "reduced",
            Self::Full => "full",
        }
    }
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto — follow system reduced-motion preference",
            Self::Reduced => "Reduced — minimize animation",
            Self::Full => "Full — always animate",
        }
    }
    /// Parses a persisted value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == value)
    }
}

/// Global runner preference (top-level `umu_preference`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RunnerChoice {
    /// `auto`
    #[default]
    Auto,
    /// `umu`
    Umu,
    /// `proton`
    Proton,
}

impl RunnerChoice {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[Self::Auto, Self::Umu, Self::Proton];
    /// Persisted value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Umu => "umu",
            Self::Proton => "proton",
        }
    }
    /// Display label (Classic `RunnerSection` copy).
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (umu when available, else Proton)",
            Self::Umu => "Umu (umu-launcher)",
            Self::Proton => "Proton (direct)",
        }
    }
    /// Parses a persisted value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == value)
    }
}
