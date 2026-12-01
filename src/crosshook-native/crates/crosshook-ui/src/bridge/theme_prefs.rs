//! Maps the persisted display preferences to the widgets theme's options.
//!
//! OS high contrast is supplied by the portal listener. Automatic reduced motion still resolves
//! to off until its own detector lands; Steam Deck controller detection is M1-41.

use crosshook_core::settings::{
    AppSettingsData, ControllerMode, HighContrastPreference, ReducedMotionPreference, UiDensity,
};
use crosshook_widgets::theme::{Contrast, Density, ThemeOptions};

/// The theme options `settings` asks for before the portal's initial value arrives.
pub(super) fn theme_options(settings: &AppSettingsData) -> ThemeOptions {
    theme_options_with_portal_contrast(settings, false)
}

/// Resolves explicit contrast first; only `auto` follows the OS portal value.
pub(super) fn resolve_contrast(
    preference: HighContrastPreference,
    portal_high_contrast: bool,
) -> Contrast {
    match preference {
        HighContrastPreference::On => Contrast::High,
        HighContrastPreference::Off => Contrast::Standard,
        HighContrastPreference::Auto if portal_high_contrast => Contrast::High,
        HighContrastPreference::Auto => Contrast::Standard,
    }
}

pub(super) fn theme_options_with_portal_contrast(
    settings: &AppSettingsData,
    portal_high_contrast: bool,
) -> ThemeOptions {
    ThemeOptions {
        contrast: resolve_contrast(settings.high_contrast, portal_high_contrast),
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
    fn contrast_resolution_honours_explicit_choices_and_auto() {
        for (preference, portal, expected) in [
            (HighContrastPreference::Auto, false, Contrast::Standard),
            (HighContrastPreference::Auto, true, Contrast::High),
            (HighContrastPreference::On, false, Contrast::High),
            (HighContrastPreference::On, true, Contrast::High),
            (HighContrastPreference::Off, false, Contrast::Standard),
            (HighContrastPreference::Off, true, Contrast::Standard),
        ] {
            assert_eq!(resolve_contrast(preference, portal), expected);
        }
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
