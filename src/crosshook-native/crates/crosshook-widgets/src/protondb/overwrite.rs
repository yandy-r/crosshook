//! [`OverwriteDialog`]: the body of the modal that confirms conflicting environment variables
//! before "Apply Suggested Env Vars" overwrites any (Classic `ProtonDbOverwriteConfirmation.tsx`).
//!
//! It lists every conflicting key with the profile's current value and ProtonDB's suggested one,
//! a per-key "Keep current" / "Use suggestion" choice (Keep current is the default and reads
//! "Keeping current value" while chosen; Use suggestion reads "Using suggestion"), then Cancel and
//! "Apply selected changes". The owner opens it with
//! [`Overlays::open_modal`](crate::overlay::Overlays::open_modal) while
//! [`ProtonDbGuidance::pending_overwrite`](crosshook_view_model::launch::options::protondb::ProtonDbGuidance::pending_overwrite)
//! is set, builds this body in the modal's content closure from the current state, and starts the
//! modal on [`CANCEL`], so a stray Enter or Space never overwrites anything.
//!
//! Focus suffixes (inside the modal, see [`ModalCx::focus_id`]): [`CANCEL`], [`CONFIRM`] and
//! [`choice_suffix`]. Keys and values are untrusted and go through
//! [`one_line`](crate::text::one_line).

use std::rc::Rc;

use crosshook_view_model::launch::options::protondb::{
    EnvConflict, OverwriteResolution, PendingOverwrite, OVERWRITE_COPY, OVERWRITE_TITLE,
};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::LINE_MAX;
use crate::focus::{A11y, FocusLayer, Role};
use crate::overlay::ModalCx;
use crate::parts::{button_face, code_line, observed, text_line};
use crate::text::one_line;
use crate::theme::styles::{ButtonSize, ButtonVariant, TextRole};
use crate::theme::Theme;

/// Focus suffix of "Cancel".
pub const CANCEL: &str = "overwrite.cancel";
/// Focus suffix of "Apply selected changes".
pub const CONFIRM: &str = "overwrite.confirm";

/// Focus suffix of the choice `resolution` of conflict row `row`
/// (`overwrite.<row>.keep` / `overwrite.<row>.use`).
pub fn choice_suffix(row: usize, resolution: OverwriteResolution) -> String {
    let choice = match resolution {
        OverwriteResolution::KeepCurrent => "keep",
        OverwriteResolution::UseSuggestion => "use",
    };
    format!("overwrite.{row}.{choice}")
}

type OnResolve = Rc<dyn Fn(&str, OverwriteResolution, &mut Window, &mut App)>;
type OnPlain = Rc<dyn Fn(&mut Window, &mut App)>;

/// The confirmation dialog's body. See the module docs.
pub struct OverwriteDialog<'a> {
    pending: &'a PendingOverwrite,
    id: SharedString,
    confirm_enabled: bool,
    scroll: Option<&'a ScrollHandle>,
    on_resolve: Option<OnResolve>,
    on_confirm: Option<OnPlain>,
    on_cancel: Option<OnPlain>,
}

impl<'a> OverwriteDialog<'a> {
    /// The body for `pending`, its element ids starting with `id`.
    pub fn new(id: impl Into<SharedString>, pending: &'a PendingOverwrite) -> Self {
        Self {
            pending,
            id: id.into(),
            confirm_enabled: true,
            scroll: None,
            on_resolve: None,
            on_confirm: None,
            on_cancel: None,
        }
    }

    /// Whether "Apply selected changes" is active (false while the profile cannot be edited).
    pub fn confirm_enabled(mut self, enabled: bool) -> Self {
        self.confirm_enabled = enabled;
        self
    }

    /// The scroll handle of the conflict list. With it the list scrolls when a long one does not
    /// fit, and keyboard focus keeps its row in view; the owner keeps the handle across frames.
    pub fn scroll(mut self, handle: &'a ScrollHandle) -> Self {
        self.scroll = Some(handle);
        self
    }

    /// A conflict's choice: called with the key and the new choice.
    pub fn on_resolve(
        mut self,
        f: impl Fn(&str, OverwriteResolution, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_resolve = Some(Rc::new(f));
        self
    }

    /// "Apply selected changes".
    pub fn on_confirm(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(f));
        self
    }

    /// "Cancel". Escape and the gamepad's B close the modal through the owner's `on_dismiss`, not
    /// through this callback.
    pub fn on_cancel(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }

    /// One conflict: its key, both values and the Keep current / Use suggestion choice.
    #[allow(clippy::too_many_arguments)] // Every argument is a distinct input; a builder would only rename them.
    fn conflict_row(
        &self,
        row: usize,
        conflict: &EnvConflict,
        theme: &Theme,
        mcx: &ModalCx,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let chosen = self
            .pending
            .resolutions
            .get(&conflict.key)
            .copied()
            .unwrap_or_default();
        let choices = [
            (
                OverwriteResolution::KeepCurrent,
                "Keeping current value",
                "Keep current",
                ButtonVariant::Secondary,
            ),
            (
                OverwriteResolution::UseSuggestion,
                "Using suggestion",
                "Use suggestion",
                ButtonVariant::Primary,
            ),
        ];
        let buttons: Vec<AnyElement> = choices
            .into_iter()
            .map(|(resolution, on, off, variant)| {
                let on_resolve = self.on_resolve.clone();
                let key = conflict.key.clone();
                dialog_button(
                    mcx,
                    focus,
                    &choice_suffix(row, resolution),
                    if chosen == resolution { on } else { off },
                    variant,
                    ButtonSize::Compact,
                    on_resolve.is_some(),
                    move |window, cx| {
                        if let Some(on_resolve) = &on_resolve {
                            on_resolve(&key, resolution, window, cx);
                        }
                    },
                    theme,
                    window,
                    cx,
                )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(2.0))
            .child(code_line(
                theme,
                format!("{}.row.{row}.key", self.id),
                &conflict.key,
            ))
            .child(text_line(
                theme,
                TextRole::Muted,
                &format!("Current: {}", one_line(&conflict.current, LINE_MAX)),
            ))
            .child(text_line(
                theme,
                TextRole::Muted,
                &format!("Suggested: {}", one_line(&conflict.suggested, LINE_MAX)),
            ))
            .child(div().flex().gap(theme.spacing(8.0)).children(buttons))
            .into_any_element()
    }

    /// Builds the body and registers its controls with `focus` on the modal's layer.
    pub fn build(
        self,
        mcx: &ModalCx,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = crate::form::theme(cx);
        let rows: Vec<AnyElement> = self
            .pending
            .conflicts
            .iter()
            .enumerate()
            .map(|(row, conflict)| self.conflict_row(row, conflict, &theme, mcx, focus, window, cx))
            .collect();
        let list = div()
            .id(SharedString::from(format!("{}.rows", self.id)))
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .max_h(theme.scaled(420.0))
            .overflow_y_scroll();
        let list = match self.scroll {
            Some(handle) => {
                let prefix = mcx.focus_id("").as_str().to_owned();
                focus.track_scroll_on_layer(handle, mcx.layer, move |id| {
                    id.as_str().starts_with(&prefix)
                });
                list.track_scroll(handle)
            }
            None => list,
        };
        let cancel = {
            let on_cancel = self.on_cancel.clone();
            dialog_button(
                mcx,
                focus,
                CANCEL,
                "Cancel",
                ButtonVariant::Secondary,
                ButtonSize::Regular,
                true,
                move |window, cx| {
                    if let Some(on_cancel) = &on_cancel {
                        on_cancel(window, cx);
                    }
                },
                &theme,
                window,
                cx,
            )
        };
        let confirm = {
            let on_confirm = self.on_confirm.clone();
            dialog_button(
                mcx,
                focus,
                CONFIRM,
                "Apply selected changes",
                ButtonVariant::Primary,
                ButtonSize::Regular,
                self.confirm_enabled && on_confirm.is_some(),
                move |window, cx| {
                    if let Some(on_confirm) = &on_confirm {
                        on_confirm(window, cx);
                    }
                },
                &theme,
                window,
                cx,
            )
        };
        observed(
            div()
                .id(self.id.clone())
                .role(gpui::Role::Group)
                .aria_label(OVERWRITE_TITLE)
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(text_line(&theme, TextRole::Heading, OVERWRITE_TITLE))
                .child(text_line(&theme, TextRole::Muted, OVERWRITE_COPY))
                .child(list.children(rows))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap(theme.spacing(8.0))
                        .child(cancel)
                        .child(confirm),
                ),
        )
    }
}

/// A button inside the modal: focus id `overlay.<id>.<suffix>`, dimmed and inert while disabled.
#[allow(clippy::too_many_arguments)] // Every argument is a distinct input; a builder would only rename them.
fn dialog_button(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    suffix: &str,
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = button_face(theme, variant, size, enabled, label);
    mcx.focusable(suffix, A11y::new(Role::Button, label.to_owned()), face)
        .disabled(!enabled)
        .on_activate(on_activate)
        .build(focus, window, cx)
}
