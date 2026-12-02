//! Controller mode and the Deck glyphs, resolved once per session (YAN-813).
//!
//! Phase A gathers the host signals ([`HandheldEnv::detect`]: env flags, then the host
//! os-release) and resolves `[ui].controller_mode` from them before any thread starts. Once
//! gpui is up, [`super::Session::resolve_controller`] adds the primary display's size, which
//! only the fallback reads (Steam-launched on a display no larger than the Deck's panel), and
//! fixes the result for the session. Everything here is runtime-only; the preference itself
//! stays the existing `[ui].controller_mode` TOML setting.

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
    /// Controller mode is on: `on`, or `auto` on a Deck, in gamescope or by the fallback. It
    /// shapes the theme, starts the controller reader and shows the prompt legend.
    pub enabled: bool,
    /// The session looks like a Steam Deck: the legend shows the Deck's button glyphs.
    pub steam_deck: bool,
    /// What `auto` resolves to on this host, independent of the persisted
    /// preference (Deck/gamescope/display detection only). Settings uses
    /// it when the user switches to `auto` mid-session.
    pub auto_active: bool,
}

/// Resolves `startup` against `display` (the primary display's logical size, `None` when
/// unknown). Pure.
pub(super) fn resolve(
    startup: ControllerStartup,
    display: Option<(u32, u32)>,
) -> ControllerSession {
    let handheld = classify_handheld(startup.env, display);
    ControllerSession {
        enabled: controller_enabled(startup.preference, handheld.controller_first()),
        steam_deck: handheld.steam_deck(),
        auto_active: handheld.controller_first(),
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
    fn auto_follows_detection_and_explicit_choices_win() {
        let deck = resolve(startup(ControllerMode::Auto, DECK), None);
        assert_eq!(
            deck,
            ControllerSession {
                enabled: true,
                steam_deck: true,
                auto_active: true
            }
        );
        let off = resolve(startup(ControllerMode::Off, DECK), None);
        assert_eq!(
            off,
            ControllerSession {
                enabled: false,
                steam_deck: true,
                auto_active: true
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
                auto_active: false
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
                enabled: true,
                steam_deck: true,
                auto_active: true
            }
        );
        assert_eq!(
            resolve(auto, Some((1920, 1080))),
            ControllerSession::default()
        );
    }
}
