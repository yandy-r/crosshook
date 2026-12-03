//! Conversions from and onto `crosshook-core`'s MangoHud types (`app`
//! feature). Every enum `match` is exhaustive on purpose: a new core position
//! must fail to compile here.

use crosshook_core::launch::mangohud_presets::MangoHudPreset as CorePreset;
use crosshook_core::profile::{MangoHudConfig, MangoHudPosition as CorePosition};

use super::{MangoHudPosition, MangoHudPreset, MangoHudRecord, MangoHudStats};

impl From<CorePosition> for MangoHudPosition {
    fn from(position: CorePosition) -> Self {
        match position {
            CorePosition::TopLeft => Self::TopLeft,
            CorePosition::TopCenter => Self::TopCenter,
            CorePosition::TopRight => Self::TopRight,
            CorePosition::BottomLeft => Self::BottomLeft,
            CorePosition::BottomCenter => Self::BottomCenter,
            CorePosition::BottomRight => Self::BottomRight,
        }
    }
}

impl From<MangoHudPosition> for CorePosition {
    fn from(position: MangoHudPosition) -> Self {
        match position {
            MangoHudPosition::TopLeft => Self::TopLeft,
            MangoHudPosition::TopCenter => Self::TopCenter,
            MangoHudPosition::TopRight => Self::TopRight,
            MangoHudPosition::BottomLeft => Self::BottomLeft,
            MangoHudPosition::BottomCenter => Self::BottomCenter,
            MangoHudPosition::BottomRight => Self::BottomRight,
        }
    }
}

impl From<&MangoHudConfig> for MangoHudRecord {
    fn from(config: &MangoHudConfig) -> Self {
        Self {
            enabled: config.enabled,
            fps_limit: config.fps_limit,
            stats: MangoHudStats {
                gpu_stats: config.gpu_stats,
                cpu_stats: config.cpu_stats,
                ram: config.ram,
                frametime: config.frametime,
                battery: config.battery,
                watt: config.watt,
            },
            position: config.position.map(Into::into),
        }
    }
}

impl MangoHudRecord {
    /// `config` with this record's fields; its unknown keys (`extra`) stay.
    pub fn apply_to(&self, config: &mut MangoHudConfig) {
        config.enabled = self.enabled;
        config.fps_limit = self.fps_limit;
        config.gpu_stats = self.stats.gpu_stats;
        config.cpu_stats = self.stats.cpu_stats;
        config.ram = self.stats.ram;
        config.frametime = self.stats.frametime;
        config.battery = self.stats.battery;
        config.watt = self.stats.watt;
        config.position = self.position.map(Into::into);
    }
}

impl From<CorePreset> for MangoHudPreset {
    fn from(preset: CorePreset) -> Self {
        Self {
            id: preset.id,
            label: preset.label,
            description: preset.description,
            fps_limit: preset.fps_limit,
            stats: MangoHudStats {
                gpu_stats: preset.gpu_stats,
                cpu_stats: preset.cpu_stats,
                ram: preset.ram,
                frametime: preset.frametime,
                battery: preset.battery,
                watt: preset.watt,
            },
            position: preset.position,
        }
    }
}
