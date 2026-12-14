//! Applies `tokens.rs`'s CSS blocks the way the browser does: every block whose condition holds,
//! in cascade order, then `var()` and `color-mix()` resolved against the result.

use gpui::Rgba;

use super::tokens::{ColorToken, DurationToken, LengthToken, ShadowToken, BLOCKS};
use super::value::{
    mix_srgb, ColorExpr, Condition, DurationExpr, LengthExpr, ShadowExpr, ShadowLit,
};

/// `var()` chains in `tokens.rs` are one or two links long; this guards against a cycle in a
/// hand edit (in debug builds, `every_token_resolves_under_every_condition` then fails).
const MAX_DEPTH: u8 = 16;

const TRANSPARENT: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

const NO_SHADOW: ShadowLit = ShadowLit {
    x: 0.0,
    y: 0.0,
    blur: 0.0,
    spread: 0.0,
    color: TRANSPARENT,
};

/// What the CSS conditions test: the root attributes and the viewport media features.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Conditions {
    /// `:root[data-crosshook-theme='high-contrast']`.
    pub high_contrast: bool,
    /// `:root[data-crosshook-controller-mode='true']`.
    pub controller_mode: bool,
    /// Window content size in logical pixels; `None` (no window yet) matches no
    /// `max-width`/`max-height` block, like a large window.
    pub viewport: Option<(f32, f32)>,
}

impl Conditions {
    fn hold(&self, when: &Condition) -> bool {
        let within = |limit: Option<u32>, size: Option<f32>| match (limit, size) {
            (None, _) => true,
            (Some(limit), Some(size)) => size <= limit as f32,
            (Some(_), None) => false,
        };
        (!when.high_contrast || self.high_contrast)
            && (!when.controller_mode || self.controller_mode)
            && within(when.max_width, self.viewport.map(|v| v.0))
            && within(when.max_height, self.viewport.map(|v| v.1))
    }
}

// `breakpoint_signature` keeps one bit per block.
const _: () = assert!(BLOCKS.len() <= 64);

/// Which viewport-dependent blocks (`max-width`/`max-height`) hold for `viewport`, one bit per
/// block. Two viewports with the same signature resolve to the same tokens.
pub fn breakpoint_signature(viewport: Option<(f32, f32)>) -> u64 {
    let conditions = Conditions {
        high_contrast: true,
        controller_mode: true,
        viewport,
    };
    BLOCKS
        .iter()
        .enumerate()
        .filter(|(_, b)| b.when.max_width.is_some() || b.when.max_height.is_some())
        .filter(|(_, b)| conditions.hold(&b.when))
        .fold(0, |sig, (i, _)| sig | 1 << i)
}

/// Every token's value under one set of [`Conditions`].
#[derive(Debug, Clone, PartialEq)]
pub struct TokenValues {
    colors: [Rgba; ColorToken::ALL.len()],
    lengths: [f32; LengthToken::ALL.len()],
    durations: [u32; DurationToken::ALL.len()],
    shadows: [ShadowLit; ShadowToken::ALL.len()],
}

impl TokenValues {
    /// Applies every block whose condition holds, then resolves references.
    pub fn resolve(conditions: &Conditions) -> Self {
        let mut colors = [None; ColorToken::ALL.len()];
        let mut lengths = [None; LengthToken::ALL.len()];
        let mut durations = [None; DurationToken::ALL.len()];
        let mut shadows = [None; ShadowToken::ALL.len()];
        for block in BLOCKS.iter().filter(|b| conditions.hold(&b.when)) {
            for &(token, expr) in block.colors {
                colors[token as usize] = Some(expr);
            }
            for &(token, expr) in block.lengths {
                lengths[token as usize] = Some(expr);
            }
            for &(token, expr) in block.durations {
                durations[token as usize] = Some(expr);
            }
            for &(token, expr) in block.shadows {
                shadows[token as usize] = Some(expr);
            }
        }
        Self {
            colors: ColorToken::ALL.map(|t| walk(&colors, colors[t as usize], 0)),
            lengths: LengthToken::ALL.map(|t| walk(&lengths, lengths[t as usize], 0)),
            durations: DurationToken::ALL.map(|t| walk(&durations, durations[t as usize], 0)),
            shadows: ShadowToken::ALL.map(|t| walk(&shadows, shadows[t as usize], 0)),
        }
    }

    pub fn color(&self, token: ColorToken) -> Rgba {
        self.colors[token as usize]
    }

    /// Logical pixels, before UI scale and density.
    pub fn length(&self, token: LengthToken) -> f32 {
        self.lengths[token as usize]
    }

    /// Milliseconds, before reduced motion.
    pub fn duration_ms(&self, token: DurationToken) -> u32 {
        self.durations[token as usize]
    }

    /// Logical pixels, before UI scale.
    pub fn shadow(&self, token: ShadowToken) -> ShadowLit {
        self.shadows[token as usize]
    }
}

fn missing(what: &str) {
    debug_assert!(false, "theme token resolution failed: {what}");
}

/// One kind of token expression: what it resolves to, and how it reads other tokens of its kind.
trait Expr: Copy {
    type Value: Copy;
    /// What a token gets when it has no `:root` value or its `var()` chain is too deep.
    const MISSING: Self::Value;
    /// Its name in the failure message of a `debug_assert`ion.
    const KIND: &'static str;
    /// Follows `var()` references in `all` (every token's last matching declaration).
    fn value(self, all: &[Option<Self>], depth: u8) -> Self::Value;
}

/// Resolves `expr`, a token's last matching declaration, against `all`. The depth guard is
/// shared by every kind.
fn walk<E: Expr>(all: &[Option<E>], expr: Option<E>, depth: u8) -> E::Value {
    if depth > MAX_DEPTH {
        missing(&format!("{} var() chain too deep", E::KIND));
        return E::MISSING;
    }
    match expr {
        Some(expr) => expr.value(all, depth),
        None => {
            missing(&format!("{} token without a :root value", E::KIND));
            E::MISSING
        }
    }
}

impl Expr for ColorExpr {
    type Value = Rgba;
    const MISSING: Rgba = TRANSPARENT;
    const KIND: &'static str = "colour";

    fn value(self, all: &[Option<Self>], depth: u8) -> Rgba {
        match self {
            ColorExpr::Lit(rgba) => rgba,
            ColorExpr::Var(token) => walk(all, all[token as usize], depth + 1),
            ColorExpr::Mix(a, weight, b) => mix_srgb(
                walk(all, Some(*a), depth + 1),
                weight,
                walk(all, Some(*b), depth + 1),
            ),
        }
    }
}

impl Expr for LengthExpr {
    type Value = f32;
    const MISSING: f32 = 0.0;
    const KIND: &'static str = "length";

    fn value(self, all: &[Option<Self>], depth: u8) -> f32 {
        match self {
            LengthExpr::Px(px) => px,
            LengthExpr::Var(token) => walk(all, all[token as usize], depth + 1),
        }
    }
}

impl Expr for DurationExpr {
    type Value = u32;
    const MISSING: u32 = 0;
    const KIND: &'static str = "duration";

    fn value(self, all: &[Option<Self>], depth: u8) -> u32 {
        match self {
            DurationExpr::Ms(ms) => ms,
            DurationExpr::Var(token) => walk(all, all[token as usize], depth + 1),
        }
    }
}

impl Expr for ShadowExpr {
    type Value = ShadowLit;
    const MISSING: ShadowLit = NO_SHADOW;
    const KIND: &'static str = "shadow";

    fn value(self, all: &[Option<Self>], depth: u8) -> ShadowLit {
        match self {
            ShadowExpr::Lit(lit) => lit,
            ShadowExpr::Var(token) => walk(all, all[token as usize], depth + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::value::rgba8;
    use super::*;

    /// `tokens.rs` has no `var()` duration or shadow today, so `BLOCKS` never exercises those
    /// arms; a hand-built table does.
    #[test]
    fn var_durations_and_shadows_follow_their_target() {
        let lit = ShadowLit {
            x: 0.0,
            y: 2.0,
            blur: 8.0,
            spread: 0.0,
            color: rgba8(0, 0, 0, 0.3),
        };
        let mut durations = [None; DurationToken::ALL.len()];
        durations[DurationToken::TransitionStandard as usize] =
            Some(DurationExpr::Var(DurationToken::TransitionFast));
        durations[DurationToken::TransitionFast as usize] = Some(DurationExpr::Ms(120));
        let mut shadows = [None; ShadowToken::ALL.len()];
        shadows[ShadowToken::Soft as usize] = Some(ShadowExpr::Var(ShadowToken::Strong));
        shadows[ShadowToken::Strong as usize] = Some(ShadowExpr::Lit(lit));

        let duration = |token: DurationToken| walk(&durations, durations[token as usize], 0);
        let shadow = |token: ShadowToken| walk(&shadows, shadows[token as usize], 0);
        assert_eq!(duration(DurationToken::TransitionStandard), 120);
        assert_eq!(shadow(ShadowToken::Soft), lit);
    }

    /// `missing` is a `debug_assert`, so this holds in debug builds only (every test run).
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "theme token resolution failed: duration var() chain too deep")]
    fn a_var_cycle_fails_loudly_in_debug_builds() {
        let token = DurationToken::TransitionStandard;
        let looped = [Some(DurationExpr::Var(token)); DurationToken::ALL.len()];
        let _ = walk(&looped, looped[token as usize], 0);
    }
}
