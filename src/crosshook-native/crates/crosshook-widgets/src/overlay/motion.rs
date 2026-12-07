//! The one overlay animation: a short enter. Overlays never animate their exit.

use gpui::{
    ease_out_quint, Animation, AnimationExt as _, AnyElement, App, ElementId, IntoElement, Pixels,
    Styled,
};

use crate::motion::{transition_animation, Transition};
use crate::theme::Theme;

/// The enter animation (`TransitionFast`, ease-out), or `None` when nothing should animate: under
/// the theme's reduced motion or gpui's own `reduce_motion`. Callers draw the final state when it
/// is `None`.
pub(super) fn enter(theme: &Theme, cx: &App) -> Option<Animation> {
    transition_animation(Transition::Fast, theme, cx)
        .map(|animation| animation.with_easing(ease_out_quint()))
}

pub(super) fn enter_surface<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    animation: Option<Animation>,
    rise: Pixels,
) -> AnyElement {
    match animation {
        Some(animation) => element
            .with_animation(id, animation, move |el, delta| {
                el.opacity(delta).mt(rise * (1.0 - delta))
            })
            .into_any_element(),
        None => element.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::{ease_out_quint, enter, Transition};
    use crate::theme::{Theme, ThemeOptions};

    fn theme(reduced_motion: bool) -> Theme {
        Theme::new(ThemeOptions {
            reduced_motion,
            ..ThemeOptions::default()
        })
    }

    #[gpui::test]
    fn the_theme_with_reduced_motion_disables_the_enter(cx: &mut TestAppContext) {
        let theme = theme(true);
        assert!(cx.update(|cx| enter(&theme, cx)).is_none());
    }

    #[gpui::test]
    fn gpuis_reduce_motion_disables_the_enter(cx: &mut TestAppContext) {
        let theme = theme(false);
        cx.update(|cx| cx.set_reduce_motion(true));
        assert!(cx.update(|cx| enter(&theme, cx)).is_none());
    }

    #[gpui::test]
    fn the_enter_runs_for_the_fast_transition_otherwise(cx: &mut TestAppContext) {
        let theme = theme(false);
        let animation = cx
            .update(|cx| enter(&theme, cx))
            .expect("motion is allowed");
        assert_eq!(animation.duration, Transition::Fast.duration(&theme));
        assert_eq!((animation.easing)(0.5), ease_out_quint()(0.5));
    }
}
