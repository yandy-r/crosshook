//! Maps the persisted display preferences to the widgets theme's options.
//!
//! `auto` values resolve to off until their detectors land: OS high contrast and reduced motion
//! with M1-46, Steam Deck controller detection with M1-41.

use crosshook_core::settings::{
    AppSettingsData, ControllerMode, HighContrastPreference, ReducedMotionPreference, UiDensity,
};
use crosshook_widgets::theme::{Contrast, Density, ThemeOptions};

/// The theme options `settings` asks for.
pub(super) fn theme_options(settings: &AppSettingsData) -> ThemeOptions {
    ThemeOptions {
        contrast: match settings.high_contrast {
            HighContrastPreference::On => Contrast::High,
            HighContrastPreference::Auto | HighContrastPreference::Off => Contrast::Standard,
        },
        controller_mode: settings.ui.controller_mode == ControllerMode::On,
        reduced_motion: settings.reduced_motion == ReducedMotionPreference::Reduced,
        density: match settings.ui.density {
            UiDensity::Compact => Density::Compact,
            UiDensity::Comfortable => Density::Comfortable,
            UiDensity::Spacious => Density::Spacious,
        },
        // `[ui].ui_scale` is clamped to 0.75..=2.0 when settings load.
        ui_scale: settings.ui.ui_scale as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_map_to_the_default_theme() {
        assert_eq!(
            theme_options(&AppSettingsData::default()),
            ThemeOptions::default()
        );
    }

    #[test]
    fn explicit_preferences_reach_the_theme() {
        let mut settings = AppSettingsData::default();
        settings.high_contrast = HighContrastPreference::On;
        settings.reduced_motion = ReducedMotionPreference::Reduced;
        settings.ui.controller_mode = ControllerMode::On;
        settings.ui.density = UiDensity::Spacious;
        settings.ui.ui_scale = 1.25;
        assert_eq!(
            theme_options(&settings),
            ThemeOptions {
                contrast: Contrast::High,
                controller_mode: true,
                reduced_motion: true,
                density: Density::Spacious,
                ui_scale: 1.25,
            }
        );
    }
}
