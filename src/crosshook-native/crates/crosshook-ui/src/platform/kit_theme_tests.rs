//! Tests for the GPUI Kit theme mapping: the mapped text colours must read on their
//! backgrounds, and nothing `apply` reads may depend on the window size.

use crosshook_widgets::theme::styles::{button, contrast_ratio, ButtonSize, ButtonVariant};
use crosshook_widgets::theme::{
    ColorToken, Conditions, Contrast, LengthToken, Theme, ThemeOptions, TokenValues,
};
use gpui::{px, size, Hsla, TestAppContext};
use gpui_component::{ThemeColor, ThemeMode};

use super::{apply, color, length, map_colors, COLORS, LENGTHS};

/// WCAG AA for text.
const READABLE: f32 = 4.5;

/// The Kit colours under `options`, with no window.
fn kit_colors(options: ThemeOptions) -> ThemeColor {
    let mut colors = ThemeColor::default();
    map_colors(&Theme::new(options), &mut colors);
    colors
}

/// Every root attribute combination, so the check covers each theme variant.
const CONDITIONS: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];

/// The acceptance checks for YAN-2626 and YAN-2625: Kit has one primary foreground for every
/// state, so it must read on the resting, hover and pressed fills in both contrast modes. Under
/// high contrast the fill is yellow and the hover orange, under dark text; by default the fill
/// is `AccentFill` under white, and the hover darkens to `AccentFillDeep` because white on the
/// lighter `AccentStrong` the native hover uses is only 2.7:1.
#[test]
fn primary_text_reads_on_every_state() {
    for contrast in [Contrast::Standard, Contrast::High] {
        let colors = kit_colors(ThemeOptions {
            contrast,
            ..ThemeOptions::default()
        });
        let (text, button_text) = (colors.primary_foreground, colors.button_primary_foreground);
        assert_eq!(button_text, text);
        for state in [
            colors.primary,
            colors.primary_hover,
            colors.primary_active,
            colors.button_primary,
            colors.button_primary_hover,
            colors.button_primary_active,
        ] {
            let ratio = contrast_ratio(text, state);
            assert!(
                ratio >= READABLE,
                "{contrast:?}: primary text on {state:?} is {ratio}:1"
            );
        }
    }
}

/// Every slot Kit fills from a status colour is that colour or a lighter shade of it, and the
/// one text Kit has for the status reads on all of them.
#[test]
fn status_text_reads_on_every_status_state() {
    fn check(name: &str, contrast: Contrast, text: Hsla, states: [Hsla; 3], button: [Hsla; 4]) {
        let [base, hover, active] = states;
        // Hover and press stay visible, as distinct shades of the resting colour.
        assert_ne!(hover, base, "{name} hover");
        assert_ne!(active, hover, "{name} active");
        for state in [base, hover, active] {
            let ratio = contrast_ratio(text, state);
            assert!(
                ratio >= READABLE,
                "{contrast:?} {name} text on {state:?} is {ratio}:1"
            );
        }
        let [button_base, button_hover, button_active, button_text] = button;
        assert_eq!(button_text, text, "{name} button text");
        assert_eq!(
            [button_base, button_hover, button_active],
            [base, hover, active],
            "{name} button states"
        );
    }

    // The status colours are mid-tones in both themes, so `Bg` (the fallback candidate) is
    // the text that reads on each, and lightening the colour only helps it.
    for contrast in [Contrast::Standard, Contrast::High] {
        let colors = kit_colors(ThemeOptions {
            contrast,
            ..ThemeOptions::default()
        });
        check(
            "success",
            contrast,
            colors.success_foreground,
            [colors.success, colors.success_hover, colors.success_active],
            [
                colors.button_success,
                colors.button_success_hover,
                colors.button_success_active,
                colors.button_success_foreground,
            ],
        );
        check(
            "warning",
            contrast,
            colors.warning_foreground,
            [colors.warning, colors.warning_hover, colors.warning_active],
            [
                colors.button_warning,
                colors.button_warning_hover,
                colors.button_warning_active,
                colors.button_warning_foreground,
            ],
        );
        check(
            "danger",
            contrast,
            colors.danger_foreground,
            [colors.danger, colors.danger_hover, colors.danger_active],
            [
                colors.button_danger,
                colors.button_danger_hover,
                colors.button_danger_active,
                colors.button_danger_foreground,
            ],
        );
        check(
            "info",
            contrast,
            colors.info_foreground,
            [colors.info, colors.info_hover, colors.info_active],
            [
                colors.button_info,
                colors.button_info_hover,
                colors.button_info_active,
                colors.button_info_foreground,
            ],
        );
    }
    // The light shades come from the same rule for every status.
    let theme = Theme::new(ThemeOptions::default());
    let base = theme.color(ColorToken::Success);
    let hover = gpui_component::Colorize::lighten(&base, 0.08);
    assert_eq!(kit_colors(ThemeOptions::default()).success_hover, hover);
}

/// The primary and secondary Kit buttons are the native ones (`styles::button`): same
/// backgrounds, same text. Kit's one text per button is the native resting text, so the default
/// primary hover is the darker `AccentFillDeep` where the native one lightens and swaps its text.
#[test]
fn kit_primary_and_secondary_buttons_mirror_the_native_ones() {
    let theme = Theme::new(ThemeOptions::default());
    let colors = kit_colors(ThemeOptions::default());
    let native = button(&theme, ButtonVariant::Primary, ButtonSize::Regular);
    let hover = theme.color(ColorToken::AccentFillDeep);
    assert_eq!(colors.button_primary, native.background);
    assert_eq!(colors.button_primary_hover, hover);
    assert_eq!(colors.button_primary_foreground, native.foreground);
    assert_eq!(colors.primary, native.background);
    assert_eq!(colors.primary_hover, hover);
    assert_eq!(colors.primary_foreground, native.foreground);
    let high = ThemeOptions {
        contrast: Contrast::High,
        ..ThemeOptions::default()
    };
    let native_high = button(
        &Theme::new(high),
        ButtonVariant::Primary,
        ButtonSize::Regular,
    );
    assert_eq!(kit_colors(high).primary_hover, native_high.background_hover);

    let native = button(&theme, ButtonVariant::Secondary, ButtonSize::Regular);
    for (background, hover, text) in [
        (
            colors.secondary,
            colors.secondary_hover,
            colors.secondary_foreground,
        ),
        (colors.button, colors.button_hover, colors.button_foreground),
        (
            colors.button_secondary,
            colors.button_secondary_hover,
            colors.button_secondary_foreground,
        ),
    ] {
        assert_eq!(background, native.background);
        assert_eq!(hover, native.background_hover);
        assert_eq!(text, native.foreground);
    }
}

/// Every viewport on either side of Classic's `max-width` and `max-height` blocks, and no
/// window at all (before the first one opens).
const VIEWPORTS: [Option<(f32, f32)>; 5] = [
    None,
    Some((1360., 900.)),
    Some((900., 900.)),
    Some((900., 820.)),
    Some((800., 700.)),
];

/// The Kit mapping is applied once at startup, so every token it reads must resolve the same
/// at every breakpoint. Fails the moment a window-size-dependent token is mapped.
#[test]
fn mapped_tokens_ignore_the_window_size() {
    for (high_contrast, controller_mode) in CONDITIONS {
        let resolve = |viewport| {
            TokenValues::resolve(&Conditions {
                high_contrast,
                controller_mode,
                viewport,
            })
        };
        let reference = resolve(None);
        for viewport in VIEWPORTS {
            let values = resolve(viewport);
            for token in COLORS {
                assert_eq!(
                    values.color(*token),
                    reference.color(*token),
                    "{token:?} at {viewport:?}"
                );
            }
            for token in LENGTHS {
                assert_eq!(
                    values.length(*token),
                    reference.length(*token),
                    "{token:?} at {viewport:?}"
                );
            }
        }
    }
}

/// Every read goes through the lists, so a token mapped without being listed fails fast (in
/// these tests, which run the whole mapping) instead of going stale on the first resize.
#[test]
#[should_panic(expected = "SurfaceStrong is not listed in COLORS")]
fn reading_an_unlisted_colour_fails_fast() {
    color(
        &Theme::new(ThemeOptions::default()),
        ColorToken::SurfaceStrong,
    );
}

#[test]
#[should_panic(expected = "RadiusMd is not listed in LENGTHS")]
fn reading_an_unlisted_length_fails_fast() {
    length(&Theme::new(ThemeOptions::default()), LengthToken::RadiusMd);
}

/// The same invariant over the whole mapping, as `apply` sees it through a `Theme`.
#[test]
fn mapped_kit_colours_ignore_the_window_size() {
    for (high_contrast, controller_mode) in CONDITIONS {
        let theme = Theme::new(ThemeOptions {
            contrast: if high_contrast {
                Contrast::High
            } else {
                Contrast::Standard
            },
            controller_mode,
            ..ThemeOptions::default()
        });
        let mut reference = ThemeColor::default();
        map_colors(&theme, &mut reference);
        for (width, height) in [(1360., 900.), (900., 900.), (900., 820.), (800., 700.)] {
            let mut resized = ThemeColor::default();
            map_colors(
                &theme.with_viewport(size(px(width), px(height))),
                &mut resized,
            );
            assert_eq!(resized, reference, "{width}x{height}");
        }
    }
}

/// `apply` goes through `Theme::update`, so the mapping reaches the tokens Kit widgets fill
/// from, not only the solid colours.
#[gpui::test]
fn apply_reaches_kits_reconciled_tokens(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_component::Theme::change(ThemeMode::Dark, None, cx);
        let theme = Theme::new(ThemeOptions::default());
        apply(&theme, cx);

        let kit = gpui_component::Theme::global(cx);
        let accent = theme.color(ColorToken::AccentFill);
        assert_eq!(kit.colors.primary, accent);
        assert_eq!(kit.tokens.primary.color, kit.colors.primary);
        assert_eq!(kit.tokens.button_primary.color, accent);
        let primary_text = button(&theme, ButtonVariant::Primary, ButtonSize::Regular).foreground;
        assert_eq!(kit.colors.primary_foreground, primary_text);
        assert_eq!(kit.tokens.primary_foreground.color, primary_text);
        assert_eq!(kit.tokens.button_primary_foreground.color, primary_text);
        assert_eq!(
            kit.tokens.success_foreground.color,
            kit.colors.success_foreground
        );
    });
}
