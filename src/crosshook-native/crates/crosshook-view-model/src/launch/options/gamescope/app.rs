//! Conversions from and onto `crosshook-core`'s gamescope types (`app`
//! feature). Every enum `match` is exhaustive on purpose: a new core filter
//! must fail to compile here.

use crosshook_core::profile::{GamescopeConfig, GamescopeFilter as CoreFilter};

use super::{GamescopeFilter, GamescopeRecord};

impl From<&CoreFilter> for GamescopeFilter {
    fn from(filter: &CoreFilter) -> Self {
        match filter {
            CoreFilter::Fsr => Self::Fsr,
            CoreFilter::Nis => Self::Nis,
            CoreFilter::Linear => Self::Linear,
            CoreFilter::Nearest => Self::Nearest,
            CoreFilter::Pixel => Self::Pixel,
        }
    }
}

impl From<GamescopeFilter> for CoreFilter {
    fn from(filter: GamescopeFilter) -> Self {
        match filter {
            GamescopeFilter::Fsr => Self::Fsr,
            GamescopeFilter::Nis => Self::Nis,
            GamescopeFilter::Linear => Self::Linear,
            GamescopeFilter::Nearest => Self::Nearest,
            GamescopeFilter::Pixel => Self::Pixel,
        }
    }
}

impl From<&GamescopeConfig> for GamescopeRecord {
    fn from(config: &GamescopeConfig) -> Self {
        Self {
            enabled: config.enabled,
            internal_width: config.internal_width,
            internal_height: config.internal_height,
            output_width: config.output_width,
            output_height: config.output_height,
            frame_rate_limit: config.frame_rate_limit,
            fsr_sharpness: config.fsr_sharpness,
            upscale_filter: config.upscale_filter.as_ref().map(Into::into),
            fullscreen: config.fullscreen,
            borderless: config.borderless,
            grab_cursor: config.grab_cursor,
            force_grab_cursor: config.force_grab_cursor,
            hdr_enabled: config.hdr_enabled,
            allow_nested: config.allow_nested,
            extra_args: config.extra_args.clone(),
        }
    }
}

impl GamescopeRecord {
    /// `config` with this record's fields; its unknown keys (`extra`) stay.
    pub fn apply_to(&self, config: &mut GamescopeConfig) {
        config.enabled = self.enabled;
        config.internal_width = self.internal_width;
        config.internal_height = self.internal_height;
        config.output_width = self.output_width;
        config.output_height = self.output_height;
        config.frame_rate_limit = self.frame_rate_limit;
        config.fsr_sharpness = self.fsr_sharpness;
        config.upscale_filter = self.upscale_filter.map(Into::into);
        config.fullscreen = self.fullscreen;
        config.borderless = self.borderless;
        config.grab_cursor = self.grab_cursor;
        config.force_grab_cursor = self.force_grab_cursor;
        config.hdr_enabled = self.hdr_enabled;
        config.allow_nested = self.allow_nested;
        config.extra_args.clone_from(&self.extra_args);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_round_trips() {
        let config = GamescopeConfig {
            enabled: true,
            internal_width: Some(1280),
            internal_height: Some(720),
            output_width: Some(2560),
            output_height: Some(1440),
            frame_rate_limit: Some(60),
            fsr_sharpness: Some(5),
            upscale_filter: Some(CoreFilter::Fsr),
            fullscreen: true,
            grab_cursor: true,
            hdr_enabled: true,
            allow_nested: true,
            extra_args: vec!["--expose-wayland".into()],
            ..GamescopeConfig::default()
        };
        let record = GamescopeRecord::from(&config);
        assert_eq!(record.upscale_filter, Some(GamescopeFilter::Fsr));
        let mut onto = GamescopeConfig::default();
        record.apply_to(&mut onto);
        assert_eq!(onto, config);
        for filter in GamescopeFilter::ALL {
            assert_eq!(GamescopeFilter::from(&CoreFilter::from(filter)), filter);
        }
    }
}
