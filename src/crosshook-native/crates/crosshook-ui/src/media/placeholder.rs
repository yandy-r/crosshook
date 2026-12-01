//! The cover placeholder: what a tile shows while its art loads or when it
//! has none. A seam for the skeleton loaders (YAN-841), which may restyle it.
//!
//! Loading pulses the placeholder's opacity only (no layout or colour
//! change), and only while a load is in flight. Under reduced motion (the
//! theme's or gpui's) it is static, so no animation frame is ever requested.
//! A tile with no art is always static.

use std::time::Duration;

use crosshook_widgets::theme::{ColorToken, DurationToken, Theme};
use gpui::{
    div, pulsating_between, Animation, AnimationExt as _, AnyElement, App, ElementId,
    IntoElement as _, ParentElement as _, Styled,
};

use super::image_cache::CoverState;

/// Opacity range of the loading pulse.
const PULSE_OPACITY: (f32, f32) = (0.45, 1.0);

/// How a placeholder moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderMotion {
    /// No animation.
    Static,
    /// A slow opacity pulse over the skeleton duration.
    Pulse(Duration),
}

impl PlaceholderMotion {
    /// The motion for a tile in `state`: a pulse while loading unless reduced
    /// motion is on, static otherwise. `Ready` tiles show no placeholder; it
    /// maps to static.
    pub fn for_state(state: &CoverState, theme: &Theme, cx: &App) -> Self {
        let duration = theme.duration(DurationToken::SkeletonDuration);
        match state {
            CoverState::Loading
                if theme.animates() && !cx.reduce_motion() && !duration.is_zero() =>
            {
                Self::Pulse(duration)
            }
            _ => Self::Static,
        }
    }
}

/// The placeholder element, filling its parent. `id` must be unique among the
/// tile's siblings (the cover key's app id works).
pub fn cover_placeholder(
    id: impl Into<ElementId>,
    motion: PlaceholderMotion,
    theme: &Theme,
) -> AnyElement {
    let surface = div()
        .size_full()
        .bg(theme.color(ColorToken::SkeletonColorTo));
    match motion {
        PlaceholderMotion::Static => surface.into_any_element(),
        PlaceholderMotion::Pulse(duration) => div()
            .size_full()
            .child(surface)
            .with_animation(
                id,
                Animation::new(duration)
                    .repeat()
                    .with_easing(pulsating_between(PULSE_OPACITY.0, PULSE_OPACITY.1)),
                Styled::opacity,
            )
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::PlaceholderMotion;
    use crate::media::image_cache::CoverState;
    use crosshook_widgets::theme::{Theme, ThemeOptions};

    fn theme(reduced_motion: bool) -> Theme {
        Theme::new(ThemeOptions {
            reduced_motion,
            ..ThemeOptions::default()
        })
    }

    #[gpui::test]
    fn loading_pulses_unless_motion_is_reduced(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let motion = PlaceholderMotion::for_state(&CoverState::Loading, &theme(false), cx);
            assert!(
                matches!(motion, PlaceholderMotion::Pulse(d) if !d.is_zero()),
                "{motion:?}"
            );
            assert_eq!(
                PlaceholderMotion::for_state(&CoverState::Loading, &theme(true), cx),
                PlaceholderMotion::Static,
                "the theme's reduced motion"
            );
            cx.set_reduce_motion(true);
            assert_eq!(
                PlaceholderMotion::for_state(&CoverState::Loading, &theme(false), cx),
                PlaceholderMotion::Static,
                "gpui's reduce_motion"
            );
        });
    }

    #[gpui::test]
    fn missing_art_never_pulses(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert_eq!(
                PlaceholderMotion::for_state(&CoverState::Missing, &theme(false), cx),
                PlaceholderMotion::Static
            );
        });
    }
}
