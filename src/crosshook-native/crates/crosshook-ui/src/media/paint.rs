//! [`paint_cover`]: draws a cached cover and then frees its CPU-side pixels
//! (YAN-2795).
//!
//! `img(ImageSource::Render(..))` sizes the image from its pixels, so a
//! released cover (a 1x1 stub, see [`Cover::release_pixels`]) would draw at
//! the wrong size. This element fits the texture into its own bounds from the
//! size in its [`CoverKey`] instead (`object-fit: cover`, as the `img` it
//! replaces). After the paint the atlas holds its own copy of the pixels (an
//! upload is queued with a copy of the bytes), so the cache drops the decoded
//! buffer and notifies its observers, whose next render lets go of their own
//! clones (cached tile views hold one until then).
//!
//! The atlas belongs to the window: a [`CoverArt`] whose covers are painted
//! this way must only be painted in one window. When gpui empties the atlas
//! (a lost GPU device, repeated frame errors), [`CoverArt`] reloads its covers.

use gpui::{
    canvas, size, App, Bounds, Corners, DevicePixels, Entity, IntoElement, ObjectFit, Pixels,
    Styled as _, Window,
};

use super::cover::{Cover, CoverKey};
use super::cover_art::CoverArt;

/// A full-size element that paints `cover` (cached in `art` under `key`) and
/// then releases the cover's CPU-side pixels in `art`.
pub fn paint_cover(art: Entity<CoverArt>, key: CoverKey, cover: Cover) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let side = |pixels: u32| DevicePixels(i32::try_from(pixels).unwrap_or(i32::MAX));
            let texture = size(side(key.size.width()), side(key.size.height()));
            let image_bounds = ObjectFit::Cover.get_bounds(bounds, texture);
            // `paint_image` returns early, uploading nothing, for an empty
            // area; the pixels must then stay for a later paint.
            let visible = bounds.intersect(&image_bounds);
            if visible.size.width <= Pixels::ZERO || visible.size.height <= Pixels::ZERO {
                return;
            }
            let image = cover.image.id;
            if let Err(error) = window.paint_image(
                bounds,
                image_bounds,
                Corners::default(),
                cover.image,
                0,
                false,
            ) {
                tracing::warn!(%error, "cover texture could not be painted");
                return;
            }
            // Observers render again, so cached views drop their clones of
            // the full-pixel cover too.
            art.update(cx, |art, cx| {
                if art.release_pixels(&key, image) {
                    cx.notify();
                }
            });
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::sync::Arc;

    use gpui::{
        div, point, px, size, AppContext as _, ParentElement as _, RenderImage, Styled as _,
        TestAppContext,
    };
    use image::{Frame, RgbaImage};

    use super::paint_cover;
    use crate::bridge::LocalFuture;
    use crate::media::cover::{ContentHash, Cover, CoverFailure, CoverKey, TextureSize};
    use crate::media::{CoverArt, CoverSource, CoverState};

    /// Answers every load at once with a 4x6 cover that holds real pixels.
    struct Resident;

    impl CoverSource for Resident {
        fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
            let image = RenderImage::new([Frame::new(RgbaImage::new(4, 6))]);
            let cover = Cover {
                image: Arc::new(image),
                colour: None,
                hash: ContentHash::of(b"resident"),
                bytes: 4 * 6 * 4,
            };
            Box::pin(async move { Ok(cover) })
        }
    }

    #[gpui::test]
    fn painting_uploads_the_texture_then_frees_the_pixels(cx: &mut TestAppContext) {
        let art = cx.new(|cx| CoverArt::new(Rc::new(Resident), cx));
        let key = CoverKey::new("440", TextureSize::new(4, 6)).expect("key");
        art.update(cx, |art, cx| art.want([key.clone()], cx));
        cx.run_until_parked();
        let cover = match art.update(cx, |art, _| art.state(&key)) {
            CoverState::Ready(cover) => cover,
            other => panic!("cover not ready: {other:?}"),
        };
        let notified = Rc::new(std::cell::Cell::new(0));
        let counter = notified.clone();
        cx.update(|cx| {
            cx.observe(&art, move |_, _| counter.set(counter.get() + 1))
                .detach();
        });
        let window = cx.add_empty_window();

        // Nothing is uploaded for an empty box, so the pixels stay.
        let (art_view, key_view, cover_view) = (art.clone(), key.clone(), cover.clone());
        window.draw(point(px(0.), px(0.)), size(px(40.), px(60.)), |_, _| {
            div()
                .w(px(0.))
                .h(px(60.))
                .child(paint_cover(art_view, key_view, cover_view))
        });
        assert!(art.update(window, |art, _| match art.state(&key) {
            CoverState::Ready(cover) => cover.holds_pixels(),
            _ => false,
        }));

        let (art_view, key_view) = (art.clone(), key.clone());
        let image = cover.image.clone();
        window.draw(point(px(0.), px(0.)), size(px(40.), px(60.)), |_, _| {
            div()
                .w(px(40.))
                .h(px(60.))
                .child(paint_cover(art_view, key_view, cover))
        });
        let released = match art.update(window, |art, _| art.state(&key)) {
            CoverState::Ready(cover) => cover,
            other => panic!("cover not ready: {other:?}"),
        };
        assert!(!released.holds_pixels(), "the decoded buffer is freed");
        window.run_until_parked();
        assert_eq!(
            notified.get(),
            1,
            "observers render again and drop their full-pixel clones"
        );
        assert_eq!(released.image.id, image.id);
        window.update(|window, _| {
            assert!(
                window.has_image_atlas_entry(&image),
                "the atlas kept its copy"
            );
        });
    }

    #[gpui::test]
    fn covers_trimmed_while_drawing_leave_the_atlas(cx: &mut TestAppContext) {
        // Room for one 4x6 cover beyond the wanted ones.
        let budget = crate::media::atlas::footprint(TextureSize::new(4, 6));
        let art = cx.new(|cx| CoverArt::with_budget(Rc::new(Resident), budget, cx));
        let first = CoverKey::new("440", TextureSize::new(4, 6)).expect("key");
        let second = CoverKey::new("550", TextureSize::new(4, 6)).expect("key");
        art.update(cx, |art, cx| art.want([first.clone(), second.clone()], cx));
        cx.run_until_parked();
        let cover = match art.update(cx, |art, _| art.state(&first)) {
            CoverState::Ready(cover) => cover,
            other => panic!("cover not ready: {other:?}"),
        };
        let image = cover.image.clone();
        let window = cx.add_empty_window();
        let (art_view, key_view) = (art.clone(), first.clone());
        window.draw(point(px(0.), px(0.)), size(px(40.), px(60.)), |_, _| {
            div()
                .w(px(40.))
                .h(px(60.))
                .child(paint_cover(art_view, key_view, cover))
        });
        window.update(|window, _| assert!(window.has_image_atlas_entry(&image)));

        // The Library asks for its covers while it draws, when gpui has taken
        // the window out of the app: scrolling on trims `first`.
        let art_view = art.clone();
        window.draw(point(px(0.), px(0.)), size(px(40.), px(60.)), |_, cx| {
            art_view.update(cx, |art, cx| art.want([second], cx));
            div()
        });
        window.run_until_parked();
        assert!(matches!(
            art.update(window, |art, _| art.state(&first)),
            CoverState::Loading
        ));
        window.update(|window, _| {
            assert!(
                !window.has_image_atlas_entry(&image),
                "the trimmed cover left the atlas"
            );
        });
    }
}
