//! Buttons and inputs.

use gpui::{FontWeight, Hsla, Pixels, Styled};

use super::{
    fade, readable_on, BORDER, BUTTON_COMPACT_PADDING_X, BUTTON_PADDING_X, INPUT_PADDING_X,
    PRIMARY_BORDER, TINT_BACKGROUND, TINT_BORDER, TINT_HOVER,
};
use crate::theme::{ColorToken, LengthToken, TextSize, Theme};

/// Button variants (Classic `.crosshook-button` and its modifiers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The main action: solid accent.
    Primary,
    /// A neutral action on a border.
    Secondary,
    /// A low-emphasis action: transparent with a faint border.
    Ghost,
    /// An action that needs care.
    Warning,
    /// A destructive action.
    Danger,
}

impl ButtonVariant {
    pub const ALL: [ButtonVariant; 5] = [
        ButtonVariant::Primary,
        ButtonVariant::Secondary,
        ButtonVariant::Ghost,
        ButtonVariant::Warning,
        ButtonVariant::Danger,
    ];
}

/// Button size: regular controls use the touch-target height, compact ones the compact height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Regular,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonStyle {
    pub background: Hsla,
    pub background_hover: Hsla,
    pub border: Hsla,
    pub foreground: Hsla,
    /// Text colour over `background_hover` (they differ for primary buttons).
    pub foreground_hover: Hsla,
    pub radius: Pixels,
    pub min_height: Pixels,
    pub padding_x: Pixels,
    pub border_width: Pixels,
    pub text_size: Pixels,
    pub weight: FontWeight,
}

impl ButtonStyle {
    /// Sets background, border, text colour, radius, height and padding (not hover: gpui
    /// needs the element's id for that; use `background_hover` and `foreground_hover` in
    /// `.hover()`).
    pub fn apply<E: Styled>(&self, element: E) -> E {
        element
            .bg(self.background)
            .border_color(self.border)
            .border(self.border_width)
            .text_color(self.foreground)
            .rounded(self.radius)
            .min_h(self.min_height)
            .px(self.padding_x)
            .text_size(self.text_size)
            .font_weight(self.weight)
    }
}

/// A warning or danger button's colours from its base colour: the background, hover and border
/// tints, then the full-strength text colour. Classic tints each variant the same way
/// (`.crosshook-button--warning`, `.crosshook-button--danger`).
fn tinted(base: Hsla) -> (Hsla, Hsla, Hsla, Hsla) {
    (
        fade(base, TINT_BACKGROUND),
        fade(base, TINT_HOVER),
        fade(base, TINT_BORDER),
        base,
    )
}

pub fn button(theme: &Theme, variant: ButtonVariant, size: ButtonSize) -> ButtonStyle {
    let c = |t| theme.color(t);
    let primary_text = [c(ColorToken::OnAccentStrong), c(ColorToken::Bg)];
    let (background, background_hover, border, foreground) = match variant {
        ButtonVariant::Primary => (
            // The fill, not the accent: white on the accent is 4.3:1, under WCAG AA.
            c(ColorToken::AccentFill),
            c(ColorToken::AccentStrong),
            fade(c(ColorToken::Accent), PRIMARY_BORDER),
            // Classic keeps white text, which fails contrast on the high-contrast yellow.
            readable_on(c(ColorToken::AccentFill), primary_text),
        ),
        ButtonVariant::Secondary => (
            c(ColorToken::Surface1),
            c(ColorToken::BgElevated),
            c(ColorToken::BorderStrong),
            c(ColorToken::Text),
        ),
        ButtonVariant::Ghost => (
            fade(c(ColorToken::Text), 0.0),
            c(ColorToken::AccentSoft),
            c(ColorToken::BorderMuted),
            c(ColorToken::TextMuted),
        ),
        ButtonVariant::Warning => tinted(c(ColorToken::Warning)),
        ButtonVariant::Danger => tinted(c(ColorToken::Danger)),
    };
    // White on Classic's lighter hover accent is 2.7:1; pick the readable text for it too.
    let foreground_hover = if variant == ButtonVariant::Primary {
        readable_on(background_hover, primary_text)
    } else {
        foreground
    };
    let (min_height, padding_x, text) = match size {
        ButtonSize::Regular => (
            theme.length(LengthToken::TouchTargetMin),
            BUTTON_PADDING_X,
            TextSize::Base,
        ),
        ButtonSize::Compact => (
            theme.length(LengthToken::TouchTargetCompact),
            BUTTON_COMPACT_PADDING_X,
            TextSize::Md,
        ),
    };
    ButtonStyle {
        background,
        background_hover,
        border,
        foreground,
        foreground_hover,
        radius: theme.length(LengthToken::RadiusMd),
        min_height,
        padding_x: theme.spacing(padding_x),
        border_width: theme.scaled(BORDER),
        text_size: theme.text_size(text),
        weight: if variant == ButtonVariant::Ghost {
            FontWeight::MEDIUM
        } else {
            FontWeight::BOLD
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputStyle {
    pub background: Hsla,
    pub border: Hsla,
    pub border_focused: Hsla,
    pub border_invalid: Hsla,
    pub foreground: Hsla,
    pub placeholder: Hsla,
    pub radius: Pixels,
    pub min_height: Pixels,
    pub padding_x: Pixels,
    pub border_width: Pixels,
}

impl InputStyle {
    pub fn apply<E: Styled>(&self, element: E) -> E {
        element
            .bg(self.background)
            .border(self.border_width)
            .border_color(self.border)
            .text_color(self.foreground)
            .rounded(self.radius)
            .min_h(self.min_height)
            .px(self.padding_x)
    }
}

/// Text inputs, selects and number fields (`.crosshook-input`).
pub fn input(theme: &Theme) -> InputStyle {
    InputStyle {
        background: theme.color(ColorToken::SurfaceStrong),
        border: theme.color(ColorToken::BorderStrong),
        border_focused: theme.color(ColorToken::AccentStrong),
        border_invalid: theme.color(ColorToken::Danger),
        foreground: theme.color(ColorToken::Text),
        placeholder: theme.color(ColorToken::TextSubtle),
        radius: theme.length(LengthToken::RadiusMd),
        min_height: theme.length(LengthToken::TouchTargetMin),
        padding_x: theme.spacing(INPUT_PADDING_X),
        border_width: theme.scaled(BORDER),
    }
}
