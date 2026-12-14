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
    /// `gallery` feature only). It takes the single-instance lock like a
    /// normal start, so with CrossHook already running that instance is
    /// activated instead: `bridge::start` claims the lock before the root
    /// view is chosen.
    pub gallery: bool,
    /// `--gallery=profile-editor[:<profile>]`: open the native profile editor
    /// alone (a new profile, or `<profile>`), for a manual run against an
    /// isolated `XDG_*` setup until the editor is routed (`gallery` only).
    pub profile_editor: Option<Option<String>>,
    /// `--crash-test`: panic on purpose after the crash hook is installed
    /// (debug builds only).
    pub crash_test: bool,
    /// Arguments this build does not use, in order. They are logged and otherwise
    /// ignored, never a usage error: the Flatpak's `crosshook-native` shim forwards
    /// whatever Steam shortcuts, desktop launchers and scripts written for Classic
    /// pass (M5-06), and Classic ignored everything except `--route`.
    pub ignored: Vec<String>,
}

/// The `--gallery` entries in the options list; only builds that accept the flags (the
/// `gallery` feature) list them.
const GALLERY_OPTIONS: &str = "
  --gallery           Open the theme gallery (builds with the `gallery` feature
                      only). Takes the single-instance lock: with CrossHook
                      already running, that instance is activated instead.
  --gallery=profile-editor[:<profile>]
                      Open the profile editor alone (`gallery` feature only).";
/// The `--crash-test` entry; only debug builds accept the flag.
const CRASH_TEST_OPTION: &str = "
  --crash-test        Crash on purpose to test the crash log (debug builds
                      only).";

/// Usage text for `--help`. An option is listed only in builds that accept it, so the
/// usage line and the options list agree with the parser.
pub fn usage() -> String {
    let gallery = cfg!(feature = "gallery");
    format!(
        "Usage: crosshook-ui [--renderer <auto|vulkan|gl|lavapipe|llvmpipe-gl>]{gallery_flag}

Native CrossHook UI (preview).

Options:
  --renderer <value>  Renderer for this run; overrides CROSSHOOK_RENDERER and
                      [ui].renderer in settings.toml.{gallery_options}{crash_test_option}
  -h, --help          Show this help.

Other arguments are logged and ignored.",
        gallery_flag = if gallery {
            " [--gallery[=profile-editor[:<profile>]]]"
        } else {
            ""
        },
        gallery_options = if gallery { GALLERY_OPTIONS } else { "" },
        crash_test_option = if cfg!(debug_assertions) {
            CRASH_TEST_OPTION
        } else {
            ""
        },
    )
}

/// The start-route flag existing shortcuts and scripts may pass. The native UI has no start
/// routes yet, so it is ignored with its value (`--route <value>` or `--route=<value>`).
const CLASSIC_ROUTE_FLAG: &str = "--route";

impl CliArgs {
    /// Parses `args` (including the program name, as `std::env::args_os`).
    ///
    /// Only a malformed `--renderer` is an error; anything unknown, non-UTF-8 included, lands
    /// in [`Self::ignored`].
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut parsed = Self::default();
        let mut args = args.into_iter().skip(1);
        while let Some(arg) = args.next() {
            let arg = match arg.into_string() {
                Ok(arg) => arg,
                Err(arg) => {
                    parsed.ignored.push(arg.to_string_lossy().into_owned());
                    continue;
                }
            };
            if arg == CLASSIC_ROUTE_FLAG {
                let value = args
                    .next()
                    .map(|value| value.to_string_lossy().into_owned());
                parsed.ignored.extend(std::iter::once(arg).chain(value));
            } else if let Some(value) = arg.strip_prefix("--renderer=") {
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
                parsed.ignored.push(arg);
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
    fn rejects_only_a_renderer_flag_without_a_value() {
        assert!(parse(&["--renderer"]).is_err());
        assert!(parse(&["--renderer="]).is_err());
    }

    #[test]
    fn ignores_unknown_arguments_in_order() {
        let parsed = parse(&["--bogus", "-x", "file with spaces", "@@u", "%U", "@@", ""]).unwrap();
        assert_eq!(
            parsed.ignored,
            ["--bogus", "-x", "file with spaces", "@@u", "%U", "@@", ""]
        );
        assert_eq!(
            parsed,
            CliArgs {
                ignored: parsed.ignored.clone(),
                ..CliArgs::default()
            }
        );
    }

    #[test]
    fn known_flags_still_apply_between_ignored_arguments() {
        let parsed = parse(&["-bigpicture", "--renderer", "gl", "steam://x", "-h"]).unwrap();
        assert_eq!(parsed.renderer.as_deref(), Some("gl"));
        assert!(parsed.help);
        assert_eq!(parsed.ignored, ["-bigpicture", "steam://x"]);
    }

    #[test]
    fn ignores_non_utf8_arguments() {
        use std::os::unix::ffi::OsStringExt as _;
        let parsed = CliArgs::parse([
            OsString::from("crosshook-ui"),
            OsString::from_vec(b"caf\xe9".to_vec()),
        ])
        .unwrap();
        assert_eq!(parsed.ignored, ["caf\u{fffd}"]);
    }

    /// argv parity with Classic (M5-06): every command line Classic (`crosshook-native`)
    /// started with also starts the native UI, through the Flatpak shim.
    #[test]
    fn accepts_every_classic_command_line() {
        for args in [
            &[][..],
            &["--route=hero:Ori & Will; $(id):trainer"][..],
            &["--route", "hero:Alpha:overview"][..],
            &["--route"][..],
            &["--route=bogus", "--route=again"][..],
        ] {
            let parsed = parse(args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
            assert_eq!(parsed.ignored, args, "{args:?}");
            assert_eq!(parsed.renderer, None, "{args:?}");
            assert!(!parsed.help, "{args:?}");
        }
        // The route value is consumed with its flag, never read as a native flag.
        assert!(!parse(&["--route", "--help"]).unwrap().help);
    }

    #[test]
    fn crash_test_flag_is_debug_only() {
        let parsed = parse(&["--crash-test"]).unwrap();
        assert_eq!(parsed.crash_test, cfg!(debug_assertions));
        assert_eq!(parsed.ignored.is_empty(), cfg!(debug_assertions));
    }

    #[test]
    fn profile_editor_page_needs_the_gallery_feature() {
        let parsed = parse(&["--gallery=profile-editor:Alpha"]).unwrap();
        assert_eq!(parsed.ignored.is_empty(), cfg!(feature = "gallery"));
        if cfg!(feature = "gallery") {
            assert_eq!(parsed.profile_editor, Some(Some("Alpha".to_owned())));
            assert_eq!(
                parse(&["--gallery=profile-editor"]).unwrap().profile_editor,
                Some(None)
            );
            assert!(parse(&["--gallery=profile-editor:"]).is_err());
        } else {
            assert_eq!(parsed.profile_editor, None);
        }
    }

    #[test]
    fn usage_lists_each_option_exactly_in_the_builds_that_accept_it() {
        let text = usage();
        let gallery = cfg!(feature = "gallery");
        assert_eq!(text.contains("--gallery"), gallery);
        assert_eq!(text.contains("[--gallery"), gallery);
        assert_eq!(text.contains("--crash-test"), cfg!(debug_assertions));
        // Every option starts on its own line, whichever build prints the text.
        assert!(text.starts_with("Usage: crosshook-ui [--renderer <"));
        assert!(text.contains("\n  --renderer <value>  "));
        assert!(text.contains("\n  -h, --help          Show this help.\n"));
        assert!(text.ends_with("\nOther arguments are logged and ignored."));
    }

    #[test]
    fn gallery_flag_needs_the_gallery_feature() {
        let parsed = parse(&["--gallery"]).unwrap();
        assert_eq!(parsed.gallery, cfg!(feature = "gallery"));
        assert_eq!(parsed.ignored.is_empty(), cfg!(feature = "gallery"));
    }
}
