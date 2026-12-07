//! The controller prompt legend (YAN-813): a row of pad glyphs with what each does, for the
//! entries [`crosshook_view_model::navigation::prompts::prompt_legend`] selects. Plain data in,
//! no state, no callbacks.
//!
//! Each action has a static accessibility label. The button art is decorative.

use crosshook_view_model::navigation::prompts::{Prompt, PromptButton};
use gpui::{div, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _};

use crate::a11y::Region;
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
pub fn legend(theme: &Theme, layout: PadLayout, prompts: &[Prompt], cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(16.0))
        .children(
            prompts
                .iter()
                .map(|prompt| entry(theme, layout, *prompt, cx)),
        )
}

fn entry(theme: &Theme, layout: PadLayout, prompt: Prompt, cx: &App) -> impl IntoElement {
    let size = theme.scaled(IconSize::Lg.logical());
    let ink = theme.color(ColorToken::Text);
    let row = div()
        .id(("controller-prompt", prompt.button as usize))
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.spacing(6.0))
        .children(
            glyphs(prompt.button)
                .iter()
                .map(|button| button.glyph(layout).element(size, ink)),
        )
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(prompt.label),
        );
    Region::Label.named(row, prompt.label, cx)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use crosshook_view_model::navigation::prompts::{prompt_legend, PromptContext};
    use gpui::{accesskit::Role, TestAppContext};

    use super::*;
    use crate::a11y::snapshot::{self, Recorder};

    #[gpui::test]
    fn accessibility_exposes_only_the_action_in_each_layout(cx: &mut TestAppContext) {
        let prompts = prompt_legend(PromptContext {
            context_menu: true,
            ..PromptContext::default()
        });
        cx.update(|cx| {
            cx.set_global(Recorder::default());
            for layout in PadLayout::ALL {
                snapshot::clear(cx);
                let _legend = legend(&Theme::default(), layout, &prompts, cx);
                let (tree, _) = snapshot::tree(cx);
                let labels: Vec<_> = tree
                    .nodes
                    .iter()
                    .filter(|(_, node)| node.role() == Role::Label)
                    .map(|(_, node)| node.value().expect("action label"))
                    .collect();
                assert_eq!(
                    labels,
                    prompts
                        .iter()
                        .map(|prompt| prompt.label)
                        .collect::<Vec<_>>()
                );
                for (_, node) in &tree.nodes {
                    assert_ne!(node.role(), Role::Image, "decorative glyph");
                }
            }
        });
    }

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
            let mut seen = HashSet::new();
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
