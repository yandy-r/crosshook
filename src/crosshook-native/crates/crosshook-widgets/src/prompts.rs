//! The controller prompt legend (YAN-813): a row of pad glyphs with what each does, for the
//! entries [`crosshook_view_model::navigation::prompts::prompt_legend`] selects. Plain data in,
//! no state, no callbacks.
//!
//! The legend is visual help for controller users: the glyphs and labels are not in the
//! accessibility tree (the controls they act on already report their own names and roles), so
//! a screen reader does not re-read it on every focus move.

use crosshook_view_model::navigation::prompts::{Prompt, PromptButton};
use gpui::{div, Div, IntoElement, ParentElement as _, Styled as _};

use crate::icons::{PadButton, PadLayout};
use crate::theme::styles::{self, IconSize, TextRole};
use crate::theme::{ColorToken, Theme};

/// The pad buttons that draw `button`: one glyph, or the pair for a bumper or trigger cycle.
pub fn glyphs(button: PromptButton) -> &'static [PadButton] {
    match button {
        PromptButton::Confirm => &[PadButton::Confirm],
        PromptButton::Back => &[PadButton::Back],
        PromptButton::ContextMenu => &[PadButton::ContextMenu],
        PromptButton::Bumpers => &[PadButton::LeftBumper, PadButton::RightBumper],
        PromptButton::Triggers => &[PadButton::LeftTrigger, PadButton::RightTrigger],
    }
}

/// The legend: each prompt's glyphs on `layout`, then its label, in one wrapping row.
pub fn legend(theme: &Theme, layout: PadLayout, prompts: &[Prompt]) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(16.0))
        .children(prompts.iter().map(|prompt| entry(theme, layout, *prompt)))
}

fn entry(theme: &Theme, layout: PadLayout, prompt: Prompt) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.spacing(6.0))
        .children(glyphs(prompt.button).iter().map(|button| {
            styles::icon(theme, button.glyph(layout), IconSize::Lg, ColorToken::Text).flex_none()
        }))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(prompt.label),
        )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crosshook_view_model::navigation::prompts::{prompt_legend, PromptContext};

    use super::*;

    #[test]
    fn every_prompt_button_maps_to_distinct_glyphs_on_every_layout() {
        let buttons = [
            PromptButton::Confirm,
            PromptButton::Back,
            PromptButton::ContextMenu,
            PromptButton::Bumpers,
            PromptButton::Triggers,
        ];
        for layout in PadLayout::ALL {
            let mut seen = BTreeSet::new();
            for button in buttons {
                let pads = glyphs(button);
                assert!(!pads.is_empty(), "{button:?}");
                for pad in pads {
                    assert!(seen.insert(pad.glyph(layout)), "{layout:?} {pad:?} reused");
                }
            }
        }
    }

    #[test]
    fn the_full_legend_draws_every_navigation_button_but_the_dpad() {
        let legend = prompt_legend(PromptContext {
            modal: false,
            context_menu: true,
            zone_cycling: false,
        });
        let pads: BTreeSet<_> = legend
            .iter()
            .flat_map(|prompt| glyphs(prompt.button))
            .map(|pad| format!("{pad:?}"))
            .collect();
        let all: BTreeSet<_> = PadButton::ALL
            .iter()
            .filter(|pad| **pad != PadButton::Dpad)
            .map(|pad| format!("{pad:?}"))
            .collect();
        assert_eq!(pads, all);
    }
}
