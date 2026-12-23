//! Cover-backed, contrast-safe profile section tabs. The only blur is the
//! cached M1-46 pre-blur from `art.rs`; the scrim and the layers are the
//! shared [`crate::theme::backdrop::scrim`], this module adds the tab colours.

use crosshook_view_model::profile::backdrop::{
    backdrop_contrast_with_text_alpha, contrast_ratio, BackdropContrast, Rgb as VmRgb,
    MIN_LARGE_RATIO,
};
use crosshook_widgets::theme::{ColorToken, Contrast, Theme};
use gpui::{div, px, AnyElement, Hsla, IntoElement, ParentElement as _, Styled as _};

use super::{ProfileEditorView, ID_PREFIX};
use crate::media::Rgb;
use crate::theme::backdrop::scrim::{backdrop_surface, hsla, scrim_over, text_colour, to_vm};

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
        // Tab labels are body text in both states. Checking both channels at
        // 4.5 is intentionally stronger than treating the inactive tab as
        // large text; the separate 3:1 large-text rule is unit-tested.
        // Once the pre-blur exists, its actual brightest/darkest pixel is
        // tested; dominant is only the pending fallback.
        let extremes = self.backdrop_extremes().unwrap_or((dominant, dominant));
        let row = scrim_over(theme, extremes, ColorToken::TextMuted);
        let art = to_vm(dominant);
        let (text, text_alpha) = text_colour(theme, ColorToken::Text);
        let high = theme.options().contrast == Contrast::High;
        let active =
            backdrop_contrast_with_text_alpha(art, art, text, text, text_alpha, text_alpha, high);
        let art_accent = dominant.accent();
        let accent = if contrast_ratio(to_vm(art_accent), active.composite) >= MIN_LARGE_RATIO {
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
        backdrop_surface(ID_PREFIX, self.backdrop_image(), &style.row, px(0.))
            .border_b(theme.scaled(1.0))
            .border_color(style.accent.to_hsla())
            .child(div().relative().child(tabs))
            .into_any_element()
    }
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
