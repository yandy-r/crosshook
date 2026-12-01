//! Points GPUI Kit's theme at the CrossHook theme, so Kit widgets (inputs, selects, scrollbars)
//! draw with the same tokens and fonts as CrossHook's own widgets.

use crosshook_widgets::theme::fonts::{MONO_FAMILY, UI_FAMILY};
use crosshook_widgets::theme::{ColorToken, LengthToken, TextSize, Theme};
use gpui::App;

/// Copies `theme`'s colours, fonts and radii into GPUI Kit's global theme. Call after
/// `gpui_component::Theme::change` and whenever the theme's options change (none of the mapped
/// tokens depend on the window size, so `Theme::sync_viewport` needs no re-apply).
pub fn apply(theme: &Theme, cx: &mut App) {
    let c = |token| theme.color(token);
    let kit = gpui_component::Theme::global_mut(cx);
    kit.font_family = UI_FAMILY.into();
    kit.mono_font_family = MONO_FAMILY.into();
    kit.font_size = theme.text_size(TextSize::Base);
    kit.mono_font_size = theme.text_size(TextSize::Md);
    kit.radius = theme.length(LengthToken::RadiusSm);
    kit.radius_lg = theme.length(LengthToken::RadiusLg);
    let colors = &mut kit.colors;
    colors.background = c(ColorToken::Bg);
    colors.foreground = c(ColorToken::Text);
    colors.border = c(ColorToken::BorderStrong);
    colors.input = c(ColorToken::BorderStrong);
    colors.ring = c(ColorToken::AccentStrong);
    colors.caret = c(ColorToken::AccentStrong);
    colors.selection = c(ColorToken::AccentSoft);
    colors.accent = c(ColorToken::AccentSoft);
    colors.accent_foreground = c(ColorToken::Text);
    colors.primary = c(ColorToken::Accent);
    colors.primary_hover = c(ColorToken::AccentStrong);
    colors.primary_active = c(ColorToken::AccentStrong);
    colors.muted = c(ColorToken::Surface1);
    colors.muted_foreground = c(ColorToken::TextMuted);
    colors.popover = c(ColorToken::BgElevated);
    colors.popover_foreground = c(ColorToken::Text);
    colors.list = c(ColorToken::Surface);
    colors.list_hover = c(ColorToken::Surface1);
    colors.list_active = c(ColorToken::AccentSoft);
    colors.list_active_border = c(ColorToken::AccentStrong);
    colors.scrollbar_thumb = c(ColorToken::BorderStrong);
    colors.success = c(ColorToken::Success);
    colors.warning = c(ColorToken::Warning);
    colors.danger = c(ColorToken::Danger);
    colors.info = c(ColorToken::Info);
    colors.link = c(ColorToken::AccentStrong);
    colors.window_border = c(ColorToken::Border);
}
