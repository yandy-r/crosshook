//! The profile review dialog (Classic `ProfileReviewModal` parity): a
//! read-only summary of a profile before it is written, with a status chip,
//! label/value rows (`Not set` when empty) and Cancel / confirm buttons.
//!
//! Reusable: the profile workspace shows it before a new profile replaces
//! a saved one of the same name; the M3 install and community-import flows
//! open it with their own rows and labels. Escape and Cancel answer `false`,
//! only the confirm button `true`; focus opens on Cancel and returns to the
//! opener when it closes (overlay layer).

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, Overlays};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{div, App, IntoElement as _, ParentElement as _, Styled as _, Window};

use super::dialogs;

/// Shown for an empty value.
pub const NOT_SET: &str = "Not set";
/// Focus suffix of the confirm button.
pub const CONFIRM: &str = "confirm";
/// Focus suffix of the cancel button.
pub const CANCEL: &str = "cancel";

/// What the review shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSpec {
    /// Dialog title.
    pub title: String,
    /// Status chip text.
    pub status: String,
    /// Status chip tone.
    pub tone: Tone,
    /// Label / value rows.
    pub rows: Vec<(String, String)>,
    /// Explanatory text under the rows.
    pub description: String,
    /// Confirm button label.
    pub confirm_label: String,
    /// Whether confirming is destructive (danger button).
    pub destructive: bool,
}

/// One row's shown value: one line, `Not set` when empty.
pub fn shown_value(value: &str) -> String {
    match one_line(value, 200) {
        value if value.trim().is_empty() => NOT_SET.to_owned(),
        value => value,
    }
}

type ResultFn = Box<dyn FnOnce(bool, &mut Window, &mut App)>;

/// Opens the review. `on_result` runs once with the answer after the dialog
/// closed; `None` (and no call) when the overlay stack is full.
pub fn open(
    overlays: &Overlays,
    spec: ReviewSpec,
    on_result: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Option<ModalId> {
    let answer: Rc<RefCell<Option<bool>>> = Rc::new(RefCell::new(None));
    let result: Rc<RefCell<Option<ResultFn>>> = Rc::new(RefCell::new(Some(Box::new(on_result))));
    let id_slot: Rc<RefCell<Option<ModalId>>> = Rc::new(RefCell::new(None));
    let modal = ModalSpec::new(spec.title.clone())
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .description(&spec.description)
        .initial_focus(CANCEL)
        .on_dismiss({
            let answer = answer.clone();
            move |_, _, window, cx| {
                let confirmed = answer.borrow_mut().take().unwrap_or(false);
                if let Some(result) = result.borrow_mut().take() {
                    result(confirmed, window, cx);
                }
            }
        });
    let weak_overlays = overlays.downgrade();
    let content = {
        let id_slot = id_slot.clone();
        move |mcx: &crosshook_widgets::overlay::ModalCx,
              focus: &mut crosshook_widgets::focus::FocusLayer,
              window: &mut Window,
              cx: &mut App| {
            let theme = Theme::global(cx).clone();
            let close_with = |confirmed: bool| {
                let answer = answer.clone();
                let overlays = weak_overlays.clone();
                let id_slot = id_slot.clone();
                move |_: &mut Window, cx: &mut App| {
                    *answer.borrow_mut() = Some(confirmed);
                    if let (Some(overlays), Some(id)) = (overlays.upgrade(), *id_slot.borrow()) {
                        overlays.close(id, cx);
                    }
                }
            };
            let cancel = dialogs::button(
                mcx,
                focus,
                CANCEL,
                "Cancel",
                ButtonVariant::Secondary,
                true,
                close_with(false),
                window,
                cx,
            );
            let confirm = dialogs::button(
                mcx,
                focus,
                CONFIRM,
                &spec.confirm_label,
                if spec.destructive {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                },
                true,
                close_with(true),
                window,
                cx,
            );
            let chip = styles::tone(&theme, spec.tone)
                .apply(styles::text(&theme, TextRole::Caption).apply(div()))
                .border(theme.scaled(1.0))
                .rounded(theme.length(LengthToken::RadiusMd))
                .px(theme.spacing(8.0))
                .py(theme.spacing(2.0))
                .child(one_line(&spec.status, 60));
            let eyebrow = div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    styles::text(&theme, TextRole::Eyebrow)
                        .apply(div())
                        .child("Profile review"),
                )
                .child(chip)
                .into_any_element();
            let rows = div()
                .flex()
                .flex_col()
                .gap(theme.spacing(6.0))
                .children(spec.rows.iter().map(|(label, value)| {
                    div()
                        .flex()
                        .gap(theme.spacing(12.0))
                        .child(
                            styles::text(&theme, TextRole::Caption)
                                .apply(div())
                                .min_w(theme.spacing(120.0))
                                .child(label.clone()),
                        )
                        .child(div().overflow_hidden().child(shown_value(value)))
                }))
                .into_any_element();
            dialogs::frame(
                &theme,
                &spec.title,
                vec![
                    eyebrow,
                    rows,
                    dialogs::paragraph(&theme, spec.description.clone()),
                ],
                vec![cancel, confirm],
            )
        }
    };
    let id = overlays.open_modal(modal, content, cx)?;
    *id_slot.borrow_mut() = Some(id);
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_values_read_not_set() {
        assert_eq!(shown_value("  "), NOT_SET);
        assert_eq!(shown_value("/games/a.exe"), "/games/a.exe");
    }
}
