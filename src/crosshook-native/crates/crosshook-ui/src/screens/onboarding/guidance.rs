//! The umu-launcher install guidance and the Steam Deck gaming-mode caveats of the review stage
//! (Classic `WizardReviewSummary.tsx`): the description, the install command with Copy command,
//! the caveat items and Open docs.
//!
//! Draws the display model ([`super::display`]): the text is already flattened and bounded,
//! and Copy command appears only for a command the sanitizer leaves unchanged. With the shell's
//! nag board, each section also offers Classic's "Dismiss reminder", which dismisses through
//! the board ([`super::nags`], YAN-2814), and the section hides once the board has it
//! dismissed.

use crosshook_view_model::nags::NagId;
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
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
/// Classic's label of the two reminders' dismiss buttons.
pub const DISMISS_REMINDER: &str = "Dismiss reminder";

/// The umu-launcher install guidance; `dismissible` adds Dismiss reminder.
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
pub(super) fn umu(
    guidance: &Umu,
    dismissible: bool,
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
    let row = action_row(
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
    );
    let dismiss = dismissible.then(|| {
        dismiss_button(
            NagId::UmuInstall,
            "umu.dismiss",
            "Dismiss umu-launcher reminder",
            env,
            mcx,
            focus,
            window,
            cx,
        )
    });
    section
        .child(actions(theme, row, dismiss))
        .into_any_element()
}

/// The Steam Deck gaming-mode caveats; `dismissible` adds Dismiss reminder.
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
pub(super) fn deck(
    caveats: &Deck,
    dismissible: bool,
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
    let row = action_row(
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
    );
    let dismiss = dismissible.then(|| {
        dismiss_button(
            NagId::SteamDeckCaveats,
            "deck.dismiss",
            "Dismiss Steam Deck caveats reminder",
            env,
            mcx,
            focus,
            window,
            cx,
        )
    });
    section
        .child(actions(theme, row, dismiss))
        .into_any_element()
}

/// A Dismiss reminder button (`suffix`) for `id`, named `name`; it dismisses through the
/// shared nag board, which hides the section at once and toasts a failed write.
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn dismiss_button(
    id: NagId,
    suffix: &str,
    name: &str,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let dismiss = env.dismiss.clone();
    crate::screens::profiles::dialogs::button_described(
        mcx,
        focus,
        suffix,
        DISMISS_REMINDER,
        A11y::new(Role::Button, name),
        ButtonVariant::Secondary,
        true,
        move |window, cx| dismiss(id.clone(), window, cx),
        window,
        cx,
    )
}

/// The section's action row, then Dismiss reminder when given.
fn actions(theme: &Theme, row: AnyElement, dismiss: Option<AnyElement>) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(row)
        .children(dismiss)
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
