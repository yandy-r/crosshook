//! Pieces shared by the profile dialogs (conflict, rename, review): a
//! dialog button and the title / body / button-row frame, drawn inside an
//! `Overlays` modal so focus is trapped and returned by the overlay layer.

use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Window,
};

/// A dialog button with focus id `overlay.<id>.<suffix>`.
#[allow(clippy::too_many_arguments)] // A builder would only rename these.
pub fn button(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    suffix: &str,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let a11y = A11y::new(Role::Button, label.to_owned());
    button_described(
        mcx,
        focus,
        suffix,
        label,
        a11y,
        variant,
        enabled,
        on_activate,
        window,
        cx,
    )
}

/// A button whose own work temporarily prevents activation while it holds focus.
#[allow(clippy::too_many_arguments)]
pub fn busy_button(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    suffix: &str,
    label: &str,
    variant: ButtonVariant,
    busy: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let a11y = A11y::new(Role::Button, label.to_owned());
    button_control(mcx, suffix, label, a11y, variant, !busy, cx)
        .keep_focus_while_disabled()
        .on_activate(on_activate)
        .build(focus, window, cx)
}

/// Like [`button`], with the accessible name and state in `a11y`: for a button whose visible
/// label does not say what it acts on (one of several `Copy command` buttons) or that
/// discloses something (`expanded`).
#[allow(clippy::too_many_arguments)] // A builder would only rename these.
pub fn button_described(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    suffix: &str,
    label: &str,
    a11y: A11y,
    variant: ButtonVariant,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    button_control(mcx, suffix, label, a11y, variant, enabled, cx)
        .on_activate(on_activate)
        .build(focus, window, cx)
}

fn button_control(
    mcx: &ModalCx,
    suffix: &str,
    label: &str,
    a11y: A11y,
    variant: ButtonVariant,
    enabled: bool,
    cx: &App,
) -> Focusable {
    let theme = Theme::global(cx).clone();
    let face = styles::button(&theme, variant, ButtonSize::Regular)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.to_owned());
    mcx.focusable(suffix, a11y, face).disabled(!enabled)
}

/// The title, the body rows and the right-aligned button row.
pub fn frame(
    theme: &Theme,
    title: &str,
    body: Vec<AnyElement>,
    buttons: Vec<AnyElement>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div().overflow_hidden())
                .child(title.to_owned()),
        )
        .children(body)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}

/// A muted paragraph.
pub fn paragraph(theme: &Theme, text: impl Into<String>) -> AnyElement {
    styles::text(theme, TextRole::Muted)
        .apply(div().overflow_hidden())
        .child(text.into())
        .into_any_element()
}
