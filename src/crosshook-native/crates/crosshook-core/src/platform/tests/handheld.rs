//! The Deck detection env matrix (YAN-813): the Deck flags and os-release, a gamescope
//! session, and the Steam-launched compact-display fallback.

use super::super::steam_deck::{
    classify_handheld, Handheld, HandheldEnv, HandheldSignal, DECK_PANEL,
};

const STEAMOS: &str = "NAME=\"SteamOS\"\nID=steamos\nVARIANT_ID=steamdeck\n";
const FEDORA: &str = "NAME=\"Fedora Linux\"\nID=fedora\n";

fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |key| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    }
}

fn detect(
    pairs: &'static [(&'static str, &'static str)],
    os_release: Option<&str>,
    display: Option<(u32, u32)>,
) -> Handheld {
    classify_handheld(
        HandheldEnv::from_sources(env_of(pairs), os_release),
        display,
    )
}

#[test]
fn the_env_matrix_classifies_each_session() {
    let gamescope = &[("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0")][..];
    let deck_flag = &[("SteamDeck", "1")][..];
    let steamos_flag = &[("SteamOS", "1")][..];
    let game_mode = &[
        ("SteamDeck", "1"),
        ("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0"),
        ("SteamEnv", "1"),
    ][..];
    let steam_launch = &[("SteamEnv", "1")][..];
    let shortcut = &[("SteamGameId", "12345678")][..];
    let none: &[(&str, &str)] = &[];
    // (env, os-release, display, expected signal)
    let cases: [(
        &'static [(&str, &str)],
        Option<&str>,
        Option<(u32, u32)>,
        Option<HandheldSignal>,
    ); 14] = [
        // SteamOS Game Mode: env flags, gamescope and the os-release all agree.
        (
            game_mode,
            Some(STEAMOS),
            None,
            Some(HandheldSignal::SteamDeck),
        ),
        // SteamOS Desktop Mode (Plasma): no gamescope, the os-release still says Deck.
        (
            none,
            Some(STEAMOS),
            Some((1280, 800)),
            Some(HandheldSignal::SteamDeck),
        ),
        (deck_flag, None, None, Some(HandheldSignal::SteamDeck)),
        (
            steamos_flag,
            Some(FEDORA),
            None,
            Some(HandheldSignal::SteamDeck),
        ),
        // gamescope on other hardware: controller-first, not a Deck.
        (
            gamescope,
            Some(FEDORA),
            None,
            Some(HandheldSignal::Gamescope),
        ),
        (
            gamescope,
            None,
            Some((3840, 2160)),
            Some(HandheldSignal::Gamescope),
        ),
        // The fallback: Steam-launched on a panel no larger than the Deck's, either way up.
        (
            steam_launch,
            Some(FEDORA),
            Some(DECK_PANEL),
            Some(HandheldSignal::SteamCompactDisplay),
        ),
        (
            shortcut,
            None,
            Some((800, 1280)),
            Some(HandheldSignal::SteamCompactDisplay),
        ),
        (steam_launch, None, Some((1280, 801)), None),
        (steam_launch, None, Some((1920, 1080)), None),
        (steam_launch, None, Some((0, 0)), None),
        // A small display alone is not a Deck (E1 in a small window, a laptop).
        (none, Some(FEDORA), Some((1280, 800)), None),
        // Steam-launched with no display known yet: inconclusive, so desktop defaults.
        (steam_launch, Some(FEDORA), None, None),
        // A plain desktop (E1).
        (none, Some(FEDORA), Some((2560, 1440)), None),
    ];
    for (i, (env, os_release, display, expected)) in cases.into_iter().enumerate() {
        let handheld = detect(env, os_release, display);
        assert_eq!(
            handheld.signal, expected,
            "case {i}: {env:?} {os_release:?} {display:?}"
        );
        assert_eq!(handheld.controller_first(), expected.is_some(), "case {i}");
    }
}

#[test]
fn only_deck_signals_pick_the_deck_layout() {
    let deck = detect(&[("SteamDeck", "1")], None, None);
    assert!(deck.steam_deck() && deck.controller_first());
    let fallback = detect(&[("SteamEnv", "1")], None, Some(DECK_PANEL));
    assert!(fallback.steam_deck());
    let gamescope = detect(&[("GAMESCOPE_WAYLAND_DISPLAY", "")], None, None);
    assert!(gamescope.controller_first() && !gamescope.steam_deck());
    assert!(!Handheld::default().steam_deck() && !Handheld::default().controller_first());
}

#[test]
fn steam_client_hints_ignore_wrong_or_blank_values() {
    for env in [
        &[("SteamEnv", "0")][..],
        &[("SteamGameId", "  ")][..],
        &[("SteamAppId", "")][..],
        &[("SteamDeck", "0"), ("SteamOS", "true")][..],
    ] {
        let handheld = detect(env, None, Some(DECK_PANEL));
        assert_eq!(handheld.signal, None, "{env:?}");
    }
    let flags = HandheldEnv::from_sources(env_of(&[("SteamAppId", "440")]), None);
    assert!(flags.steam_client && !flags.steam_deck && !flags.gamescope);
}
