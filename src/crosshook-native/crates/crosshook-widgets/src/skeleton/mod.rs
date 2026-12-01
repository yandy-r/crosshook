//! Skeleton loaders (M1-44): block, line and card placeholders drawn while content loads.
//!
//! A skeleton is a flat `SkeletonColorTo` surface. Its shimmer is an opacity pulse
//! ([`MotionPreset::SkeletonShimmer`], or [`MotionPreset::SkeletonPulse`] /
//! [`MotionPreset::HostToolPulse`] for the dashboards that use those in Classic), the same
//! compositor-only pulse Classic now uses instead of a background-position sweep. It animates
//! only when both hold:
//!
//! - the owner marks it **visible** ([`Skeleton::visible`]): a virtualized owner passes whether
//!   the row is in its visible range, and anything hidden passes `false`;
//! - **motion is allowed** ([`crate::motion::motion_allowed`]): not under the theme's reduced
//!   motion (the user's `reduced` preference, or `auto` with the OS asking for it) nor gpui's own.
//!
//! Otherwise it is drawn static and requests no frames. A card animates as one element, so a
//! grid of loading cards costs one animation per card, not one per bar.
//!
//! # Example
//!
//! ```no_run
//! use crosshook_widgets::skeleton::Skeleton;
//! use crosshook_widgets::theme::Theme;
//! use gpui::{div, px, AnyElement, App, IntoElement as _, ParentElement as _, Styled as _};
//!
//! fn loading_summary(in_view: bool, cx: &App) -> AnyElement {
//!     let theme = Theme::global(cx);
//!     div()
//!         .flex()
//!         .gap(px(8.))
//!         .child(Skeleton::block("cover").size(px(120.), px(180.)).visible(in_view).build(theme, cx))
//!         .child(Skeleton::card("summary").lines(2).visible(in_view).build(theme, cx))
//!         .into_any_element()
//! }
//! ```
//!
//! # Adoption
//!
//! Classic renders 14 skeleton elements in 7 components. The issue's figure of 18 came from the
//! migration research README (`docs/research/native-ui-migration/README.md`); it counts the 16
//! skeleton CSS rules plus the two skeleton keyframes, all of which style the 14 sites below, so
//! every one of the 18 is covered by a row here. Screen issues swap in [`Skeleton`] when they port
//! the site; the motion column is the preset to pass.
//!
//! | # | Classic site | Shape | Motion | Native owner |
//! | --- | --- | --- | --- | --- |
//! | 1 | `library/LibraryCard.tsx` cover (`.crosshook-library-card__image`) | block | `SkeletonShimmer` | `crosshook-ui` `media::placeholder` via `screens/library/card.rs` (M2-01, YAN-854): ported with its own reduced-motion-aware pulse; not yet on `Skeleton` |
//! | 2 | `library/LibraryListRow.tsx` thumbnail | block | `SkeletonShimmer` | `media::placeholder` via `screens/library/list.rs` (M2-01, YAN-854): as row 1 |
//! | 3 | `library/HeroDetailHeader.tsx` hero backdrop | block | `SkeletonShimmer` | Hero Detail (M2-03, YAN-872); backdrop art M1-46 (YAN-857) |
//! | 4 | `library/HeroDetailHeader.tsx` portrait | block (2:3) | `SkeletonShimmer` | `screens/hero/header.rs` `portrait()` (M2-03, YAN-872): static loading surface; not yet on `Skeleton` |
//! | 5 | `UpdateGamePanel.tsx` hero art fallback | block | `SkeletonShimmer` | Install / Update port (M3) |
//! | 6 | `health-dashboard/SummaryCards.tsx` card | card | `SkeletonPulse` | Health dashboard (M4-04, YAN-783) |
//! | 7 | `health-dashboard/SummaryCards.tsx` count | line | `SkeletonPulse` | Health dashboard (M4-04, YAN-783) |
//! | 8 | `health-dashboard/SummaryCards.tsx` label | line | `SkeletonPulse` | Health dashboard (M4-04, YAN-783) |
//! | 9 | `host-readiness/HostToolMetricsHero.tsx` count | line | `HostToolPulse` | Host tools (M4-05, YAN-791) |
//! | 10 | `host-readiness/HostToolMetricsHero.tsx` label | line | `HostToolPulse` | Host tools (M4-05, YAN-791) |
//! | 11 | `host-readiness/CapabilityTilesSection.tsx` tile | card | `HostToolPulse` | Host tools (M4-05, YAN-791) |
//! | 12 | `host-readiness/CapabilityTilesSection.tsx` label | line | `HostToolPulse` | Host tools (M4-05, YAN-791) |
//! | 13 | `host-readiness/CapabilityTilesSection.tsx` state pill | line | `HostToolPulse` | Host tools (M4-05, YAN-791) |
//! | 14 | `host-readiness/CapabilityTilesSection.tsx` meta | line | `HostToolPulse` | Host tools (M4-05, YAN-791) |
//!
//! Rows 6–8 and 11–14 are one card each in native: pass `Skeleton::card(..).lines(n)` rather
//! than separate bars, so the card animates once.

#[cfg(test)]
mod tests;

use gpui::{
    div, AnyElement, App, ElementId, IntoElement as _, ParentElement as _, Pixels, Styled as _,
};

use crate::motion::{animate, motion_allowed, MotionPreset};
use crate::theme::{ColorToken, Theme};

/// The outline of a skeleton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonShape {
    /// A filled rectangle: cover art, a portrait, a thumbnail. Fills its parent unless sized.
    Block,
    /// One line of text: full width unless sized, one body line tall.
    Line,
    /// A card: a heading bar over `lines` text lines, on the card surface.
    Card,
}

/// How a skeleton is drawn this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonMotion {
    /// Drawn once; requests no frames.
    Static,
    /// Pulsing with this preset.
    Animated(MotionPreset),
}

/// Height of a [`SkeletonShape::Line`], in logical pixels (Classic's `0.875rem` label line).
const LINE_HEIGHT: f32 = 14.0;
/// Height of a card's heading bar (Classic's count bar is `2.4rem`; scaled down to a heading).
const HEADING_HEIGHT: f32 = 24.0;
/// Corner radius of bars and blocks (Classic's `6px` skeleton radius).
const RADIUS: f32 = 6.0;
/// Corner radius of a card surface.
const CARD_RADIUS: f32 = 10.0;

/// A loading placeholder. Build one per frame; it keeps no state.
#[derive(Debug, Clone)]
#[must_use = "a skeleton draws nothing until `build` is called"]
pub struct Skeleton {
    id: ElementId,
    shape: SkeletonShape,
    width: Option<Pixels>,
    height: Option<Pixels>,
    lines: usize,
    visible: bool,
    preset: MotionPreset,
}

impl Skeleton {
    fn new(id: impl Into<ElementId>, shape: SkeletonShape) -> Self {
        Self {
            id: id.into(),
            shape,
            width: None,
            height: None,
            lines: 2,
            visible: true,
            preset: MotionPreset::SkeletonShimmer,
        }
    }

    /// A block. `id` must be unique among its siblings and stable across frames.
    pub fn block(id: impl Into<ElementId>) -> Self {
        Self::new(id, SkeletonShape::Block)
    }

    /// A text line.
    pub fn line(id: impl Into<ElementId>) -> Self {
        Self::new(id, SkeletonShape::Line)
    }

    /// A card with a heading bar and two lines (change it with [`Skeleton::lines`]).
    pub fn card(id: impl Into<ElementId>) -> Self {
        Self::new(id, SkeletonShape::Card)
    }

    /// Sets both dimensions.
    pub fn size(self, width: Pixels, height: Pixels) -> Self {
        self.width(width).height(height)
    }

    /// Sets the width (default: fill the parent).
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets the height (default: fill the parent for a block, one line for a line, content for a
    /// card).
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = Some(height);
        self
    }

    /// The number of text lines under a card's heading (ignored by blocks and lines).
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines;
        self
    }

    /// Whether the skeleton is on screen. Only a visible skeleton animates; pass `false` for
    /// anything scrolled out of view, collapsed or behind another surface. Default `true`.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// The pulse to use (default [`MotionPreset::SkeletonShimmer`]). A skeleton only pulses, so
    /// a preset that is not an opacity pulse is ignored.
    pub fn preset(mut self, preset: MotionPreset) -> Self {
        if matches!(preset.kind(), crate::motion::MotionKind::Pulse { .. }) {
            self.preset = preset;
        }
        self
    }

    /// The shape.
    pub fn shape(&self) -> SkeletonShape {
        self.shape
    }

    /// How this skeleton moves under `theme` and the current gpui motion setting.
    pub fn motion(&self, theme: &Theme, cx: &App) -> SkeletonMotion {
        if self.visible && motion_allowed(theme, cx) {
            SkeletonMotion::Animated(self.preset)
        } else {
            SkeletonMotion::Static
        }
    }

    /// The element. It has no accessible node: screen readers get the owner's loading
    /// announcement, as Classic marks skeletons `aria-hidden`.
    pub fn build(self, theme: &Theme, cx: &App) -> AnyElement {
        let motion = self.motion(theme, cx);
        let surface = self.surface(theme);
        match motion {
            SkeletonMotion::Static => surface.into_any_element(),
            SkeletonMotion::Animated(preset) => animate(surface, self.id, preset, theme, cx),
        }
    }

    fn surface(&self, theme: &Theme) -> gpui::Div {
        let fill = theme.color(ColorToken::SkeletonColorTo);
        let bar = |height: Pixels| {
            div()
                .w_full()
                .h(height)
                .rounded(theme.scaled(RADIUS))
                .bg(fill)
        };
        let sized = |el: gpui::Div, width: Option<Pixels>, height: Option<Pixels>| {
            let el = match width {
                Some(width) => el.w(width),
                None => el.w_full(),
            };
            match height {
                Some(height) => el.h(height),
                None => el,
            }
        };
        match self.shape {
            SkeletonShape::Block => {
                let block = div().rounded(theme.scaled(RADIUS)).bg(fill);
                let block = if self.height.is_none() {
                    block.h_full()
                } else {
                    block
                };
                sized(block, self.width, self.height)
            }
            SkeletonShape::Line => sized(
                bar(theme.scaled(LINE_HEIGHT)),
                self.width,
                self.height.or(Some(theme.scaled(LINE_HEIGHT))),
            ),
            SkeletonShape::Card => {
                let mut card = div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(8.0))
                    .p(theme.spacing(16.0))
                    .rounded(theme.scaled(CARD_RADIUS))
                    .bg(theme.color(ColorToken::BgElevated))
                    .child(bar(theme.scaled(HEADING_HEIGHT)).w_1_2());
                for line in 0..self.lines {
                    // The last line is shorter, as text usually ends mid-line.
                    let line_bar = bar(theme.scaled(LINE_HEIGHT));
                    card = card.child(if line + 1 == self.lines && self.lines > 1 {
                        line_bar.w_3_4()
                    } else {
                        line_bar
                    });
                }
                sized(card, self.width, self.height)
            }
        }
    }
}
