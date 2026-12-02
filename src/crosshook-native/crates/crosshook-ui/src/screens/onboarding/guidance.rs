//! The umu-launcher install guidance and the Steam Deck gaming-mode caveats of the review stage
//! (Classic `WizardReviewSummary.tsx`): the description, the install command with Copy command,
//! the caveat items and Open docs.
//!
//! Draws the display model ([`super::display`]): the text is already flattened and bounded,
//! and Copy command appears only for a command the sanitizer leaves unchanged. Classic's
//! "Dismiss reminder" buttons are not drawn: nag dismissals are M3-12, and the onboarding
//! service already leaves dismissed guidance out of the snapshot.

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::buttons::{action_row, command_line, Target};
use super::display::{Deck, Umu};
use super::review::{more_line, Env};
use crate::screens::profiles::dialogs;

/// The umu section's heading.
const UMU_TITLE: &str = "umu-launcher install guidance";
/// The Deck section's heading.
const DECK_TITLE: &str = "Steam Deck gaming-mode caveats";

/// The umu-launcher install guidance.
pub(super) fn umu(
    guidance: &Umu,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut section = section(theme, UMU_TITLE, "onboarding.umu");
    if !guidance.description.is_empty() {
        section = section.child(dialogs::paragraph(theme, guidance.description.clone()));
    }
    if let Some(command) = &guidance.install.command {
        section = section.child(command_line(theme, command));
    }
    let copy = guidance
        .install
        .command
        .as_ref()
        .and_then(|command| command.copy.as_deref());
    section
        .child(action_row(
            copy.map(|text| Target::new("umu.copy", "Copy umu-launcher install command", text)),
            guidance
                .install
                .docs
                .as_deref()
                .map(|url| Target::new("umu.docs", "Open umu-launcher install documentation", url)),
            theme,
            env,
            mcx,
            focus,
            window,
            cx,
        ))
        .into_any_element()
}

/// The Steam Deck gaming-mode caveats.
pub(super) fn deck(
    caveats: &Deck,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut section = section(theme, DECK_TITLE, "onboarding.deck");
    if !caveats.description.is_empty() {
        section = section.child(dialogs::paragraph(theme, caveats.description.clone()));
    }
    section = section.children(caveats.items.iter().enumerate().map(|(index, item)| {
        div()
            .debug_selector(|| format!("onboarding.deck.item.{index}"))
            .flex()
            .flex_row()
            .gap(theme.spacing(8.0))
            .child("\u{2022}")
            .child(item.clone())
    }));
    if caveats.items_hidden > 0 {
        section = section.child(more_line(
            theme,
            caveats.items_hidden,
            "onboarding.deck.items-more",
        ));
    }
    section
        .child(action_row(
            None,
            caveats
                .docs
                .as_deref()
                .map(|url| Target::new("deck.docs", "Open Steam Deck caveats documentation", url)),
            theme,
            env,
            mcx,
            focus,
            window,
            cx,
        ))
        .into_any_element()
}

fn section(theme: &Theme, title: &str, selector: &'static str) -> gpui::Div {
    div()
        .debug_selector(move || selector.into())
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title.to_owned()),
        )
}
