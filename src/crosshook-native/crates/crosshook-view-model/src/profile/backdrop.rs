//! Pure backdrop contrast for the pre-blurred art behind profile tabs.
//!
//! The caller supplies the art colour to test: the dominant colour while a
//! backdrop is pending, or the actual pre-blurred texture's conservative
//! darkest/brightest pixel once ready. A scrim in the theme's background colour
//! is painted over it and the tab text sits on the result. Text may be opaque
//! ([`backdrop_contrast`]) or composited from its real alpha
//! ([`backdrop_contrast_with_text_alpha`]). The search starts at Classic's scrim opacity (`0.84`,
//! opaque in high-contrast mode) and, only when the composited colour would
//! fail WCAG 2.1 AA for the body (4.5:1) or the large (3:1) text, raises the
//! opacity to `1.0` and then moves the scrim toward black or white, whichever
//! contrasts better with the body text, in fixed steps until both pass or the
//! scrim reaches that extreme. The result is deterministic, needs no I/O, GPUI
//! or theme types (the caller supplies the colours), and reports the ratios of
//! exactly the colour it tells the caller to paint.
//!
//! Ratios use the WCAG relative luminance: sRGB linearisation and the Rec. 709
//! primaries (0.2126, 0.7152, 0.0722). No BT.601 substitution.

/// An 8-bit sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// Black.
    pub const BLACK: Self = Self::new(0, 0, 0);
    /// White.
    pub const WHITE: Self = Self::new(255, 255, 255);

    /// A colour from its channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// A colour from `0xRRGGBB`.
    pub const fn from_hex(hex: u32) -> Self {
        Self::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }
}

/// Classic's scrim opacity over art in standard contrast mode.
pub const STANDARD_SCRIM_ALPHA: f32 = 0.84;
/// Scrim opacity in high-contrast mode: opaque.
pub const HIGH_CONTRAST_SCRIM_ALPHA: f32 = 1.0;
/// WCAG 2.1 AA minimum contrast for body text.
pub const MIN_BODY_RATIO: f32 = 4.5;
/// WCAG 2.1 AA minimum contrast for large text (18 pt, or 14 pt bold).
pub const MIN_LARGE_RATIO: f32 = 3.0;

/// Opacity steps from the standard scrim to opaque.
const ALPHA_STEPS: [f32; 5] = [0.84, 0.88, 0.92, 0.96, 1.0];
/// Steps in which the scrim moves to its extreme once opaque.
const TINT_STEPS: u32 = 16;

/// The scrim to paint over the blurred art, with the contrast it yields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackdropContrast {
    /// Scrim colour: the base, possibly moved toward black or white.
    pub scrim: Rgb,
    /// Scrim opacity over the art: `0.84..=1.0`, or exactly `1.0` in
    /// high-contrast mode.
    pub alpha: f32,
    /// What the text sits on: the dominant colour under the scrim, rounded
    /// to 8 bits.
    pub composite: Rgb,
    /// Contrast ratio of the body text on `composite`.
    pub body_ratio: f32,
    /// Contrast ratio of the large text on `composite`.
    pub large_ratio: f32,
}

/// WCAG relative luminance of `colour`: 0 for black, 1 for white.
pub fn relative_luminance(colour: Rgb) -> f32 {
    fn linear(channel: u8) -> f32 {
        let c = f32::from(channel) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}

/// WCAG contrast ratio of two colours: 1 for identical colours, 21 for black
/// on white.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `under` painted over with `over` at `alpha`, rounded to 8 bits.
pub fn composite(under: Rgb, over: Rgb, alpha: f32) -> Rgb {
    let channel = |under: u8, over: u8| {
        (f32::from(under) * (1.0 - alpha) + f32::from(over) * alpha).round() as u8
    };
    Rgb::new(
        channel(under.r, over.r),
        channel(under.g, over.g),
        channel(under.b, over.b),
    )
}

/// `from` moved `step / steps` of the way to `target`, per channel, in
/// integer arithmetic; the last step lands exactly on `target`.
fn toward(from: Rgb, target: Rgb, step: u32, steps: u32) -> Rgb {
    let channel = |from: u8, target: u8| {
        (i32::from(from) + (i32::from(target) - i32::from(from)) * step as i32 / steps as i32) as u8
    };
    Rgb::new(
        channel(from.r, target.r),
        channel(from.g, target.g),
        channel(from.b, target.b),
    )
}

fn passes(result: &BackdropContrast) -> bool {
    result.body_ratio >= MIN_BODY_RATIO && result.large_ratio >= MIN_LARGE_RATIO
}

/// Opaque-text convenience wrapper around [`backdrop_contrast_with_text_alpha`].
pub fn backdrop_contrast(
    dominant: Rgb,
    scrim: Rgb,
    body_text: Rgb,
    large_text: Rgb,
    high_contrast: bool,
) -> BackdropContrast {
    backdrop_contrast_with_text_alpha(
        dominant,
        scrim,
        body_text,
        large_text,
        1.0,
        1.0,
        high_contrast,
    )
}

/// The scrim that keeps the body and large text readable over art whose
/// dominant colour is `dominant`, starting from the theme's `scrim` colour.
/// Text alpha is composited over each candidate backdrop before its ratio is
/// measured; values outside `0..=1` are clamped.
///
/// Both ratios are checked against the composited colour (dominant under the
/// scrim). The opacity goes first (`0.84` to `1.0` in four steps; high
/// contrast starts at `1.0` and skips this); once opaque the composite is the
/// scrim itself, so the scrim moves in sixteen steps toward the extreme that
/// contrasts better with the body text (black for light text) and stops as
/// soon as both ratios pass. When no colour satisfies both (text colours on
/// opposite sides of the scrim), the body text wins and the function returns
/// the extreme itself, with both ratios reported honestly.
pub fn backdrop_contrast_with_text_alpha(
    dominant: Rgb,
    scrim: Rgb,
    body_text: Rgb,
    large_text: Rgb,
    body_alpha: f32,
    large_alpha: f32,
    high_contrast: bool,
) -> BackdropContrast {
    let body_alpha = body_alpha.clamp(0.0, 1.0);
    let large_alpha = large_alpha.clamp(0.0, 1.0);
    let evaluate = |scrim: Rgb, alpha: f32| {
        let background = composite(dominant, scrim, alpha);
        let effective_body = composite(background, body_text, body_alpha);
        let effective_large = composite(background, large_text, large_alpha);
        BackdropContrast {
            scrim,
            alpha,
            composite: background,
            body_ratio: contrast_ratio(effective_body, background),
            large_ratio: contrast_ratio(effective_large, background),
        }
    };
    let alphas: &[f32] = if high_contrast {
        &ALPHA_STEPS[ALPHA_STEPS.len() - 1..]
    } else {
        &ALPHA_STEPS
    };
    if let Some(found) = alphas
        .iter()
        .map(|&alpha| evaluate(scrim, alpha))
        .find(passes)
    {
        return found;
    }
    let target = if contrast_ratio(body_text, Rgb::BLACK) >= contrast_ratio(body_text, Rgb::WHITE) {
        Rgb::BLACK
    } else {
        Rgb::WHITE
    };
    (1..=TINT_STEPS)
        .map(|step| {
            evaluate(
                toward(scrim, target, step, TINT_STEPS),
                HIGH_CONTRAST_SCRIM_ALPHA,
            )
        })
        .find(passes)
        .unwrap_or_else(|| evaluate(target, HIGH_CONTRAST_SCRIM_ALPHA))
}

#[cfg(test)]
mod tests;
