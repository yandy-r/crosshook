//! Text roles and icons.

use gpui::{FontWeight, Hsla, Pixels, Styled};

use crate::icons::Icon;
use crate::theme::fonts::{MONO_FAMILY, UI_FAMILY};
use crate::theme::{ColorToken, TextSize, Theme};

/// Text roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// Page title.
    Title,
    /// Section heading.
    Heading,
    /// Small label above a heading (`.crosshook-heading-eyebrow`); callers pass uppercase text,
    /// since gpui has no text transform.
    Eyebrow,
    Body,
    Muted,
    Subtle,
    Caption,
    /// Logs, paths and command lines.
    Mono,
}

impl TextRole {
    pub const ALL: [TextRole; 8] = [
        TextRole::Title,
        TextRole::Heading,
        TextRole::Eyebrow,
        TextRole::Body,
        TextRole::Muted,
        TextRole::Subtle,
        TextRole::Caption,
        TextRole::Mono,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub family: &'static str,
    pub size: Pixels,
    pub weight: FontWeight,
    pub color: Hsla,
}

impl TextStyle {
    pub fn apply<E: Styled>(&self, element: E) -> E {
        element
            .font_family(self.family)
            .text_size(self.size)
            .font_weight(self.weight)
            .text_color(self.color)
    }
}

pub fn text(theme: &Theme, role: TextRole) -> TextStyle {
    let c = |t| theme.color(t);
    let (family, size, weight, color) = match role {
        TextRole::Title => (
            UI_FAMILY,
            TextSize::Xxl,
            FontWeight::BOLD,
            c(ColorToken::Text),
        ),
        TextRole::Heading => (
            UI_FAMILY,
            TextSize::Xl,
            FontWeight::SEMIBOLD,
            c(ColorToken::Text),
        ),
        TextRole::Eyebrow => (
            UI_FAMILY,
            TextSize::Sm,
            FontWeight::BOLD,
            c(ColorToken::AccentStrong),
        ),
        TextRole::Body => (
            UI_FAMILY,
            TextSize::Base,
            FontWeight::NORMAL,
            c(ColorToken::Text),
        ),
        TextRole::Muted => (
            UI_FAMILY,
            TextSize::Base,
            FontWeight::NORMAL,
            c(ColorToken::TextMuted),
        ),
        TextRole::Subtle => (
            UI_FAMILY,
            TextSize::Md,
            FontWeight::NORMAL,
            c(ColorToken::TextSubtle),
        ),
        TextRole::Caption => (
            UI_FAMILY,
            TextSize::Sm,
            FontWeight::MEDIUM,
            c(ColorToken::TextMuted),
        ),
        TextRole::Mono => (
            MONO_FAMILY,
            TextSize::Md,
            FontWeight::NORMAL,
            c(ColorToken::Text),
        ),
    };
    TextStyle {
        family,
        size: theme.text_size(size),
        weight,
        color,
    }
}

/// Icon sizes, in logical pixels before UI scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconSize {
    /// 14px: inline with small text.
    Sm,
    /// 18px: buttons and list rows.
    Md,
    /// 22px: sidebar and toolbar.
    Lg,
    /// 120px: route banner illustrations (`Icon::Art*`).
    Banner,
}

impl IconSize {
    pub const fn logical(self) -> f32 {
        match self {
            IconSize::Sm => 14.0,
            IconSize::Md => 18.0,
            IconSize::Lg => 22.0,
            IconSize::Banner => 120.0,
        }
    }
}

/// `icon` as an `svg()` element sized for `size` and tinted with `color`.
pub fn icon(theme: &Theme, icon: Icon, size: IconSize, color: ColorToken) -> gpui::Svg {
    icon.element()
        .size(theme.scaled(size.logical()))
        .text_color(theme.color(color))
}
