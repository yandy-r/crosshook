//! Scroll containers registered with the focus layer, and the short reveal animation after a
//! keyboard or D-pad move. The handles are supplied by views because gpui does not expose a
//! control's ancestors through its focus handle.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{ease_out_quint, point, px, App, Pixels, ScrollHandle, Window};

use super::geometry::{reveal_delta, Rect};
use super::item::FocusId;
use crate::theme::{DurationToken, Theme};

struct Region {
    handle: ScrollHandle,
    layer: u32,
    /// Explicit control membership supplied by the view. Window rectangles alone cannot prove
    /// ancestry: a fixed footer can overlap the off-screen content extent behind it.
    contains: Rc<dyn Fn(&FocusId) -> bool>,
    /// The offset when this region registered for the frame whose prepaint produced the focus
    /// rects. A tween may advance the live handle after that frame; reveal math must stay with the
    /// rendered geometry even when another key arrives before the next repaint.
    rendered_offset: gpui::Point<Pixels>,
}

/// The scroll containers drawn in one frame plus the reveal currently running, if any.
#[derive(Default)]
pub(crate) struct Scrolls {
    regions: Vec<Region>,
    animation: Option<Rc<RefCell<Tween>>>,
}

impl Scrolls {
    pub(crate) fn clear(&mut self) {
        self.regions.clear();
    }

    pub(crate) fn track(
        &mut self,
        handle: &ScrollHandle,
        layer: u32,
        contains: impl Fn(&FocusId) -> bool + 'static,
    ) {
        self.regions.push(Region {
            handle: handle.clone(),
            layer,
            contains: Rc::new(contains),
            rendered_offset: handle.offset(),
        });
    }

    /// Cancels the current reveal without changing the user's scroll position.
    pub(crate) fn cancel(&mut self) {
        if let Some(animation) = self.animation.take() {
            animation.borrow_mut().active = false;
        }
    }

    /// Reveals `target` in its nearest registered container that explicitly contains `id` on the
    /// same focus layer.
    pub(crate) fn reveal(
        &mut self,
        id: &FocusId,
        target: Rect,
        layer: u32,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.cancel();

        // Explicit membership rejects fixed siblings and unrelated containers. The smallest
        // matching viewport is the innermost one in ordinary nested layouts; later registration
        // wins a tie.
        let mut selected = None;
        let mut selected_area = f32::INFINITY;
        for region in self
            .regions
            .iter()
            .filter(|region| region.layer == layer && (region.contains)(id))
        {
            let viewport = viewport(&region.handle);
            if viewport.width <= 0.0 || viewport.height <= 0.0 {
                continue;
            }
            let offset = region.rendered_offset;
            let area = viewport.width * viewport.height;
            if area <= selected_area {
                selected = Some((region.handle.clone(), offset));
                selected_area = area;
            }
        }
        let Some((handle, rendered_offset)) = selected else {
            return;
        };

        let from = handle.offset();
        let max = handle.max_offset();
        let delta = reveal_delta(target, viewport(&handle));
        let to = point(
            clamp_offset(rendered_offset.x, delta.0, max.x),
            clamp_offset(rendered_offset.y, delta.1, max.y),
        );
        if to == from {
            return;
        }

        let Some(duration) = reveal_duration(cx).filter(|duration| !duration.is_zero()) else {
            handle.set_offset(to);
            window.refresh();
            return;
        };
        let animation = Rc::new(RefCell::new(Tween {
            active: true,
            handle,
            from,
            to,
            start: cx.background_executor().now(),
            duration,
            last_offset: from,
        }));
        self.animation = Some(animation.clone());
        window.on_next_frame(move |window, cx| Tween::step(animation, window, cx));
    }
}

fn viewport(handle: &ScrollHandle) -> Rect {
    let bounds = handle.bounds();
    Rect::new(
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    )
}

fn clamp_offset(rendered: Pixels, delta: f32, max: Pixels) -> Pixels {
    px((rendered.as_f32() + delta).clamp(-max.as_f32(), 0.0))
}

fn motion_reduced(cx: &App) -> bool {
    cx.reduce_motion()
        || cx
            .try_global::<Theme>()
            .is_some_and(|theme| !theme.animates())
}

fn reveal_duration(cx: &App) -> Option<Duration> {
    if motion_reduced(cx) {
        return None;
    }
    let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
    Some(theme.duration(DurationToken::TransitionStandard))
}

struct Tween {
    active: bool,
    handle: ScrollHandle,
    from: gpui::Point<Pixels>,
    to: gpui::Point<Pixels>,
    start: Instant,
    duration: Duration,
    /// The offset this tween last wrote. Anything else means the user scrolled or layout clamped
    /// the handle, so the next step stops instead of fighting that change.
    last_offset: gpui::Point<Pixels>,
}

impl Tween {
    fn step(tween: Rc<RefCell<Self>>, window: &mut Window, cx: &mut App) {
        let continue_animating = {
            let mut tween = tween.borrow_mut();
            if !tween.active {
                return;
            }
            if tween.handle.offset() != tween.last_offset {
                tween.active = false;
                return;
            }

            let elapsed = cx.background_executor().now().duration_since(tween.start);
            let progress = (elapsed.as_secs_f32() / tween.duration.as_secs_f32()).clamp(0.0, 1.0);
            let done = motion_reduced(cx) || progress >= 1.0;
            let eased = if done {
                1.0
            } else {
                ease_out_quint()(progress)
            };
            let offset = point(
                interpolate(tween.from.x, tween.to.x, eased),
                interpolate(tween.from.y, tween.to.y, eased),
            );
            tween.handle.set_offset(offset);
            tween.last_offset = offset;
            if done {
                tween.active = false;
            }
            !done
        };

        window.refresh();
        if continue_animating {
            window.on_next_frame(move |window, cx| Self::step(tween, window, cx));
        }
    }
}

fn interpolate(from: Pixels, to: Pixels, progress: f32) -> Pixels {
    px(from.as_f32() + (to.as_f32() - from.as_f32()) * progress)
}
