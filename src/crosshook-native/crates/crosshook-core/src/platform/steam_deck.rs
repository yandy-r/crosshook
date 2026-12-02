use super::detect::is_flatpak;
use super::gateway::host_std_command;

/// Reads `/etc/os-release` from the host namespace when possible: tries
/// `/run/host/etc/os-release` first, then on Flatpak uses [`host_std_command`] to
/// run `cat /etc/os-release` on the host when the bind-mount is missing (avoids
/// reading the sandbox copy), otherwise reads `/etc/os-release` in the current
/// mount namespace. Shared with onboarding distro detection.
pub(crate) fn read_host_os_release_body() -> Option<String> {
    if let Ok(content) = std::fs::read_to_string("/run/host/etc/os-release") {
        return Some(content);
    }
    if is_flatpak() {
        return host_std_command("cat")
            .arg("/etc/os-release")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok());
    }
    std::fs::read_to_string("/etc/os-release").ok()
}

/// Returns `true` when running on a Steam Deck (SteamOS).
///
/// Detection tries multiple signals in order:
/// - `SteamDeck=1` environment variable (set by SteamOS session)
/// - `SteamOS=1` environment variable (set by SteamOS session)
/// - `VARIANT_ID=steamdeck` or `ID=steamos` in the host os-release content from
///   [`read_host_os_release_body`] (covers `/run/host/…`, Flatpak host `cat`, or native `/etc/os-release`)
///
/// The first signal that fires wins; the function short-circuits on env vars
/// before touching the filesystem.
pub fn is_steam_deck() -> bool {
    is_steam_deck_from_sources(
        |key| std::env::var(key).ok(),
        read_host_os_release_body().as_deref(),
    )
}

pub(crate) fn is_steam_deck_from_sources(
    env_lookup: impl Fn(&str) -> Option<String>,
    os_release: Option<&str>,
) -> bool {
    if env_lookup("SteamDeck").as_deref() == Some("1") {
        return true;
    }
    if env_lookup("SteamOS").as_deref() == Some("1") {
        return true;
    }
    let Some(body) = os_release else {
        return false;
    };
    for line in body.lines() {
        let Some((key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let value = raw_value
            .trim()
            .trim_matches(|ch: char| ch == '"' || ch == '\'');
        match key {
            "VARIANT_ID" if value.eq_ignore_ascii_case("steamdeck") => return true,
            "ID" if value.eq_ignore_ascii_case("steamos") => return true,
            _ => {}
        }
    }
    false
}

/// The Steam Deck's screen in logical pixels (its panel at scale 1): the upper bound of the
/// display-size fallback in [`classify_handheld`]. Logical, like Classic's CSS viewport query
/// `(max-width: 1280px) and (max-height: 800px)`, so a HiDPI screen whose logical size fits
/// also matches; the Steam-launch requirement narrows that, and `[ui].controller_mode = "off"`
/// overrides it.
pub const DECK_PANEL: (u32, u32) = (1280, 800);

/// The host signals Deck detection reads, gathered once ([`HandheldEnv::detect`]) so the
/// display-size fallback can be applied later without touching the host again. Runtime-only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HandheldEnv {
    /// [`is_steam_deck`]: the `SteamDeck`/`SteamOS` env flags or a SteamOS os-release.
    pub steam_deck: bool,
    /// Inside a gamescope compositor session (`GAMESCOPE_WAYLAND_DISPLAY` is set), like
    /// `launch::is_inside_gamescope_session`: SteamOS Game Mode, or gamescope on any distro.
    pub gamescope: bool,
    /// Launched by the Steam client (`SteamEnv=1`, or a `SteamGameId`/`SteamAppId`, which
    /// Steam sets for non-Steam shortcuts too). Only the display-size fallback reads it.
    pub steam_client: bool,
}

impl HandheldEnv {
    /// Reads the process environment, then the host os-release only when no env flag
    /// already says Steam Deck. Blocking (the os-release read may run a host command under
    /// Flatpak): call it once at startup, off any UI thread.
    pub fn detect() -> Self {
        let lookup = |key: &str| std::env::var(key).ok();
        let flagged = is_steam_deck_from_sources(lookup, None);
        let steam_deck =
            flagged || is_steam_deck_from_sources(lookup, read_host_os_release_body().as_deref());
        Self::with_deck(steam_deck, lookup)
    }

    /// Pure form of [`HandheldEnv::detect`] over an env lookup and an os-release body.
    pub fn from_sources(
        env_lookup: impl Fn(&str) -> Option<String>,
        os_release: Option<&str>,
    ) -> Self {
        let steam_deck = is_steam_deck_from_sources(&env_lookup, os_release);
        Self::with_deck(steam_deck, env_lookup)
    }

    fn with_deck(steam_deck: bool, env_lookup: impl Fn(&str) -> Option<String>) -> Self {
        let set = |key: &str| env_lookup(key).is_some_and(|value| !value.trim().is_empty());
        Self {
            steam_deck,
            gamescope: env_lookup("GAMESCOPE_WAYLAND_DISPLAY").is_some(),
            steam_client: env_lookup("SteamEnv").as_deref() == Some("1")
                || set("SteamGameId")
                || set("SteamAppId"),
        }
    }
}

/// Why a session counts as handheld / controller-first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandheldSignal {
    /// The `SteamDeck`/`SteamOS` env flags or a SteamOS os-release: Game Mode and Desktop
    /// Mode on the Deck alike.
    SteamDeck,
    /// A gamescope session on hardware that is not known to be a Deck.
    Gamescope,
    /// Fallback only: launched by the Steam client on a display no larger than the Deck's
    /// panel ([`DECK_PANEL`]), the native form of Classic's coarse-pointer + viewport +
    /// "steam" user-agent heuristic.
    SteamCompactDisplay,
}

/// The detection result: picks the default for controller mode `auto` and the Deck glyphs.
/// Runtime-only; never persisted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Handheld {
    /// `None` on a desktop, and whenever detection is inconclusive.
    pub signal: Option<HandheldSignal>,
}

impl Handheld {
    /// Whether controller mode `auto` turns controller mode on.
    pub fn controller_first(self) -> bool {
        self.signal.is_some()
    }

    /// Whether the session looks like a Steam Deck (its controller glyphs and layout). A
    /// gamescope session elsewhere is controller-first but not a Deck.
    pub fn steam_deck(self) -> bool {
        matches!(
            self.signal,
            Some(HandheldSignal::SteamDeck | HandheldSignal::SteamCompactDisplay)
        )
    }
}

/// Classifies `env`, with the display-size heuristic as a fallback only: the Deck flags and
/// os-release win, then a gamescope session, and only then a Steam-launched session on a
/// display (`width`, `height` in logical pixels, either orientation) no larger than
/// [`DECK_PANEL`]. `display` is `None` before a display is known. Pure.
pub fn classify_handheld(env: HandheldEnv, display: Option<(u32, u32)>) -> Handheld {
    let signal = if env.steam_deck {
        Some(HandheldSignal::SteamDeck)
    } else if env.gamescope {
        Some(HandheldSignal::Gamescope)
    } else if env.steam_client && display.is_some_and(fits_deck_panel) {
        Some(HandheldSignal::SteamCompactDisplay)
    } else {
        None
    };
    Handheld { signal }
}

fn fits_deck_panel((width, height): (u32, u32)) -> bool {
    let (long, short) = (width.max(height), width.min(height));
    long > 0 && short > 0 && long <= DECK_PANEL.0 && short <= DECK_PANEL.1
}
