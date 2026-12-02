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

/// Build and host facts for the diagnostics export's `native.txt`.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeFacts<'a> {
    /// GUI crate version.
    pub version: &'a str,
    /// Git revision of the build.
    pub git_rev: &'a str,
    /// Pinned toolkit versions (gpui-pre and GPUI Kit).
    pub toolkit: &'a str,
    /// The main window's scale factor, once a window opened.
    pub scale_factor: Option<f32>,
    /// The Flatpak runtime (`/.flatpak-info`), when sandboxed.
    pub flatpak_runtime: Option<String>,
    /// Running on a Steam Deck.
    pub steam_deck: bool,
}

/// `native.txt`: build, toolkit pin, scale factor, Flatpak runtime and the
/// Steam Deck flag, as `key: value` lines. gpui does not report the
/// swapchain present mode, so it is named as such rather than guessed.
pub fn native_summary(facts: &NativeFacts<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "gui version: {}", facts.version);
    let _ = writeln!(out, "git rev: {}", facts.git_rev);
    let _ = writeln!(out, "toolkit: {}", facts.toolkit);
    let _ = writeln!(out, "present mode: not reported by gpui");
    match facts.scale_factor {
        Some(scale) => {
            let _ = writeln!(out, "scale factor: {scale}");
        }
        None => {
            let _ = writeln!(out, "scale factor: no window yet");
        }
    }
    let _ = writeln!(
        out,
        "flatpak runtime: {}",
        facts.flatpak_runtime.as_deref().unwrap_or("none")
    );
    let _ = writeln!(
        out,
        "steam deck: {}",
        if facts.steam_deck { "yes" } else { "no" }
    );
    out
}

/// The `runtime=` value of a `/.flatpak-info` keyfile's `[Application]`
/// group, on one line and capped.
pub fn flatpak_runtime(info: &str) -> Option<String> {
    let mut in_application = false;
    for line in info.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_application = line == "[Application]";
            continue;
        }
        if in_application {
            if let Some(value) = line.strip_prefix("runtime=") {
                let value = one_line(value.trim(), VALUE_MAX);
                return (!value.is_empty()).then_some(value);
            }
        }
    }
    None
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

    #[test]
    fn crash_native_summary_names_build_scale_runtime_and_deck() {
        let text = native_summary(&NativeFacts {
            version: "0.7.0",
            git_rev: "abc123",
            toolkit: "gpui-pre 1, gpui-kit 2",
            scale_factor: Some(1.5),
            flatpak_runtime: Some("runtime/org.gnome.Platform/x86_64/48".into()),
            steam_deck: true,
        });
        for line in [
            "gui version: 0.7.0",
            "git rev: abc123",
            "toolkit: gpui-pre 1, gpui-kit 2",
            "present mode: not reported by gpui",
            "scale factor: 1.5",
            "flatpak runtime: runtime/org.gnome.Platform/x86_64/48",
            "steam deck: yes",
        ] {
            assert!(text.contains(line), "missing {line:?} in {text}");
        }
        let bare = native_summary(&NativeFacts {
            version: "0.7.0",
            git_rev: "unknown",
            toolkit: "t",
            scale_factor: None,
            flatpak_runtime: None,
            steam_deck: false,
        });
        assert!(bare.contains("scale factor: no window yet"));
        assert!(bare.contains("flatpak runtime: none"));
        assert!(bare.contains("steam deck: no"));
    }

    #[test]
    fn crash_flatpak_runtime_reads_only_the_application_group() {
        let info = "[Instance]\nruntime=wrong\n[Application]\nname=dev.crosshook.CrossHook\nruntime=runtime/org.gnome.Platform/x86_64/48\n";
        assert_eq!(
            flatpak_runtime(info).as_deref(),
            Some("runtime/org.gnome.Platform/x86_64/48")
        );
        assert_eq!(flatpak_runtime("[Application]\nname=x\n"), None);
        assert_eq!(flatpak_runtime(""), None);
    }
}
