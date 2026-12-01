//! Maps the persisted display preferences to the widgets theme's options.
//!
//! OS high contrast and reduced motion are supplied by the portal listener; only `auto`
//! preferences follow them. The controller mode's `auto` resolves once, in Phase A:
//! [`controller_enabled`] is the one mapping both the theme and the gamepad input source use
//! (`renderer_policy` runs it against the host's gamescope/Steam Deck detection).

use crosshook_core::settings::{
    AppSettingsData, ControllerMode, HighContrastPreference, ReducedMotionPreference, UiDensity,
};
use crosshook_widgets::theme::{Contrast, Density, ThemeOptions};

/// The OS appearance values the theme resolves `auto` preferences against.
/// The default (no OS preference) is what applies before the portal answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PortalAppearance {
    pub high_contrast: bool,
    pub reduced_motion: bool,
}

/// Whether controller navigation is on. An explicit `on` or `off` wins over any detection;
/// only `auto` follows `auto_active`, whether a controller-first session (a gamescope
/// session or a Steam Deck) was detected.
pub(super) fn controller_enabled(mode: ControllerMode, auto_active: bool) -> bool {
    match mode {
        ControllerMode::On => true,
        ControllerMode::Off => false,
        ControllerMode::Auto => auto_active,
    }
}

/// The theme options `settings` asks for before the portal's initial value arrives.
///
/// `controller_mode` is only the explicit `on` here: `auto` is off until Phase A resolves it
/// against the host (`renderer_policy::resolve_controller_mode`), which runs for loaded, missing
/// and unreadable settings alike.
pub(super) fn theme_options(settings: &AppSettingsData) -> ThemeOptions {
    theme_options_with_portal(settings, PortalAppearance::default())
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

/// Resolves explicit motion choices first; only `auto` follows the OS portal value.
pub(super) fn resolve_reduced_motion(
    preference: ReducedMotionPreference,
    portal_reduced: bool,
) -> bool {
    match preference {
        ReducedMotionPreference::Reduced => true,
        ReducedMotionPreference::Full => false,
        ReducedMotionPreference::Auto => portal_reduced,
    }
}

/// The theme options `settings` asks for, with `auto` preferences resolved against `portal`.
pub(super) fn theme_options_with_portal(
    settings: &AppSettingsData,
    portal: PortalAppearance,
) -> ThemeOptions {
    ThemeOptions {
        contrast: resolve_contrast(settings.high_contrast, portal.high_contrast),
        // No host detection here (Phase A resolves it); only an explicit `on` reaches the theme.
        controller_mode: controller_enabled(settings.ui.controller_mode, false),
        reduced_motion: resolve_reduced_motion(settings.reduced_motion, portal.reduced_motion),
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
    fn reduced_motion_resolution_honours_explicit_choices_and_auto() {
        for (preference, portal, expected) in [
            (ReducedMotionPreference::Auto, false, false),
            (ReducedMotionPreference::Auto, true, true),
            (ReducedMotionPreference::Reduced, false, true),
            (ReducedMotionPreference::Reduced, true, true),
            (ReducedMotionPreference::Full, false, false),
            (ReducedMotionPreference::Full, true, false),
        ] {
            assert_eq!(resolve_reduced_motion(preference, portal), expected);
        }
    }

    #[test]
    fn auto_preferences_follow_the_portal() {
        let settings = AppSettingsData::default();
        assert_eq!(
            theme_options_with_portal(
                &settings,
                PortalAppearance {
                    high_contrast: true,
                    reduced_motion: true,
                },
            ),
            ThemeOptions {
                contrast: Contrast::High,
                reduced_motion: true,
                ..ThemeOptions::default()
            }
        );
        assert_eq!(
            theme_options_with_portal(&settings, PortalAppearance::default()),
            theme_options(&settings)
        );
    }

    #[test]
    fn explicit_preferences_override_the_portal() {
        let mut settings = AppSettingsData::default();
        settings.high_contrast = HighContrastPreference::Off;
        settings.reduced_motion = ReducedMotionPreference::Full;
        let options = theme_options_with_portal(
            &settings,
            PortalAppearance {
                high_contrast: true,
                reduced_motion: true,
            },
        );
        assert_eq!(options.contrast, Contrast::Standard);
        assert!(!options.reduced_motion);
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

    #[test]
    fn controller_mode_covers_every_mode_and_detector() {
        for (mode, auto_active, expected) in [
            (ControllerMode::On, false, true),
            (ControllerMode::On, true, true),
            (ControllerMode::Off, false, false),
            (ControllerMode::Off, true, false),
            (ControllerMode::Auto, false, false),
            (ControllerMode::Auto, true, true),
        ] {
            assert_eq!(
                controller_enabled(mode, auto_active),
                expected,
                "{mode:?} with auto_active={auto_active}"
            );
        }
    }

    #[test]
    fn explicit_controller_mode_wins_over_detection() {
        // `on` stays on off a Deck; `off` stays off on one. Only `auto` follows detection.
        assert!(controller_enabled(ControllerMode::On, false));
        assert!(!controller_enabled(ControllerMode::Off, true));
        assert!(controller_enabled(ControllerMode::Auto, true));
        assert!(!controller_enabled(ControllerMode::Auto, false));
    }

    #[test]
    fn theme_options_alone_resolve_only_an_explicit_on() {
        // Before Phase A's detection: `auto` is off, `off` is off, `on` is on. The theme
        // built here never claims `auto` is on; only `resolve_controller_mode` can.
        let mut settings = AppSettingsData::default();
        assert_eq!(settings.ui.controller_mode, ControllerMode::Auto);
        assert!(!theme_options(&settings).controller_mode);
        settings.ui.controller_mode = ControllerMode::Off;
        assert!(!theme_options(&settings).controller_mode);
        settings.ui.controller_mode = ControllerMode::On;
        assert!(theme_options(&settings).controller_mode);
    }
}
