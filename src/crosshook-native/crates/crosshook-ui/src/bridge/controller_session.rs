//! Controller mode and the Deck glyphs, resolved once per session (YAN-813).
//!
//! Phase A reads the explicit TOML preference and the host signals. The primary
//! display size is only used to choose a fallback glyph set before a controller
//! is active. Auto mode waits for the user's first deliberate input.

use crosshook_core::platform::{classify_handheld, HandheldEnv};
use crosshook_core::settings::ControllerMode;

use super::theme_prefs::controller_enabled;

/// What Phase A read: the raw preference and the host signals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ControllerStartup {
    pub preference: ControllerMode,
    pub env: HandheldEnv,
}

/// The session's controller mode and pad layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ControllerSession {
    /// Explicit On starts with the controller layout. Auto waits for the first input.
    pub enabled: bool,
    /// The session looks like a Steam Deck: the legend shows the Deck's button glyphs.
    pub steam_deck: bool,
}

/// Resolves `startup` against `display` (the primary display's logical size, `None` when
/// unknown). Pure.
pub(super) fn resolve(
    startup: ControllerStartup,
    display: Option<(u32, u32)>,
) -> ControllerSession {
    let handheld = classify_handheld(startup.env, display);
    ControllerSession {
        enabled: controller_enabled(startup.preference, false),
        steam_deck: handheld.steam_deck(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECK: HandheldEnv = HandheldEnv {
        steam_deck: true,
        gamescope: false,
        steam_client: false,
    };
    const STEAM: HandheldEnv = HandheldEnv {
        steam_deck: false,
        gamescope: false,
        steam_client: true,
    };

    fn startup(preference: ControllerMode, env: HandheldEnv) -> ControllerStartup {
        ControllerStartup { preference, env }
    }

    #[test]
    fn explicit_on_wins_and_auto_waits_for_input_even_on_deck() {
        let deck = resolve(startup(ControllerMode::Auto, DECK), None);
        assert_eq!(
            deck,
            ControllerSession {
                enabled: false,
                steam_deck: true,
            }
        );
        let off = resolve(startup(ControllerMode::Off, DECK), None);
        assert_eq!(
            off,
            ControllerSession {
                enabled: false,
                steam_deck: true,
            }
        );
        let on = resolve(
            startup(ControllerMode::On, HandheldEnv::default()),
            Some((2560, 1440)),
        );
        assert_eq!(
            on,
            ControllerSession {
                enabled: true,
                steam_deck: false,
            }
        );
        let desktop = resolve(
            startup(ControllerMode::Auto, HandheldEnv::default()),
            Some((1280, 800)),
        );
        assert_eq!(desktop, ControllerSession::default());
    }

    #[test]
    fn the_display_size_fallback_needs_a_known_display() {
        let auto = startup(ControllerMode::Auto, STEAM);
        assert_eq!(resolve(auto, None), ControllerSession::default());
        assert_eq!(
            resolve(auto, Some((1280, 800))),
            ControllerSession {
                enabled: false,
                steam_deck: true,
            }
        );
        assert_eq!(
            resolve(auto, Some((1920, 1080))),
            ControllerSession::default()
        );
    }
}
