//! Cover-backed, contrast-safe profile section tabs. The only blur is the
//! cached M1-46 pre-blur from `art.rs`; this module computes colours and draws.

use crosshook_view_model::profile::backdrop::{
    backdrop_contrast_with_text_alpha, contrast_ratio, BackdropContrast, Rgb as VmRgb,
    MIN_LARGE_RATIO,
};
use crosshook_widgets::theme::{ColorToken, Contrast, Theme};
use gpui::{
    div, img, AnyElement, Hsla, ImageSource, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, Styled as _, StyledImage as _,
};

use super::{ProfileEditorView, ID_PREFIX};
use crate::media::Rgb;

/// All style inputs used by the tinted tab renderer and its snapshot probes.
#[derive(Debug, Clone, Copy)]
pub(super) struct BackdropStyle {
    pub row: BackdropContrast,
    pub active: BackdropContrast,
    pub accent: Rgb,
}

impl ProfileEditorView {
    pub(super) fn backdrop_style(&self, theme: &Theme) -> Option<BackdropStyle> {
        let dominant = self.backdrop_colour()?;
        let dominant = VmRgb::new(dominant.r, dominant.g, dominant.b);
        let high = theme.options().contrast == Contrast::High;
        // Tab labels are body text in both states. Checking both channels at
        // 4.5 is intentionally stronger than treating the inactive tab as
        // large text; the separate 3:1 large-text rule is unit-tested.
        let (muted, muted_alpha) = vm_text(theme, ColorToken::TextMuted);
        let (text, text_alpha) = vm_text(theme, ColorToken::Text);
        let light_text = contrast_ratio(muted, VmRgb::BLACK) >= contrast_ratio(muted, VmRgb::WHITE);
        // Once the pre-blur exists, test the actual brightest/darkest pixel
        // for this text direction; dominant is only the pending fallback.
        let row_art = self
            .backdrop_extremes()
            .map(|(darkest, brightest)| vm_from_media(if light_text { brightest } else { darkest }))
            .unwrap_or(dominant);
        let row = backdrop_contrast_with_text_alpha(
            row_art,
            vm_colour(theme, ColorToken::Bg),
            muted,
            muted,
            muted_alpha,
            muted_alpha,
            high,
        );
        let active = backdrop_contrast_with_text_alpha(
            dominant, dominant, text, text, text_alpha, text_alpha, high,
        );
        let art_accent = self.backdrop_colour()?.accent();
        let accent =
            if contrast_ratio(vm_from_media(art_accent), active.composite) >= MIN_LARGE_RATIO {
                art_accent
            } else {
                let white = contrast_ratio(VmRgb::WHITE, active.composite);
                let black = contrast_ratio(VmRgb::BLACK, active.composite);
                media_from_vm(if white >= black {
                    VmRgb::WHITE
                } else {
                    VmRgb::BLACK
                })
            };
        Some(BackdropStyle {
            row,
            active,
            accent,
        })
    }

    pub(super) fn draw_backdrop(
        &self,
        tabs: AnyElement,
        theme: &Theme,
        style: BackdropStyle,
    ) -> AnyElement {
        let image = self.backdrop_image();
        let fill = if image.is_some() {
            hsla(style.row.scrim, style.row.alpha)
        } else {
            // Pending/failed pre-blur: use the exact opaque composite the
            // view-model checked, rather than painting a translucent scrim
            // over an unrelated parent colour.
            hsla(style.row.composite, 1.0)
        };
        div()
            .id(format!("{ID_PREFIX}.backdrop"))
            .debug_selector(|| format!("{ID_PREFIX}.backdrop"))
            .relative()
            .overflow_hidden()
            .bg(hsla(style.row.composite, 1.0))
            .border_b(theme.scaled(1.0))
            .border_color(style.accent.to_hsla())
            .children(image.map(|image| {
                div()
                    .id(format!("{ID_PREFIX}.backdrop-image"))
                    .debug_selector(|| format!("{ID_PREFIX}.backdrop-image"))
                    .absolute()
                    .size_full()
                    .child(
                        img(ImageSource::Render(image))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
            }))
            .child(
                div()
                    .id(format!("{ID_PREFIX}.backdrop-scrim"))
                    .debug_selector(|| format!("{ID_PREFIX}.backdrop-scrim"))
                    .absolute()
                    .size_full()
                    .bg(fill),
            )
            .child(div().relative().child(tabs))
            .into_any_element()
    }
}

fn vm_colour(theme: &Theme, token: ColorToken) -> VmRgb {
    vm_text(theme, token).0
}

fn vm_text(theme: &Theme, token: ColorToken) -> (VmRgb, f32) {
    let colour = theme.rgba(token);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    (
        VmRgb::new(channel(colour.r), channel(colour.g), channel(colour.b)),
        colour.a.clamp(0.0, 1.0),
    )
}

fn vm_from_media(colour: Rgb) -> VmRgb {
    VmRgb::new(colour.r, colour.g, colour.b)
}

fn media_from_vm(colour: VmRgb) -> Rgb {
    Rgb {
        r: colour.r,
        g: colour.g,
        b: colour.b,
    }
}

pub(super) fn active_background(style: &BackdropStyle) -> Hsla {
    hsla(style.active.composite, 1.0)
}

fn hsla(colour: VmRgb, alpha: f32) -> Hsla {
    gpui::Rgba {
        r: f32::from(colour.r) / 255.0,
        g: f32::from(colour.g) / 255.0,
        b: f32::from(colour.b) / 255.0,
        a: alpha,
    }
    .into()
}
