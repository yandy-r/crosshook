/// Layout used to display the library.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum LibraryViewMode {
    /// Display library entries as a grid.
    #[default]
    Grid,
    /// Display library entries as a list.
    List,
}

impl LibraryViewMode {
    /// Return the persisted string representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::List => "list",
        }
    }

    /// Parse an exact persisted value, without trimming or case folding.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "grid" => Some(Self::Grid),
            "list" => Some(Self::List),
            _ => None,
        }
    }
}

/// Spacing density of the UI.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum UiDensity {
    /// Use compact spacing.
    Compact,
    /// Use standard spacing.
    #[default]
    Comfortable,
    /// Use generous spacing.
    Spacious,
}

impl UiDensity {
    /// Return the persisted string representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
    }

    /// Parse an exact persisted value, without trimming or case folding.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "compact" => Some(Self::Compact),
            "comfortable" => Some(Self::Comfortable),
            "spacious" => Some(Self::Spacious),
            _ => None,
        }
    }
}

/// Preferred renderer for the native UI (ADR-0006).
///
/// gpui always renders through wgpu, so each value steers the Vulkan and EGL
/// loaders instead of picking a wgpu backend directly.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum UiRenderer {
    /// Let gpui pick the adapter, with the CPU fallback chain if no window opens.
    #[default]
    Auto,
    /// The GPU's Vulkan driver.
    Vulkan,
    /// The GPU's GL driver through EGL (Vulkan hidden).
    Gl,
    /// Mesa lavapipe, a CPU Vulkan driver.
    Lavapipe,
    /// Mesa llvmpipe through EGL, a CPU GL driver (Vulkan hidden).
    LlvmpipeGl,
}

impl UiRenderer {
    /// Return the persisted string representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Gl => "gl",
            Self::Lavapipe => "lavapipe",
            Self::LlvmpipeGl => "llvmpipe-gl",
        }
    }

    /// Parse an exact persisted value, without trimming or case folding.
    ///
    /// The pre-ADR-0006 spellings `wgpu` and `tiny-skia` (never written by a
    /// shipped UI) are read as [`Self::Vulkan`] and [`Self::LlvmpipeGl`], and
    /// `software` (M5-03's documented alias) as [`Self::Lavapipe`].
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "vulkan" | "wgpu" => Some(Self::Vulkan),
            "gl" => Some(Self::Gl),
            "lavapipe" | "software" => Some(Self::Lavapipe),
            "llvmpipe-gl" | "tiny-skia" => Some(Self::LlvmpipeGl),
            _ => None,
        }
    }
}

/// Normalize a GPU PCI device id (`[ui].gpu_device`) to `0x` plus four
/// lowercase hex digits, the form gpui's `ZED_DEVICE_ID` filter accepts.
/// Returns `None` for anything else.
pub fn normalize_gpu_device_id(raw: &str) -> Option<String> {
    let digits = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    (digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("0x{}", digits.to_ascii_lowercase()))
}

/// Preference for controller navigation.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ControllerMode {
    /// Enable controller navigation automatically.
    #[default]
    Auto,
    /// Always enable controller navigation.
    On,
    /// Disable controller navigation.
    Off,
}

impl ControllerMode {
    /// Return the persisted string representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// Parse an exact persisted value, without trimming or case folding.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "on" => Some(Self::On),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}
