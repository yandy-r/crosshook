//! The native UI's theme (M1-14): Classic's design tokens as typed Rust values, the modifiers
//! that change them, embedded fonts, and style functions for each widget variant.
//!
//! # Tokens
//!
//! `tokens.rs` is generated from Classic's `src/styles/variables.css` by
//! `scripts/gen-theme-tokens.sh`; `--check` (CI and `lint.sh --theme-tokens`) fails when the two
//! diverge, so both UIs keep one palette while Classic ships. The CSS blocks are applied in
//! cascade order by [`TokenValues::resolve`], so high contrast, controller mode and the
//! window-size breakpoints give the values Classic's browser computes.
//!
//! # Modifiers
//!
//! [`ThemeOptions`]: [`Contrast::High`] and `controller_mode` select Classic's override blocks
//! (controller mode also widens the focus ring); `reduced_motion` makes every duration zero;
//! [`Density`] scales spacing tokens (paddings, gaps, margins, offsets) and `ui_scale` scales
//! every length and text size. The shell reads them from `[ui]` and the accessibility settings.
//!
//! # Performance rules
//!
//! - **No blur.** Classic's 22 `backdrop-filter` blurs have no native counterpart; surfaces use
//!   opaque or translucent token colours instead.
//! - **Static container shadows only.** [`Theme::shadow`] gives one plain box shadow for cards,
//!   modals and popovers; nothing animates a shadow, and list items, rows and controls get none.
//! - **No gradients in style functions.** Classic's gradient buttons and panels become solid
//!   token colours.
//! - Animations change only opacity and position, and honour `reduced_motion`.
//!
//! # Use
//!
//! The shell sets one [`Theme`] as a gpui global at startup ([`Theme::set_global`]) and keeps the
//! viewport current from the root view ([`Theme::sync_viewport`]). Widgets read it with
//! [`Theme::global`] and style themselves through [`styles`].

pub mod fonts;
#[cfg(feature = "gallery")]
pub mod gallery;
mod resolve;
pub mod styles;
#[rustfmt::skip]
mod tokens;
mod value;

#[cfg(test)]
mod tests;

use std::time::Duration;

use gpui::{point, px, App, BoxShadow, Global, Hsla, Pixels, Rgba, Size, Window};

pub use resolve::{Conditions, TokenValues};
pub use tokens::{ColorToken, DurationToken, LengthToken, ShadowToken};
pub use value::ShadowLit;

/// Colour contrast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Contrast {
    #[default]
    Standard,
    /// Classic's high-contrast palette (`data-crosshook-theme='high-contrast'`).
    High,
}

/// Spacing density; scales spacing tokens only, never touch targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    /// The factor applied to spacing tokens.
    pub const fn factor(self) -> f32 {
        match self {
            Density::Compact => 0.85,
            Density::Comfortable => 1.0,
            Density::Spacious => 1.15,
        }
    }
}

/// Smallest and largest UI scale the theme accepts; `[ui].ui_scale` is clamped to a narrower
/// range by the settings layer.
pub const UI_SCALE_RANGE: (f32, f32) = (0.5, 3.0);

/// Everything that changes the theme's values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeOptions {
    pub contrast: Contrast,
    /// Classic's controller-mode overrides: larger hit targets, paddings and focus rings.
    pub controller_mode: bool,
    /// Every duration becomes zero.
    pub reduced_motion: bool,
    pub density: Density,
    /// Multiplies every length and text size; non-finite or non-positive values mean 1.0.
    pub ui_scale: f32,
}

impl Default for ThemeOptions {
    fn default() -> Self {
        Self {
            contrast: Contrast::Standard,
            controller_mode: false,
            reduced_motion: false,
            density: Density::Comfortable,
            ui_scale: 1.0,
        }
    }
}

impl ThemeOptions {
    fn scale(&self) -> f32 {
        if self.ui_scale.is_finite() && self.ui_scale > 0.0 {
            self.ui_scale.clamp(UI_SCALE_RANGE.0, UI_SCALE_RANGE.1)
        } else {
            1.0
        }
    }
}

/// Text sizes, in logical pixels before UI scale; taken from Classic's most-used sizes on a
/// 16px root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextSize {
    /// 11.5px (0.72rem): badges and fine print.
    Xs,
    /// 12px (0.75rem): captions and eyebrows.
    Sm,
    /// 13.6px (0.85rem): secondary text and compact controls.
    Md,
    /// 14.5px (0.9rem): body text and controls.
    Base,
    /// 16px (1rem): emphasised body text.
    Lg,
    /// 20px (1.25rem): section titles.
    Xl,
    /// 26px (1.6rem): page titles.
    Xxl,
}

impl TextSize {
    pub const ALL: [TextSize; 7] = [
        TextSize::Xs,
        TextSize::Sm,
        TextSize::Md,
        TextSize::Base,
        TextSize::Lg,
        TextSize::Xl,
        TextSize::Xxl,
    ];

    /// Logical pixels before UI scale.
    pub const fn logical(self) -> f32 {
        match self {
            TextSize::Xs => 11.5,
            TextSize::Sm => 12.0,
            TextSize::Md => 13.6,
            TextSize::Base => 14.5,
            TextSize::Lg => 16.0,
            TextSize::Xl => 20.0,
            TextSize::Xxl => 26.0,
        }
    }
}

/// Focus ring width in logical pixels: Classic's 2px, 3px in controller mode.
const RING_WIDTH: f32 = 2.0;
const RING_WIDTH_CONTROLLER: f32 = 3.0;

/// The resolved theme. Cheap to read; rebuild it (or call [`Theme::sync_viewport`]) when an
/// option or the window size changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    options: ThemeOptions,
    viewport: Option<(f32, f32)>,
    tokens: TokenValues,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self::new(ThemeOptions::default())
    }
}

impl Theme {
    /// The theme for `options`, before any window exists.
    pub fn new(options: ThemeOptions) -> Self {
        Self::build(options, None)
    }

    fn build(options: ThemeOptions, viewport: Option<(f32, f32)>) -> Self {
        let conditions = Conditions {
            high_contrast: options.contrast == Contrast::High,
            controller_mode: options.controller_mode,
            viewport,
        };
        Self {
            options,
            viewport,
            tokens: TokenValues::resolve(&conditions),
        }
    }

    pub fn options(&self) -> &ThemeOptions {
        &self.options
    }

    /// The same theme with other options.
    pub fn with_options(&self, options: ThemeOptions) -> Self {
        Self::build(options, self.viewport)
    }

    /// The same theme for a window whose content is `size`; the breakpoints (Classic's
    /// `max-width`/`max-height` blocks) follow it.
    pub fn with_viewport(&self, size: Size<Pixels>) -> Self {
        Self::build(
            self.options,
            Some((f32::from(size.width), f32::from(size.height))),
        )
    }

    /// Raw token values (before scale, density and reduced motion).
    pub fn tokens(&self) -> &TokenValues {
        &self.tokens
    }

    pub fn rgba(&self, token: ColorToken) -> Rgba {
        self.tokens.color(token)
    }

    pub fn color(&self, token: ColorToken) -> Hsla {
        self.tokens.color(token).into()
    }

    /// A length token in window pixels: UI scale always, density for spacing tokens.
    pub fn length(&self, token: LengthToken) -> Pixels {
        let density = if token.is_spacing() {
            self.options.density.factor()
        } else {
            1.0
        };
        px(self.tokens.length(token) * density * self.options.scale())
    }

    /// A non-token size (an icon, a border) in window pixels: UI scale only.
    pub fn scaled(&self, logical: f32) -> Pixels {
        px(logical * self.options.scale())
    }

    /// A non-token spacing value in window pixels: UI scale and density.
    pub fn spacing(&self, logical: f32) -> Pixels {
        px(logical * self.options.density.factor() * self.options.scale())
    }

    pub fn text_size(&self, size: TextSize) -> Pixels {
        self.scaled(size.logical())
    }

    /// A duration token; zero under reduced motion.
    pub fn duration(&self, token: DurationToken) -> Duration {
        if self.options.reduced_motion {
            Duration::ZERO
        } else {
            Duration::from_millis(self.tokens.duration_ms(token).into())
        }
    }

    /// A shadow token as one static box shadow, scaled.
    pub fn shadow(&self, token: ShadowToken) -> BoxShadow {
        let lit = self.tokens.shadow(token);
        BoxShadow {
            color: lit.color.into(),
            offset: point(self.scaled(lit.x), self.scaled(lit.y)),
            blur_radius: self.scaled(lit.blur),
            spread_radius: self.scaled(lit.spread),
            inset: false,
        }
    }

    /// The focus ring's width in window pixels.
    pub fn focus_ring_width(&self) -> Pixels {
        self.scaled(if self.options.controller_mode {
            RING_WIDTH_CONTROLLER
        } else {
            RING_WIDTH
        })
    }

    /// The application's theme. Panics if [`Theme::set_global`] has not run.
    pub fn global(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    /// Installs `theme` as the application's theme.
    pub fn set_global(theme: Theme, cx: &mut App) {
        cx.set_global(theme);
    }

    /// Follows the window size: re-resolves the global theme when the viewport crosses one of
    /// Classic's breakpoints, and refreshes windows only then. Call it from the root view's
    /// `render`; between breakpoints it costs one comparison.
    pub fn sync_viewport(window: &Window, cx: &mut App) {
        let size = window.viewport_size();
        let current = cx.global::<Theme>();
        let next = current.with_viewport(size);
        if next.tokens != current.tokens {
            cx.set_global(next);
            cx.refresh_windows();
        } else if current.viewport != next.viewport {
            cx.global_mut::<Theme>().viewport = next.viewport;
        }
    }
}
