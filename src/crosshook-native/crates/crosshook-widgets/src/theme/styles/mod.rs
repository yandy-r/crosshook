//! Style functions: what each widget variant looks like under a [`super::Theme`].
//!
//! Each function returns plain values (colours, sizes, an optional static shadow), and each
//! style has an `apply` that sets them on any [`gpui::Styled`] element. They follow the
//! performance rules of [`super`]: solid colours instead of gradients, no blur, and shadows only
//! on containers.

mod containers;
mod controls;
mod typography;

use gpui::Hsla;

pub use containers::{surface, tone, SurfaceKind, SurfaceStyle, Tone, ToneStyle};
pub use controls::{button, input, ButtonSize, ButtonStyle, ButtonVariant, InputStyle};
pub use typography::{icon, text, IconSize, TextRole, TextStyle};

/// Border width of controls and surfaces, in logical pixels.
pub(super) const BORDER: f32 = 1.0;

/// Primary button border: the accent colour at this alpha.
pub(super) const PRIMARY_BORDER: f32 = 0.45;

/// Warning and danger button background tint (one alpha for both).
pub(super) const TINT_BACKGROUND: f32 = 0.16;
/// Warning and danger button hover tint: the native theme uses no brightness filters, so the
/// hover state is a stronger tint of the same colour.
pub(super) const TINT_HOVER: f32 = 0.26;
/// Warning and danger button border tint (one alpha for both).
pub(super) const TINT_BORDER: f32 = 0.28;

/// Status chip background tint, the same for every tone, the accent tone included.
pub(super) const TONE_BACKGROUND: f32 = 0.12;
/// Status chip border tint, the same for every tone.
pub(super) const TONE_BORDER: f32 = 0.28;

/// Regular button inline padding, in logical pixels.
pub(super) const BUTTON_PADDING_X: f32 = 18.0;
/// Compact button inline padding, in logical pixels (the ghost button's padding).
pub(super) const BUTTON_COMPACT_PADDING_X: f32 = 14.0;
/// Input inline padding, in logical pixels.
pub(super) const INPUT_PADDING_X: f32 = 14.0;

/// `color` with its alpha multiplied by `alpha`.
pub(super) fn fade(color: Hsla, alpha: f32) -> Hsla {
    Hsla {
        a: color.a * alpha,
        ..color
    }
}

/// WCAG relative luminance of an opaque colour.
fn luminance(color: Hsla) -> f32 {
    let rgb = color.to_rgb();
    let lin = |c: f32| {
        if c <= 0.040_45 {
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

/// Whichever of `candidates` reads best on `background`: the one with the higher WCAG contrast
/// ratio. Used for status text on the backgrounds the shell maps onto GPUI Kit.
pub fn readable_on(background: Hsla, candidates: [Hsla; 2]) -> Hsla {
    if contrast_ratio(candidates[0], background) >= contrast_ratio(candidates[1], background) {
        candidates[0]
    } else {
        candidates[1]
    }
}
