//! Starts GPUI Kit on the embedded fonts.
//!
//! The native UI draws in its embedded Inter and JetBrains Mono, so it needs no system font for
//! its own text. GPUI Kit's default theme font is gpui's virtual `.SystemUIFont`, and starting
//! Kit resolves it: gpui panics when neither that name nor any family on its fallback list
//! (Noto Sans, DejaVu Sans, Cantarell, Ubuntu, …) is installed (YAN-3086). So the embedded faces
//! are registered and named as Kit's fonts before Kit starts, and Kit never asks for a system
//! font.

use crosshook_widgets::theme::fonts::{self, MONO_FAMILY, UI_FAMILY};
use gpui::App;
use gpui_component::{Theme, ThemeMode, ThemeRegistry};

/// Registers the embedded faces and starts GPUI Kit with them as its theme fonts. Call once,
/// before the CrossHook theme is applied (`kit_theme::apply` names the same families).
pub fn start_kit(cx: &mut App) {
    if let Err(error) = fonts::register(cx) {
        // gpui then draws the families below with its own fallback fonts.
        tracing::warn!(%error, "embedded fonts could not be loaded");
    }
    // Kit builds its global theme only when none exists, so this one, with the embedded
    // families, is the theme Kit starts on. Its theme files name no font, so loading one keeps
    // these.
    let mut theme = Theme::default();
    theme.font_family = UI_FAMILY.into();
    theme.mono_font_family = MONO_FAMILY.into();
    cx.set_global(theme);
    gpui_kit::init(cx);
    // Kit takes its light and dark themes from its registry only when it builds the global
    // itself; point the pre-set theme at them and load the light one again, which leaves Kit
    // where its own start would (`gpui_component::theme::init`), with the embedded fonts.
    let registry = ThemeRegistry::global(cx);
    let (light, dark) = (
        registry.default_light_theme().clone(),
        registry.default_dark_theme().clone(),
    );
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    Theme::change(ThemeMode::Light, None, cx);
}
