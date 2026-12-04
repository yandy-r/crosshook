//! Widgets shared by surfaces.

use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{div, Div, InteractiveElement, ParentElement, SharedString, Stateful, Styled};

#[cfg(all(test, feature = "test-support"))]
mod harness;
pub mod nags;
pub mod platform_banner;

/// The compact count pill used by the Library toolbar and sidebar quick filters.
pub(crate) fn count_badge(theme: &Theme, id: &str, count: usize) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{id}.badge")))
        .px(theme.spacing(6.0))
        .rounded_full()
        .bg(theme.color(ColorToken::AccentFill))
        .text_color(theme.color(ColorToken::OnAccentFill))
        .text_size(theme.scaled(11.0))
        .child(count.to_string())
}

#[cfg(test)]
mod tests {
    use crosshook_widgets::theme::{styles::contrast_ratio, Contrast, ThemeOptions};

    use super::*;

    #[test]
    fn count_badge_text_is_readable() {
        for contrast in [Contrast::Standard, Contrast::High] {
            let theme = Theme::new(ThemeOptions {
                contrast,
                ..ThemeOptions::default()
            });
            let mut badge = count_badge(&theme, "count", 12);
            let style = badge.style();
            let fill = style
                .background
                .as_ref()
                .and_then(gpui::Fill::color)
                .and_then(|fill| fill.as_solid())
                .expect("count badge has a solid fill");
            let text = style.text.color.expect("count badge has a text colour");
            assert_eq!(fill, theme.color(ColorToken::AccentFill));
            assert_eq!(text, theme.color(ColorToken::OnAccentFill));
            let ratio = contrast_ratio(text, fill);
            assert!(ratio >= 4.5, "{contrast:?} count badge: {ratio:.2}:1");
        }
    }
}
