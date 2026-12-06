//! The toast view: the bottom-centre column of visible toasts.
//!
//! The view draws what [`crate::overlay::ToastQueue`] says is visible and reports back
//! through `ToastCallbacks`; it owns no timer and no state. Each card is a status or alert
//! region with a severity tone and icon, its title and body, an optional action button and a
//! dismiss button. The buttons are [`Focusable`]s in [`Zone::Content`] at layer 0, so they are
//! reachable by keyboard and gamepad without trapping focus.
//!
//! Hover is reported through `ToastCallbacks::on_hover`; focus is not, because the host reads
//! it from [`FocusLayer::zones`] and the ids from [`dismiss_id`] and [`action_id`].

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role as FocusRole, Zone};
use crate::icons::Icon;
use crate::overlay::announcer::Politeness;
use crate::overlay::model::toasts::{Severity, ToastEntry, ToastId};
use crate::theme::styles::{
    button, surface, text, tone, ButtonSize, ButtonVariant, IconSize, SurfaceKind, TextRole, Tone,
};
use crate::theme::Theme;

/// The widest a toast card grows, in logical pixels.
pub const TOAST_MAX_WIDTH: f32 = 450.0;

/// Gap between the window's bottom edge and the lowest toast, in logical pixels.
const EDGE_GAP: f32 = 24.0;

/// Gap between stacked cards and between a card's parts, in logical pixels.
const CARD_GAP: f32 = 8.0;

/// The accessible name of the dismiss button.
const DISMISS_LABEL: &str = "Dismiss";

type DismissFn = Rc<dyn Fn(ToastId, &mut Window, &mut App)>;
type ActionFn = Rc<dyn Fn(ToastId, &str, &mut Window, &mut App)>;
type HoverFn = Rc<dyn Fn(ToastId, bool, &mut Window, &mut App)>;

/// What the host does with a toast's events.
pub(crate) struct ToastCallbacks {
    /// The dismiss button was activated.
    pub(crate) on_dismiss: DismissFn,
    /// The action button was activated; the `&str` is the action's caller-chosen id.
    pub(crate) on_action: ActionFn,
    /// The pointer entered (`true`) or left (`false`) a toast.
    pub(crate) on_hover: HoverFn,
}

/// The screen-reader role of a toast: errors and warnings are alerts, the rest status updates.
pub fn severity_role(severity: Severity) -> gpui::Role {
    match severity {
        Severity::Info | Severity::Success => gpui::Role::Status,
        Severity::Warning | Severity::Error => gpui::Role::Alert,
    }
}

/// The status tone of a toast.
pub fn severity_tone(severity: Severity) -> Tone {
    match severity {
        Severity::Info => Tone::Info,
        Severity::Success => Tone::Success,
        Severity::Warning => Tone::Warning,
        Severity::Error => Tone::Danger,
    }
}

/// The icon of a toast.
pub fn severity_icon(severity: Severity) -> Icon {
    match severity {
        Severity::Info => Icon::Info,
        Severity::Success => Icon::CircleCheck,
        Severity::Warning => Icon::TriangleAlert,
        Severity::Error => Icon::CircleX,
    }
}

/// How urgently a toast of `severity` is announced.
pub fn politeness(severity: Severity) -> Politeness {
    match severity {
        Severity::Info | Severity::Success => Politeness::Polite,
        Severity::Warning | Severity::Error => Politeness::Assertive,
    }
}

/// The focus id of a toast's dismiss button.
pub fn dismiss_id(id: ToastId) -> FocusId {
    FocusId::new(format!("toast.{}.dismiss", id.0))
}

/// Resolves the toast belonging to one of its focusable controls without formatting an id.
pub(crate) fn toast_id_from_control(control: &FocusId) -> Option<ToastId> {
    let (id, button) = control.as_str().strip_prefix("toast.")?.split_once('.')?;
    if matches!(button, "action" | "dismiss") {
        Some(ToastId(id.parse().ok()?))
    } else {
        None
    }
}

/// The focus id of a toast's action button.
pub fn action_id(id: ToastId) -> FocusId {
    FocusId::new(format!("toast.{}.action", id.0))
}

/// The toast region for `entries`, or `None` when there is nothing to show.
///
/// Call it while building the root view, so the buttons register with `focus` for this frame.
pub(crate) fn render_toasts(
    entries: &[ToastEntry],
    callbacks: &ToastCallbacks,
    modal_open: bool,
    focus: &mut FocusLayer,
    window: &Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if entries.is_empty() {
        return None;
    }
    let theme = Theme::global(cx).clone();
    let cards: Vec<AnyElement> = entries
        .iter()
        .map(|entry| render_card(&theme, entry, callbacks, modal_open, focus, window, cx))
        .collect();
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(theme.spacing(EDGE_GAP))
            .flex()
            .flex_col()
            .items_center()
            .gap(theme.spacing(CARD_GAP))
            .children(cards)
            .into_any_element(),
    )
}

fn render_card(
    theme: &Theme,
    entry: &ToastEntry,
    callbacks: &ToastCallbacks,
    modal_open: bool,
    focus: &mut FocusLayer,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let spec = &entry.spec;
    let id = entry.id;
    let tint = tone(theme, severity_tone(spec.severity));

    let icon = severity_icon(spec.severity)
        .element()
        .size(theme.scaled(IconSize::Md.logical()))
        .text_color(tint.foreground);

    let mut title_style = text(theme, TextRole::Body);
    title_style.weight = gpui::FontWeight::SEMIBOLD;
    // Untrusted text is clipped to its own box, so stray glyphs cannot reach the buttons.
    let title = title_style.apply(div().overflow_hidden().child(spec.title.clone()));
    let body = spec
        .body
        .clone()
        .map(|body| text(theme, TextRole::Muted).apply(div().overflow_hidden().child(body)));

    let action = spec.action.as_ref().map(|action| {
        let action_key = action.id.clone();
        let on_action = callbacks.on_action.clone();
        let style = button(theme, ButtonVariant::Secondary, ButtonSize::Compact);
        let label = style.apply(
            div()
                .id("button-face")
                .flex()
                .items_center()
                .justify_center()
                .child(action.label.clone()),
            !modal_open,
        );
        Focusable::new(
            action_id(id),
            Zone::Content,
            A11y::new(FocusRole::Button, action.label.clone()),
            label,
        )
        .layer(0)
        // Toast actions can change pages or open dialogs. Keep them unavailable while a modal is open.
        .disabled(modal_open)
        .on_activate(move |window, cx| on_action(id, &action_key, window, cx))
        .build(focus, window, cx)
    });

    let on_dismiss = callbacks.on_dismiss.clone();
    let dismiss_style = button(theme, ButtonVariant::Ghost, ButtonSize::Compact);
    let dismiss = Focusable::new(
        dismiss_id(id),
        Zone::Content,
        A11y::new(FocusRole::Button, DISMISS_LABEL),
        dismiss_style.apply(
            div()
                .id("button-face")
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::X
                        .element()
                        .size(theme.scaled(IconSize::Sm.logical()))
                        .text_color(dismiss_style.foreground),
                ),
            true,
        ),
    )
    .layer(0)
    .on_activate(move |window, cx| on_dismiss(id, window, cx))
    .build(focus, window, cx);

    let on_hover = callbacks.on_hover.clone();
    let gap = theme.spacing(CARD_GAP);
    surface(theme, SurfaceKind::Elevated)
        .apply(
            div()
                .id(("toast", id.0))
                .role(severity_role(spec.severity))
                .aria_label(spec.title.clone())
                // While a modal is open, the card body lets clicks reach the dialog beneath it.
                .when(!modal_open, gpui::InteractiveElement::occlude),
        )
        .border_color(tint.border)
        .max_w(theme.scaled(TOAST_MAX_WIDTH))
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap(gap)
        .on_hover(move |hovered, window, cx| on_hover(id, *hovered, window, cx))
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme.spacing(4.0))
                .child(title)
                .children(body)
                .when_some(action, |column, action| {
                    column.child(
                        div()
                            .pt(theme.spacing(4.0))
                            .when(modal_open, gpui::Div::occlude)
                            .child(action),
                    )
                }),
        )
        .child(div().when(modal_open, gpui::Div::occlude).child(dismiss))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_severity_maps_to_a_screen_reader_role() {
        let expected = [
            (Severity::Info, gpui::Role::Status),
            (Severity::Success, gpui::Role::Status),
            (Severity::Warning, gpui::Role::Alert),
            (Severity::Error, gpui::Role::Alert),
        ];
        for (severity, role) in expected {
            assert_eq!(severity_role(severity), role, "{severity:?}");
        }
    }

    #[test]
    fn every_severity_maps_to_a_tone() {
        let expected = [
            (Severity::Info, Tone::Info),
            (Severity::Success, Tone::Success),
            (Severity::Warning, Tone::Warning),
            (Severity::Error, Tone::Danger),
        ];
        for (severity, tone) in expected {
            assert_eq!(severity_tone(severity), tone, "{severity:?}");
        }
    }

    #[test]
    fn every_severity_maps_to_an_icon() {
        let expected = [
            (Severity::Info, Icon::Info),
            (Severity::Success, Icon::CircleCheck),
            (Severity::Warning, Icon::TriangleAlert),
            (Severity::Error, Icon::CircleX),
        ];
        for (severity, icon) in expected {
            assert_eq!(severity_icon(severity), icon, "{severity:?}");
        }
    }

    #[test]
    fn warnings_and_errors_are_announced_assertively() {
        let expected = [
            (Severity::Info, Politeness::Polite),
            (Severity::Success, Politeness::Polite),
            (Severity::Warning, Politeness::Assertive),
            (Severity::Error, Politeness::Assertive),
        ];
        for (severity, politeness_of) in expected {
            assert_eq!(politeness(severity), politeness_of, "{severity:?}");
        }
    }

    #[test]
    fn the_role_and_the_politeness_agree_for_every_severity() {
        for severity in Severity::ALL {
            let alert = severity_role(severity) == gpui::Role::Alert;
            let assertive = politeness(severity) == Politeness::Assertive;
            assert_eq!(alert, assertive, "{severity:?}");
        }
    }

    #[test]
    fn button_ids_are_dotted_and_unique_per_toast() {
        assert_eq!(dismiss_id(ToastId(7)).as_str(), "toast.7.dismiss");
        assert_eq!(action_id(ToastId(7)).as_str(), "toast.7.action");
        assert_ne!(dismiss_id(ToastId(7)), dismiss_id(ToastId(8)));
        assert_ne!(dismiss_id(ToastId(7)), action_id(ToastId(7)));
    }
}
