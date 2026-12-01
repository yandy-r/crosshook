//! The desktop session the UI runs in, for crash reports.

use std::fmt::Write as _;

use crosshook_widgets::text::one_line;

/// Longest environment value copied into a report.
const VALUE_MAX: usize = 80;

/// The session as `key: value` lines: session type, Wayland, X11,
/// gamescope and Flatpak. `var` reads one environment variable.
pub fn session_summary(var: impl Fn(&str) -> Option<String>, flatpak: bool) -> String {
    let set = |key: &str| var(key).is_some_and(|value| !value.is_empty());
    let value = |key: &str| {
        var(key)
            .map(|value| one_line(&value, VALUE_MAX))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "unknown".to_owned())
    };
    let yes_no = |flag: bool| if flag { "yes" } else { "no" };
    let desktop = value("XDG_CURRENT_DESKTOP");
    let gamescope =
        set("GAMESCOPE_WAYLAND_DISPLAY") || desktop.to_ascii_lowercase().contains("gamescope");

    let mut out = String::new();
    let _ = writeln!(out, "type: {}", value("XDG_SESSION_TYPE"));
    let _ = writeln!(out, "desktop: {desktop}");
    let _ = writeln!(out, "wayland: {}", yes_no(set("WAYLAND_DISPLAY")));
    let _ = writeln!(out, "x11: {}", yes_no(set("DISPLAY")));
    let _ = writeln!(out, "gamescope: {}", yes_no(gamescope));
    let _ = writeln!(out, "flatpak: {}", yes_no(flatpak));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(vars: &[(&str, &str)], flatpak: bool) -> String {
        session_summary(
            |key| {
                vars.iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| (*value).to_owned())
            },
            flatpak,
        )
    }

    #[test]
    fn crash_session_detects_wayland_and_flatpak() {
        let text = summary(
            &[
                ("XDG_SESSION_TYPE", "wayland"),
                ("WAYLAND_DISPLAY", "wayland-0"),
                ("XDG_CURRENT_DESKTOP", "KDE"),
            ],
            true,
        );
        assert_eq!(
            text,
            "type: wayland\ndesktop: KDE\nwayland: yes\nx11: no\ngamescope: no\nflatpak: yes\n"
        );
    }

    #[test]
    fn crash_session_detects_gamescope_and_x11() {
        let text = summary(
            &[
                ("DISPLAY", ":1"),
                ("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0"),
            ],
            false,
        );
        assert!(text.contains("type: unknown"));
        assert!(text.contains("x11: yes"));
        assert!(text.contains("gamescope: yes"));
        assert!(text.contains("flatpak: no"));
    }
}
