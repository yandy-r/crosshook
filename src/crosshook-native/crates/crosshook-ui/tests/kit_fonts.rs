//! YAN-3086: the native UI starts on a host whose only system font is none of the families
//! gpui falls back to (`.SystemUIFont`, Noto Sans, DejaVu Sans, Cantarell, Ubuntu, …).
//!
//! Its own test binary, with one test: GPUI Kit caches the installed font names once per
//! process, so the first Kit start decides what every later one sees.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use crosshook_ui::app::apply_theme;
use crosshook_ui::platform::kit_fonts::start_kit;
use crosshook_widgets::theme::fonts::{FACES, MONO_FAMILY, UI_FAMILY};
use crosshook_widgets::theme::ThemeOptions;
use gpui::{font, TestAppContext, TestDispatcher};

/// The family that stands in for the host's only system font. It is on no gpui fallback list.
const HOST_FAMILY: &str = MONO_FAMILY;

/// Linux's real text system (cosmic-text) with no system fonts, then one host font that gpui
/// does not fall back to: what a fontconfig listing only Liberation and Nerd Fonts looks like.
fn host_without_fallback_fonts() -> TestAppContext {
    let cx = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        None,
        Arc::new(gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
            "IBM Plex Sans",
        )),
    );
    let host = FACES
        .iter()
        .filter(|face| face.family == HOST_FAMILY)
        .map(|face| Cow::Borrowed(face.bytes))
        .collect();
    cx.update(|cx| cx.text_system().add_fonts(host))
        .expect("host font");
    cx
}

/// Startup (`start_kit`, then the theme) completes, GPUI Kit draws in the embedded families,
/// and Kit keeps its own registered light and dark themes.
#[test]
fn startup_needs_no_system_ui_font() {
    let cx = host_without_fallback_fonts();
    cx.update(|cx| {
        start_kit(cx);

        let registry = gpui_component::ThemeRegistry::global(cx);
        let (light, dark) = (
            registry.default_light_theme().clone(),
            registry.default_dark_theme().clone(),
        );
        let kit = gpui_component::Theme::global(cx);
        assert!(Rc::ptr_eq(&kit.light_theme, &light));
        assert!(Rc::ptr_eq(&kit.dark_theme, &dark));
        // Kit starts on the embedded families, before the CrossHook theme names them too.
        assert_eq!(kit.font_family.as_ref(), UI_FAMILY);
        assert_eq!(kit.mono_font_family.as_ref(), MONO_FAMILY);
        // ...on Kit's own light theme, as its own start leaves it.
        assert_eq!(kit.mode, gpui_component::ThemeMode::Light);
        let mut expected = gpui_component::Theme::default();
        expected.apply_config(&light);
        assert_eq!(kit.colors, expected.colors);

        apply_theme(ThemeOptions::default(), cx);

        let kit = gpui_component::Theme::global(cx);
        assert_eq!(kit.font_family.as_ref(), UI_FAMILY);
        assert_eq!(kit.mono_font_family.as_ref(), MONO_FAMILY);
        let text_system = cx.text_system();
        for family in [UI_FAMILY, MONO_FAMILY] {
            let id = text_system.resolve_font(&font(family));
            let resolved = text_system.get_font_for_id(id).expect("resolved font");
            assert_eq!(resolved.family.as_ref(), family);
        }
    });
}
