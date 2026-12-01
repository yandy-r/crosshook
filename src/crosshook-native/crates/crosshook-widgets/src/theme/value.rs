//! The data `tokens.rs` is made of: token expressions as Classic's CSS writes them, and the
//! CSS blocks (with the condition each one applies under).

use gpui::Rgba;

use super::tokens::{ColorToken, DurationToken, LengthToken, ShadowToken};

/// An sRGB colour from 8-bit channels and an alpha in `0.0..=1.0`.
pub const fn rgba8(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

/// A colour value: a literal, another token (`var()`), or `color-mix(in srgb, a p%, b)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorExpr {
    Lit(Rgba),
    Var(ColorToken),
    /// `color-mix(in srgb, first weight%, second)`; `weight` is the first colour's share.
    Mix(&'static ColorExpr, f32, &'static ColorExpr),
}

/// A length in logical pixels, or another length token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthExpr {
    Px(f32),
    Var(LengthToken),
}

/// A duration in milliseconds, or another duration token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DurationExpr {
    Ms(u32),
    #[allow(
        dead_code,
        reason = "emitted once variables.css uses var() for this kind"
    )]
    Var(DurationToken),
}

/// A single static box shadow, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowLit {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba,
}

/// A shadow value, or another shadow token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShadowExpr {
    Lit(ShadowLit),
    #[allow(
        dead_code,
        reason = "emitted once variables.css uses var() for this kind"
    )]
    Var(ShadowToken),
}

/// When a CSS block applies: every set field must hold (`max_*` are inclusive, as in CSS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Condition {
    pub high_contrast: bool,
    pub controller_mode: bool,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
}

/// One CSS block's declarations, by kind.
#[derive(Debug)]
pub struct Block {
    pub when: Condition,
    pub colors: &'static [(ColorToken, ColorExpr)],
    pub lengths: &'static [(LengthToken, LengthExpr)],
    pub durations: &'static [(DurationToken, DurationExpr)],
    pub shadows: &'static [(ShadowToken, ShadowExpr)],
}

/// `color-mix(in srgb, a weight, b)` per CSS Color 5: premultiplied interpolation in sRGB.
pub fn mix_srgb(a: Rgba, weight: f32, b: Rgba) -> Rgba {
    let (wa, wb) = (weight, 1.0 - weight);
    let alpha = a.a * wa + b.a * wb;
    if alpha <= f32::EPSILON {
        return Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
    }
    let channel = |ca: f32, cb: f32| (ca * a.a * wa + cb * b.a * wb) / alpha;
    Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: alpha,
    }
}
