//! Points GPUI Kit's theme at the CrossHook theme, so Kit widgets (inputs, selects, buttons,
//! scrollbars) draw with the same tokens and fonts as CrossHook's own widgets.

use crosshook_widgets::theme::fonts::{MONO_FAMILY, UI_FAMILY};
use crosshook_widgets::theme::styles::{contrast_ratio, readable_on};
use crosshook_widgets::theme::{ColorToken, LengthToken, TextSize, Theme};
use gpui::{App, Hsla, Pixels};
use gpui_component::{Colorize as _, ThemeColor};

#[cfg(test)]
#[path = "kit_theme_tests.rs"]
mod tests;

/// Every colour token `apply` reads. The Kit mapping is applied at startup and again when an
/// option changes, never on resize, so a token that changed with the window size would go
/// stale; `kit_theme_tests` resolves this list at every breakpoint to prove none does.
const COLORS: &[ColorToken] = &[
    ColorToken::Accent,
    ColorToken::AccentFill,
    ColorToken::AccentFillDeep,
    ColorToken::AccentSoft,
    ColorToken::AccentStrong,
    ColorToken::Bg,
    ColorToken::BgElevated,
    ColorToken::Border,
    ColorToken::BorderStrong,
    ColorToken::Danger,
    ColorToken::Info,
    ColorToken::OnAccentFill,
    ColorToken::OnAccentStrong,
    ColorToken::OnError,
    ColorToken::OnSuccess,
    ColorToken::Success,
    ColorToken::Surface,
    ColorToken::Surface1,
    ColorToken::Text,
    ColorToken::TextMuted,
    ColorToken::Warning,
];

/// WCAG AA contrast for body text.
const WCAG_AA_TEXT: f32 = 4.5;

/// Every length token `apply` reads; the same invariant as [`COLORS`].
const LENGTHS: &[LengthToken] = &[LengthToken::RadiusSm, LengthToken::RadiusLg];

/// Copies `theme`'s colours, fonts and radii into GPUI Kit's global theme. Call after
/// `gpui_component::Theme::change` and whenever the theme's options change. None of the mapped
/// tokens depends on the window size (see [`COLORS`]), so `Theme::sync_viewport` needs no
/// re-apply on resize.
///
/// The edit goes through `Theme::update`, never `Theme::global_mut`: Kit keeps each colour
/// twice, as the solid `colors` and as the renderable `tokens` its widgets fill from (a primary
/// button paints `tokens.button_primary` but writes its text in `button_primary_foreground`),
/// and the Base layer keeps a third copy for the scrollbar. `global_mut` leaves both stale, so
/// a colour written that way never reaches a Kit button's background; `update` reconciles them
/// with `colors` after the edit and refreshes every window.
pub fn apply(theme: &Theme, cx: &mut App) {
    gpui_component::Theme::update(cx, |kit| {
        kit.font_family = UI_FAMILY.into();
        kit.mono_font_family = MONO_FAMILY.into();
        kit.font_size = theme.text_size(TextSize::Base);
        kit.mono_font_size = theme.text_size(TextSize::Md);
        kit.radius = length(theme, LengthToken::RadiusSm);
        kit.radius_lg = length(theme, LengthToken::RadiusLg);
        map_colors(theme, &mut kit.colors);
    });
}

/// Writes every colour CrossHook maps into `colors`; the other slots keep whatever Kit's own
/// theme gave them.
fn map_colors(theme: &Theme, colors: &mut ThemeColor) {
    let c = |token| color(theme, token);
    colors.background = c(ColorToken::Bg);
    colors.foreground = c(ColorToken::Text);
    colors.border = c(ColorToken::BorderStrong);
    colors.input = c(ColorToken::BorderStrong);
    colors.ring = c(ColorToken::AccentStrong);
    colors.caret = c(ColorToken::AccentStrong);
    colors.selection = c(ColorToken::AccentSoft);
    colors.accent = c(ColorToken::AccentSoft);
    colors.accent_foreground = c(ColorToken::Text);
    colors.muted = c(ColorToken::Surface1);
    colors.muted_foreground = c(ColorToken::TextMuted);
    colors.popover = c(ColorToken::BgElevated);
    colors.popover_foreground = c(ColorToken::Text);
    colors.list = c(ColorToken::Surface);
    colors.list_hover = c(ColorToken::Surface1);
    colors.list_active = c(ColorToken::AccentSoft);
    colors.list_active_border = c(ColorToken::AccentStrong);
    colors.scrollbar_thumb = c(ColorToken::BorderStrong);
    colors.link = c(ColorToken::AccentStrong);
    colors.link_hover = c(ColorToken::AccentStrong);
    colors.link_active = c(ColorToken::AccentStrong);
    colors.window_border = c(ColorToken::Border);

    // The primary and secondary buttons mirror `crosshook_widgets::theme::styles::controls::
    // button`: a primary action is the solid accent fill under the text that reads best on it,
    // and a secondary one is a surface that lifts on hover under `Text`. Kit has one foreground
    // per button, so it applies to every state, and the primary hover is chosen to keep it
    // readable (see `primary_hover`). The status buttons below are solid where the native ones
    // are tinted: Kit's slots have no text colour that would read on a tint.
    let (primary, primary_text) =
        solid_with_text(theme, ColorToken::AccentFill, ColorToken::OnAccentFill);
    let primary_hover = primary_hover(theme, primary_text);
    colors.primary = primary;
    colors.primary_hover = primary_hover;
    colors.primary_active = primary_hover;
    colors.primary_foreground = primary_text;
    colors.button_primary = primary;
    colors.button_primary_hover = primary_hover;
    colors.button_primary_active = primary_hover;
    colors.button_primary_foreground = primary_text;

    let (secondary, secondary_hover, secondary_text) = (
        c(ColorToken::Surface1),
        c(ColorToken::BgElevated),
        c(ColorToken::Text),
    );
    colors.secondary = secondary;
    colors.secondary_hover = secondary_hover;
    colors.secondary_active = secondary_hover;
    colors.secondary_foreground = secondary_text;
    colors.button = secondary;
    colors.button_hover = secondary_hover;
    colors.button_active = secondary_hover;
    colors.button_foreground = secondary_text;
    colors.button_secondary = secondary;
    colors.button_secondary_hover = secondary_hover;
    colors.button_secondary_active = secondary_hover;
    colors.button_secondary_foreground = secondary_text;

    // A Kit status colour fills its own resting, hover and active slots and its button's three
    // states. Kit has one text colour per status, so it is the text that reads best on the
    // resting colour; the hover and pressed shades are that colour lightened, which keeps the
    // text readable (it is `Bg` on every status colour in both themes, and a lighter
    // background only increases that contrast).
    let s = status(theme, ColorToken::Success, ColorToken::OnSuccess);
    (
        colors.success,
        colors.success_hover,
        colors.success_active,
        colors.success_foreground,
    ) = (s.base, s.hover, s.active, s.text);
    (
        colors.button_success,
        colors.button_success_hover,
        colors.button_success_active,
        colors.button_success_foreground,
    ) = (s.base, s.hover, s.active, s.text);

    let s = status(theme, ColorToken::Warning, ColorToken::OnAccentStrong);
    (
        colors.warning,
        colors.warning_hover,
        colors.warning_active,
        colors.warning_foreground,
    ) = (s.base, s.hover, s.active, s.text);
    (
        colors.button_warning,
        colors.button_warning_hover,
        colors.button_warning_active,
        colors.button_warning_foreground,
    ) = (s.base, s.hover, s.active, s.text);

    let s = status(theme, ColorToken::Danger, ColorToken::OnError);
    (
        colors.danger,
        colors.danger_hover,
        colors.danger_active,
        colors.danger_foreground,
    ) = (s.base, s.hover, s.active, s.text);
    (
        colors.button_danger,
        colors.button_danger_hover,
        colors.button_danger_active,
        colors.button_danger_foreground,
    ) = (s.base, s.hover, s.active, s.text);

    let s = status(theme, ColorToken::Info, ColorToken::OnAccentStrong);
    (
        colors.info,
        colors.info_hover,
        colors.info_active,
        colors.info_foreground,
    ) = (s.base, s.hover, s.active, s.text);
    (
        colors.button_info,
        colors.button_info_hover,
        colors.button_info_active,
        colors.button_info_foreground,
    ) = (s.base, s.hover, s.active, s.text);
}

/// How much lighter a status colour is under the pointer, and while pressed (Kit's own
/// `Colorize::lighten`).
const STATUS_HOVER_LIGHTEN: f32 = 0.08;
const STATUS_ACTIVE_LIGHTEN: f32 = 0.16;

/// One status colour as Kit uses it: the resting colour, its hover and pressed shades, and
/// the text that reads best on it.
struct StatusColors {
    base: Hsla,
    hover: Hsla,
    active: Hsla,
    text: Hsla,
}

fn status(theme: &Theme, base: ColorToken, on: ColorToken) -> StatusColors {
    let (base, text) = solid_with_text(theme, base, on);
    StatusColors {
        base,
        hover: base.lighten(STATUS_HOVER_LIGHTEN),
        active: base.lighten(STATUS_ACTIVE_LIGHTEN),
        text,
    }
}

/// A solid CrossHook colour and the text that reads best on it: the `on` token Classic pairs
/// with it (`OnAccentStrong` where Classic has none) or `Bg`, whichever contrasts more. Stated
/// once here so every Kit foreground follows the native primary button's rule.
/// Kit's primary hover and pressed fill. Kit keeps one primary text colour for every state, so
/// the hover is the native one (`AccentStrong`) only when that text still reads on it; white on
/// the default `AccentStrong` is 2.7:1, so the default theme darkens to `AccentFillDeep`.
fn primary_hover(theme: &Theme, text: Hsla) -> Hsla {
    let strong = color(theme, ColorToken::AccentStrong);
    if contrast_ratio(text, strong) >= WCAG_AA_TEXT {
        strong
    } else {
        color(theme, ColorToken::AccentFillDeep)
    }
}

fn solid_with_text(theme: &Theme, background: ColorToken, on: ColorToken) -> (Hsla, Hsla) {
    let background = color(theme, background);
    let text = readable_on(background, [color(theme, on), color(theme, ColorToken::Bg)]);
    (background, text)
}

/// `theme`'s colour for `token`, which [`COLORS`] must list: every colour the mapping reads
/// goes through here, so a token that is read but not listed fails the tests.
fn color(theme: &Theme, token: ColorToken) -> Hsla {
    assert!(COLORS.contains(&token), "{token:?} is not listed in COLORS");
    theme.color(token)
}

/// `theme`'s length for `token`, which [`LENGTHS`] must list (see [`color`]).
fn length(theme: &Theme, token: LengthToken) -> Pixels {
    assert!(
        LENGTHS.contains(&token),
        "{token:?} is not listed in LENGTHS"
    );
    theme.length(token)
}
