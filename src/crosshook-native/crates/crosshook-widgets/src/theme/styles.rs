//! Style functions: what each widget variant looks like under a [`Theme`].
//!
//! Each function returns plain values (colours, sizes, an optional static shadow), and each
//! style has an `apply` that sets them on any gpui [`Styled`] element. They mirror Classic's
//! `theme.css` classes with the performance rules of [`super`]: solid colours instead of
//! gradients, no blur, and shadows only on containers.

use gpui::{px, BoxShadow, FontWeight, Hsla, Pixels, Styled};

use super::fonts::{MONO_FAMILY, UI_FAMILY};
use super::{ColorToken, LengthToken, ShadowToken, TextSize, Theme};
use crate::icons::Icon;

/// Border width of controls and surfaces, in logical pixels.
const BORDER: f32 = 1.0;

/// `color` with its alpha multiplied by `alpha`.
fn fade(color: Hsla, alpha: f32) -> Hsla {
    Hsla {
        a: color.a * alpha,
        ..color
    }
}

/// WCAG relative luminance of an opaque colour.
fn luminance(color: Hsla) -> f32 {
    let rgb = color.to_rgb();
    let lin = |c: f32| {
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb.r) + 0.7152 * lin(rgb.g) + 0.0722 * lin(rgb.b)
}

/// WCAG contrast ratio between two opaque colours.
pub fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Whichever of `candidates` reads best on `background`.
fn readable_on(background: Hsla, candidates: [Hsla; 2]) -> Hsla {
    if contrast_ratio(candidates[0], background) >= contrast_ratio(candidates[1], background) {
        candidates[0]
    } else {
        candidates[1]
    }
}

// ── Buttons ──────────────────────────────────────────────────────────────────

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
    pub radius: Pixels,
    pub min_height: Pixels,
    pub padding_x: Pixels,
    pub border_width: Pixels,
    pub text_size: Pixels,
    pub weight: FontWeight,
}

impl ButtonStyle {
    /// Sets background, border, text colour, radius, height and padding (not hover: gpui
    /// needs the element's id for that; use `background_hover` in `.hover()`).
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

pub fn button(theme: &Theme, variant: ButtonVariant, size: ButtonSize) -> ButtonStyle {
    let c = |t| theme.color(t);
    let (background, background_hover, border, foreground) = match variant {
        ButtonVariant::Primary => (
            c(ColorToken::Accent),
            c(ColorToken::AccentStrong),
            fade(c(ColorToken::Accent), 0.45),
            // Classic keeps white text, which fails contrast on the high-contrast yellow.
            readable_on(
                c(ColorToken::Accent),
                [c(ColorToken::OnAccentStrong), c(ColorToken::Bg)],
            ),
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
        ButtonVariant::Warning => (
            fade(c(ColorToken::Warning), 0.16),
            fade(c(ColorToken::Warning), 0.26),
            fade(c(ColorToken::Warning), 0.28),
            c(ColorToken::Warning),
        ),
        ButtonVariant::Danger => (
            fade(c(ColorToken::Danger), 0.16),
            fade(c(ColorToken::Danger), 0.26),
            fade(c(ColorToken::Danger), 0.28),
            c(ColorToken::Danger),
        ),
    };
    let (min_height, padding_x, text) = match size {
        ButtonSize::Regular => (
            theme.length(LengthToken::TouchTargetMin),
            18.0,
            TextSize::Base,
        ),
        ButtonSize::Compact => (
            theme.length(LengthToken::TouchTargetCompact),
            14.0,
            TextSize::Md,
        ),
    };
    ButtonStyle {
        background,
        background_hover,
        border,
        foreground,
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

// ── Surfaces ─────────────────────────────────────────────────────────────────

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

// ── Tones (chips, badges, banners) ───────────────────────────────────────────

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
        background: fade(base, 0.12),
        border: fade(base, 0.28),
    }
}

// ── Text ─────────────────────────────────────────────────────────────────────

/// Text roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// Page title.
    Title,
    /// Section heading.
    Heading,
    /// Small uppercase label above a heading (`.crosshook-heading-eyebrow`).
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

// ── Inputs ───────────────────────────────────────────────────────────────────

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
        padding_x: theme.spacing(14.0),
        border_width: theme.scaled(BORDER),
    }
}

// ── Icons ────────────────────────────────────────────────────────────────────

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
