//! Surfaces and status tones.

use gpui::{px, BoxShadow, Hsla, Pixels, Styled};

use super::{fade, BORDER, TONE_BACKGROUND, TONE_BORDER};
use crate::theme::{ColorToken, LengthToken, ShadowToken, Theme};

/// Container surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    /// The window background.
    Page,
    /// A padded section inside a page (`.crosshook-panel`).
    Panel,
    /// A primary card (`.crosshook-card`), the only in-page surface with a shadow.
    Card,
    /// A raised element: menus, popovers, toasts.
    Elevated,
    /// A modal dialog.
    Modal,
    /// A recessed area: inputs, code and log views.
    Inset,
}

impl SurfaceKind {
    pub const ALL: [SurfaceKind; 6] = [
        SurfaceKind::Page,
        SurfaceKind::Panel,
        SurfaceKind::Card,
        SurfaceKind::Elevated,
        SurfaceKind::Modal,
        SurfaceKind::Inset,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceStyle {
    pub background: Hsla,
    pub border: Option<Hsla>,
    pub border_width: Pixels,
    pub radius: Pixels,
    pub padding: Pixels,
    /// One static shadow for cards, modals and raised elements; `None` elsewhere.
    pub shadow: Option<BoxShadow>,
}

impl SurfaceStyle {
    pub fn apply<E: Styled>(&self, element: E) -> E {
        let mut element = element
            .bg(self.background)
            .rounded(self.radius)
            .p(self.padding);
        if let Some(border) = self.border {
            element = element.border(self.border_width).border_color(border);
        }
        if let Some(shadow) = &self.shadow {
            element = element.shadow(vec![shadow.clone()]);
        }
        element
    }
}

pub fn surface(theme: &Theme, kind: SurfaceKind) -> SurfaceStyle {
    let c = |t| theme.color(t);
    let border = Some(c(ColorToken::Border));
    let (background, border, radius, padding, shadow) = match kind {
        SurfaceKind::Page => (
            c(ColorToken::Bg),
            None,
            px(0.),
            theme.length(LengthToken::PagePadding),
            None,
        ),
        SurfaceKind::Panel => (
            c(ColorToken::Surface1),
            border,
            theme.length(LengthToken::RadiusLg),
            theme.length(LengthToken::PanelPadding),
            None,
        ),
        SurfaceKind::Card => (
            c(ColorToken::Surface1),
            border,
            theme.length(LengthToken::RadiusLg),
            theme.length(LengthToken::CardPadding),
            Some(theme.shadow(ShadowToken::Soft)),
        ),
        SurfaceKind::Elevated => (
            c(ColorToken::BgElevated),
            Some(c(ColorToken::BorderStrong)),
            theme.length(LengthToken::RadiusMd),
            theme.spacing(8.0),
            Some(theme.shadow(ShadowToken::Soft)),
        ),
        SurfaceKind::Modal => (
            c(ColorToken::BgElevated),
            Some(c(ColorToken::BorderStrong)),
            theme.length(LengthToken::RadiusLg),
            theme.length(LengthToken::ModalBodyPaddingInline),
            Some(theme.shadow(ShadowToken::Strong)),
        ),
        SurfaceKind::Inset => (
            c(ColorToken::SurfaceStrong),
            Some(c(ColorToken::BorderStrong)),
            theme.length(LengthToken::RadiusMd),
            theme.spacing(14.0),
            None,
        ),
    };
    SurfaceStyle {
        background,
        border,
        border_width: theme.scaled(BORDER),
        radius,
        padding,
        shadow,
    }
}

/// Status tones for chips, badges and banners (`.crosshook-status-chip--*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Info,
}

impl Tone {
    pub const ALL: [Tone; 6] = [
        Tone::Neutral,
        Tone::Accent,
        Tone::Success,
        Tone::Warning,
        Tone::Danger,
        Tone::Info,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneStyle {
    pub foreground: Hsla,
    pub background: Hsla,
    pub border: Hsla,
}

impl ToneStyle {
    pub fn apply<E: Styled>(&self, element: E) -> E {
        element
            .text_color(self.foreground)
            .bg(self.background)
            .border_color(self.border)
    }
}

pub fn tone(theme: &Theme, tone: Tone) -> ToneStyle {
    let base = match tone {
        Tone::Neutral => {
            return ToneStyle {
                foreground: theme.color(ColorToken::TextMuted),
                background: fade(theme.color(ColorToken::Text), 0.0),
                border: theme.color(ColorToken::BorderMuted),
            }
        }
        Tone::Accent => theme.color(ColorToken::AccentStrong),
        Tone::Success => theme.color(ColorToken::Success),
        Tone::Warning => theme.color(ColorToken::Warning),
        Tone::Danger => theme.color(ColorToken::Danger),
        Tone::Info => theme.color(ColorToken::Info),
    };
    ToneStyle {
        foreground: base,
        background: fade(base, TONE_BACKGROUND),
        border: fade(base, TONE_BORDER),
    }
}
