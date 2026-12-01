//! The reduced-motion animation layer (M1-44): named presets for Classic's nine `@keyframes`,
//! the two token transitions, and one switch that turns all of them off.
//!
//! # The motion preference
//!
//! The user's `[ui]` reduced-motion preference (`auto`, `reduced`, `full`) is resolved by the
//! shell's bridge, never here: `auto` follows the desktop portal's `reduced-motion` value. The
//! shell then sets the result on the [`Theme`] (`ThemeOptions::reduced_motion`) and on gpui
//! (`App::set_reduce_motion`). Widgets only read the outcome through [`motion_allowed`], so they
//! take the preference as data and never do I/O.
//!
//! # Idle guarantee
//!
//! Animations ride on gpui's `with_animation`, which requests the next frame only while an
//! animation it draws is unfinished. So:
//!
//! - When motion is not allowed, [`preset_animation`] and [`transition_animation`] return `None`
//!   and [`animate`] / [`spin_svg`] draw the final state with no animation element at all: not
//!   one frame is requested.
//! - A one-shot preset ([`MotionPreset::SelectIn`], [`MotionPreset::ToastSlideIn`]) stops
//!   requesting frames when it finishes.
//! - A looping preset requests frames only while it is drawn. Owners stop drawing it (or draw it
//!   static) when the thing it signals is over or off screen; [`crate::skeleton::Skeleton`] takes
//!   a `visible` flag for that.
//!
//! Nothing in this module starts a timer, so with no animation on screen the window requests no
//! frames at all (the bench idle gate, tested in `tests.rs` over a simulated 60 s).
//!
//! # Example
//!
//! ```no_run
//! use crosshook_widgets::motion::{animate, MotionPreset};
//! use crosshook_widgets::theme::Theme;
//! use gpui::{div, px, AnyElement, App, Styled as _};
//!
//! fn active_node(cx: &App) -> AnyElement {
//!     let theme = Theme::global(cx);
//!     let node = div().size(px(12.)).rounded_full();
//!     // Pulses while motion is allowed; a static dot otherwise.
//!     animate(node, "launch.node.active", MotionPreset::LaunchPulse, theme, cx)
//! }
//! ```

mod preset;

#[cfg(test)]
pub(crate) mod tests;

use gpui::{
    percentage, Animation, AnimationExt as _, AnyElement, App, ElementId, IntoElement, Styled, Svg,
    Transformation,
};

pub use preset::{MotionKind, MotionPreset, Transition};

use crate::theme::Theme;

/// Whether anything may animate: false under the theme's reduced motion (the user's preference,
/// as resolved by the shell) or gpui's own `reduce_motion`.
pub fn motion_allowed(theme: &Theme, cx: &App) -> bool {
    theme.animates() && !cx.reduce_motion()
}

/// The animation for `preset`, or `None` when motion is not allowed.
pub fn preset_animation(preset: MotionPreset, theme: &Theme, cx: &App) -> Option<Animation> {
    motion_allowed(theme, cx).then(|| preset.build(theme))
}

/// The animation for `transition`, or `None` when motion is not allowed.
pub fn transition_animation(transition: Transition, theme: &Theme, cx: &App) -> Option<Animation> {
    motion_allowed(theme, cx).then(|| transition.build(theme))
}

/// Draws `element` with `preset` while motion is allowed, else its static final state (full
/// opacity, in place). `id` must be unique among the element's siblings and stable across frames
/// so the animation keeps its clock.
///
/// [`MotionPreset::OfflineSpin`] rotates and only applies to an SVG; use [`spin_svg`] for it.
/// Passed here it draws the element static.
pub fn animate<E>(
    element: E,
    id: impl Into<ElementId>,
    preset: MotionPreset,
    theme: &Theme,
    cx: &App,
) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    debug_assert!(
        preset.kind() != MotionKind::Spin,
        "spin presets rotate an SVG; use spin_svg"
    );
    let Some(animation) = preset_animation(preset, theme, cx) else {
        return element.into_any_element();
    };
    match preset.kind() {
        MotionKind::Pulse { .. } => element
            .with_animation(id, animation, Styled::opacity)
            .into_any_element(),
        MotionKind::Enter { rise } => {
            let rise = theme.scaled(rise);
            element
                .with_animation(id, animation, move |el, delta| {
                    el.opacity(delta).relative().top(rise * (1.0 - delta))
                })
                .into_any_element()
        }
        MotionKind::Spin => element.into_any_element(),
    }
}

/// Spins `svg` with [`MotionPreset::OfflineSpin`] while motion is allowed; static otherwise.
pub fn spin_svg(svg: Svg, id: impl Into<ElementId>, theme: &Theme, cx: &App) -> AnyElement {
    match preset_animation(MotionPreset::OfflineSpin, theme, cx) {
        Some(animation) => svg
            .with_animation(id, animation, |svg, delta| {
                svg.with_transformation(Transformation::rotate(percentage(delta)))
            })
            .into_any_element(),
        None => svg.into_any_element(),
    }
}
