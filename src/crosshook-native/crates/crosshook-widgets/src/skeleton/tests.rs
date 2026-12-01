//! Skeleton shapes and the "shimmer only while visible and allowed" rule, on a fake clock.

use gpui::{div, px, IntoElement as _, ParentElement as _, Styled as _, TestAppContext};

use super::{Skeleton, SkeletonMotion, SkeletonShape};
use crate::motion::tests::{frames_over, open, Draw, Mode};
use crate::motion::MotionPreset;

fn three_shapes(visible: bool) -> Draw {
    Box::new(move |theme, _, cx| {
        div()
            .w(px(300.))
            .h(px(400.))
            .child(
                Skeleton::block("cover")
                    .size(px(120.), px(180.))
                    .visible(visible)
                    .build(theme, cx),
            )
            .child(Skeleton::line("title").visible(visible).build(theme, cx))
            .child(
                Skeleton::card("summary")
                    .lines(3)
                    .visible(visible)
                    .build(theme, cx),
            )
            .into_any_element()
    })
}

#[test]
fn constructors_pick_the_shape() {
    assert_eq!(Skeleton::block("b").shape(), SkeletonShape::Block);
    assert_eq!(Skeleton::line("l").shape(), SkeletonShape::Line);
    assert_eq!(Skeleton::card("c").shape(), SkeletonShape::Card);
}

#[gpui::test]
fn the_shimmer_needs_visibility_and_motion(cx: &mut TestAppContext) {
    for mode in Mode::ALL {
        let (window, _) = open(cx, mode, three_shapes(true));
        window
            .update(cx, |_, _, cx| {
                let theme = crate::theme::Theme::global(cx);
                let visible = Skeleton::block("b").motion(theme, cx);
                let hidden = Skeleton::block("b").visible(false).motion(theme, cx);
                let pulse = Skeleton::line("l")
                    .preset(MotionPreset::HostToolPulse)
                    .motion(theme, cx);
                assert_eq!(hidden, SkeletonMotion::Static, "{mode:?}");
                if matches!(mode, Mode::On) {
                    assert_eq!(
                        visible,
                        SkeletonMotion::Animated(MotionPreset::SkeletonShimmer)
                    );
                    assert_eq!(pulse, SkeletonMotion::Animated(MotionPreset::HostToolPulse));
                } else {
                    assert_eq!(visible, SkeletonMotion::Static, "{mode:?}");
                    assert_eq!(pulse, SkeletonMotion::Static, "{mode:?}");
                }
            })
            .unwrap();
    }
}

#[gpui::test]
fn visible_skeletons_animate_only_with_motion_on(cx: &mut TestAppContext) {
    for mode in Mode::ALL {
        let (window, renders) = open(cx, mode, three_shapes(true));
        let frames = frames_over(window, cx, 2);
        if matches!(mode, Mode::On) {
            assert!(frames > 0, "a visible shimmer animates");
        } else {
            let parked = renders.get();
            assert_eq!(frames, 0, "{mode:?}: reduced motion draws skeletons static");
            assert_eq!(frames_over(window, cx, 2), 0, "{mode:?}");
            assert_eq!(renders.get(), parked, "{mode:?}");
        }
    }
}

/// Hidden skeletons never animate: a minute with motion on requests no frame.
#[gpui::test]
fn hidden_skeletons_stay_idle_for_sixty_seconds(cx: &mut TestAppContext) {
    let (window, renders) = open(cx, Mode::On, three_shapes(false));
    let parked = renders.get();
    assert_eq!(frames_over(window, cx, 60), 0);
    assert_eq!(renders.get(), parked);
}
