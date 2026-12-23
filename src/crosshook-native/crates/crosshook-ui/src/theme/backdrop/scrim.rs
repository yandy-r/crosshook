//! The contrast-safe scrim over pre-blurred art, and the element that draws
//! both behind a surface's content. Shared by the profile editor's section
//! tabs and the Hero Detail header.

use std::sync::Arc;

use crosshook_view_model::profile::backdrop::{
    backdrop_contrast_with_text_alpha, contrast_ratio, BackdropContrast, Rgb as VmRgb,
};
use crosshook_widgets::theme::{ColorToken, Contrast, Theme};
use gpui::{
    div, img, Div, Hsla, ImageSource, InteractiveElement as _, ObjectFit, ParentElement as _,
    Pixels, RenderImage, Stateful, Styled as _, StyledImage as _,
};

use crate::media::Rgb;

/// The scrim that keeps `text` readable over art. `extremes` are the darkest
/// and brightest pixels of the pre-blurred texture
/// ([`super::BackdropTexture::contrast_extremes`]): the one closer to the text
/// is tested, so every other pixel contrasts at least as well.
pub fn scrim_over(theme: &Theme, extremes: (Rgb, Rgb), text: ColorToken) -> BackdropContrast {
    let (darkest, brightest) = extremes;
    let art = if is_light(theme, text) {
        brightest
    } else {
        darkest
    };
    let (colour, alpha) = text_colour(theme, text);
    backdrop_contrast_with_text_alpha(
        to_vm(art),
        text_colour(theme, ColorToken::Bg).0,
        colour,
        colour,
        alpha,
        alpha,
        theme.options().contrast == Contrast::High,
    )
}

/// Whether `text` is light, so bright art is what lowers its contrast.
fn is_light(theme: &Theme, text: ColorToken) -> bool {
    let (colour, _) = text_colour(theme, text);
    contrast_ratio(colour, VmRgb::BLACK) >= contrast_ratio(colour, VmRgb::WHITE)
}

/// A surface that draws `image` under its scrim, behind the children the
/// caller adds (wrap them in a `relative` element). Without an image it is the
/// opaque composite the contrast was checked against.
pub fn backdrop_surface(
    prefix: &'static str,
    image: Option<Arc<RenderImage>>,
    contrast: &BackdropContrast,
    radius: Pixels,
) -> Stateful<Div> {
    let layer = |name: &'static str| {
        div()
            .id(format!("{prefix}.{name}"))
            .debug_selector(move || format!("{prefix}.{name}"))
    };
    let fill = if image.is_some() {
        hsla(contrast.scrim, contrast.alpha)
    } else {
        hsla(contrast.composite, 1.0)
    };
    layer("backdrop")
        .relative()
        .overflow_hidden()
        .rounded(radius)
        .bg(hsla(contrast.composite, 1.0))
        .children(image.map(|image| {
            // Absolute, so the panel sizes the image: in flow its height
            // follows the texture's shape, and the rounded corners fall
            // outside the panel.
            layer("backdrop-image").absolute().size_full().child(
                img(ImageSource::Render(image))
                    .debug_selector(move || format!("{prefix}.backdrop-texture"))
                    .absolute()
                    .size_full()
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover),
            )
        }))
        .child(
            layer("backdrop-scrim")
                .absolute()
                .size_full()
                .rounded(radius)
                .bg(fill),
        )
}

/// A theme colour as the contrast check takes it: 8-bit channels and alpha.
pub fn text_colour(theme: &Theme, token: ColorToken) -> (VmRgb, f32) {
    let colour = theme.rgba(token);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    (
        VmRgb::new(channel(colour.r), channel(colour.g), channel(colour.b)),
        colour.a.clamp(0.0, 1.0),
    )
}

/// An art colour as the contrast check takes it.
pub fn to_vm(colour: Rgb) -> VmRgb {
    VmRgb::new(colour.r, colour.g, colour.b)
}

/// A contrast-check colour as gpui paints it.
pub fn hsla(colour: VmRgb, alpha: f32) -> Hsla {
    gpui::Rgba {
        r: f32::from(colour.r) / 255.0,
        g: f32::from(colour.g) / 255.0,
        b: f32::from(colour.b) / 255.0,
        a: alpha,
    }
    .into()
}
