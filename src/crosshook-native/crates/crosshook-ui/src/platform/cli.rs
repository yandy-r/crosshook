//! Command-line arguments.

use std::ffi::OsString;

/// Parsed command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliArgs {
    /// `--renderer <value>` (validated later, so an invalid value warns and
    /// means `auto` instead of refusing to start).
    pub renderer: Option<String>,
    /// `--help` / `-h`.
    pub help: bool,
    /// `--gallery`: open the theme gallery instead of the app (builds with the
    /// `gallery` feature only).
    pub gallery: bool,
    /// `--gallery=profile-editor[:<profile>]`: open the native profile editor
    /// alone (a new profile, or `<profile>`), for a manual run against an
    /// isolated `XDG_*` setup until the editor is routed (`gallery` only).
    pub profile_editor: Option<Option<String>>,
    /// `--crash-test`: panic on purpose after the crash hook is installed
    /// (debug builds only).
    pub crash_test: bool,
}

/// Usage text for `--help`.
pub const USAGE: &str = "\
Usage: crosshook-ui [--renderer <auto|vulkan|gl|lavapipe|llvmpipe-gl>]

Native CrossHook UI (preview).

Options:
  --renderer <value>  Renderer for this run; overrides CROSSHOOK_RENDERER and
                      [ui].renderer in settings.toml.
  --gallery           Open the theme gallery (debug builds with the
                      `gallery` feature only).
  --gallery=profile-editor[:<profile>]
                      Open the profile editor alone (`gallery` feature
                      only).
  --crash-test        Crash on purpose to test the crash log (debug builds
                      only).
  -h, --help          Show this help.";

impl CliArgs {
    /// Parses `args` (including the program name, as `std::env::args_os`).
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut parsed = Self::default();
        let mut args = args.into_iter().skip(1);
        while let Some(arg) = args.next() {
            let arg = arg
                .into_string()
                .map_err(|_| "arguments must be valid UTF-8".to_owned())?;
            if let Some(value) = arg.strip_prefix("--renderer=") {
                if value.is_empty() {
                    return Err("--renderer needs a value".to_owned());
                }
                parsed.renderer = Some(value.to_owned());
            } else if arg == "--renderer" {
                let value = args.next().ok_or("--renderer needs a value")?;
                parsed.renderer = Some(
                    value
                        .into_string()
                        .map_err(|_| "--renderer value must be valid UTF-8".to_owned())?,
                );
            } else if cfg!(feature = "gallery") && arg == "--gallery" {
                parsed.gallery = true;
            } else if let Some(page) = arg
                .strip_prefix("--gallery=profile-editor")
                .filter(|_| cfg!(feature = "gallery"))
            {
                parsed.profile_editor = Some(match page.strip_prefix(':') {
                    Some(name) if !name.is_empty() => Some(name.to_owned()),
                    None if page.is_empty() => None,
                    _ => return Err(format!("unknown argument {arg:?}; see --help")),
                });
            } else if cfg!(debug_assertions) && arg == "--crash-test" {
                parsed.crash_test = true;
            } else if arg == "--help" || arg == "-h" {
                parsed.help = true;
            } else {
                return Err(format!("unknown argument {arg:?}; see --help"));
            }
        }
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<CliArgs, String> {
        CliArgs::parse(
            std::iter::once("crosshook-ui")
                .chain(args.iter().copied())
                .map(OsString::from),
        )
    }

    #[test]
    fn parses_both_renderer_forms_and_help() {
        assert_eq!(
            parse(&["--renderer", "gl"]).unwrap().renderer.as_deref(),
            Some("gl")
        );
        assert_eq!(
            parse(&["--renderer=lavapipe"]).unwrap().renderer.as_deref(),
            Some("lavapipe")
        );
        assert!(parse(&["-h"]).unwrap().help);
        assert_eq!(parse(&[]).unwrap(), CliArgs::default());
    }

    #[test]
    fn rejects_missing_values_and_unknown_arguments() {
        assert!(parse(&["--renderer"]).is_err());
        assert!(parse(&["--renderer="]).is_err());
        assert!(parse(&["--bogus"]).is_err());
    }

    #[test]
    fn crash_test_flag_is_debug_only() {
        assert_eq!(parse(&["--crash-test"]).is_ok(), cfg!(debug_assertions));
        if cfg!(debug_assertions) {
            assert!(parse(&["--crash-test"]).unwrap().crash_test);
        }
    }

    #[test]
    fn profile_editor_page_needs_the_gallery_feature() {
        let parsed = parse(&["--gallery=profile-editor:Alpha"]);
        assert_eq!(parsed.is_ok(), cfg!(feature = "gallery"));
        if cfg!(feature = "gallery") {
            assert_eq!(
                parsed.unwrap().profile_editor,
                Some(Some("Alpha".to_owned()))
            );
            assert_eq!(
                parse(&["--gallery=profile-editor"]).unwrap().profile_editor,
                Some(None)
            );
            assert!(parse(&["--gallery=profile-editor:"]).is_err());
        }
    }

    #[test]
    fn gallery_flag_needs_the_gallery_feature() {
        assert_eq!(parse(&["--gallery"]).is_ok(), cfg!(feature = "gallery"));
        if cfg!(feature = "gallery") {
            assert!(parse(&["--gallery"]).unwrap().gallery);
        }
    }
}
