//! Fixed texts of the page (Classic `hostReadinessTooltips.ts`,
//! `formatRelativeTime`).

/// A snapshot older than this many hours is shown as Stale.
pub const STALE_AFTER_HOURS: i64 = 24;

/// Classic `formatRelativeTime` for a stamp `days` whole days old.
#[must_use]
pub fn relative_day_label(days: i64) -> String {
    let plural = |n: i64| if n == 1 { "" } else { "s" };
    match days {
        ..=0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        2..=6 => format!("{days} days ago"),
        7..=29 => {
            let weeks = days / 7;
            format!("{weeks} week{} ago", plural(weeks))
        }
        _ => {
            let months = days / 30;
            format!("{months} month{} ago", plural(months))
        }
    }
}

/// What a tool does and what is lost without it (Classic
/// `HOST_TOOL_TOOLTIPS`, verbatim).
#[must_use]
pub fn tool_tooltip(tool_id: &str) -> &'static str {
    match tool_id {
        "umu_run" => "umu-launcher improves Proton runtime bootstrapping for non-Steam launches. Without it: CrossHook falls back to Proton directly and may miss umu-specific fixes.",
        "gamescope" => "Gamescope is a micro-compositor for nested sessions, scaling, and HDR. Without it: no host gamescope for Gamescope session features CrossHook checks.",
        "mangohud" => "MangoHud shows an on-screen FPS and frame-time overlay. Without it: no MangoHud overlay on host-run commands.",
        "gamemode" => "GameMode requests CPU governor and I/O tweaks while games run. Without it: no automatic GameMode tuning from the host binary.",
        "game_performance" => "CachyOS utility for gaming performance tweaks. Without it: CachyOS game-performance integration will not run. CachyOS-specific utility; available on CachyOS repositories.",
        "steam_deck_caveats" => "Steam Deck\u{2013}specific runtime notes (shader pre-caching, overlay ordering, HDR quirks). When shown: review these before assuming a generic Linux setup; when dismissed or absent: CrossHook will not surface that reminder block.",
        "winetricks" => "Winetricks installs Windows DLLs/components into Wine prefixes. Without it: harder to fix prefix dependencies without manual steps.",
        "protontricks" => "Protontricks applies winetricks to Proton prefixes for Steam games. Without it: no protontricks CLI for Proton prefix fixes.",
        "wine_wayland" => "Host Wine enables Wayland-related experiments with PROTON_ENABLE_WAYLAND. Without it: host Wine/Wayland checks CrossHook uses cannot succeed.",
        _ => "Host tool used during readiness checks. Without it: related host features CrossHook probes may be unavailable.",
    }
}
