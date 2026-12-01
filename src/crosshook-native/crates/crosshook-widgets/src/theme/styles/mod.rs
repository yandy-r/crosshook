//! Style functions: what each widget variant looks like under a [`super::Theme`].
//!
//! Each function returns plain values (colours, sizes, an optional static shadow), and each
//! style has an `apply` that sets them on any [`gpui::Styled`] element. They mirror Classic's
//! `theme.css` classes with the performance rules of [`super`]: solid colours instead of
//! gradients, no blur, and shadows only on containers.

mod containers;
mod controls;
mod typography;

use gpui::Hsla;

pub use containers::{surface, tone, SurfaceKind, SurfaceStyle, Tone, ToneStyle};
pub use controls::{button, input, ButtonSize, ButtonStyle, ButtonVariant, InputStyle};
pub use typography::{icon, text, IconSize, TextRole, TextStyle};

/// Border width of controls and surfaces, in logical pixels.
pub(super) const BORDER: f32 = 1.0;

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
pub(super) fn readable_on(background: Hsla, candidates: [Hsla; 2]) -> Hsla {
    if contrast_ratio(candidates[0], background) >= contrast_ratio(candidates[1], background) {
        candidates[0]
    } else {
        candidates[1]
    }
}
