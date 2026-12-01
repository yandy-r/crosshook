//! [`AutosaveChip`]: the "Saving… / Saved / Not saved" chip next to an autosaved section.

use crosshook_view_model::{Form, FormModel, SubmitState};
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::theme::styles::{self, TextRole, Tone};
use crate::theme::LengthToken;

/// What an autosaved section is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AutosaveStatus {
    /// Nothing to report; the chip draws nothing.
    #[default]
    Idle,
    Saving,
    Saved,
    /// The last save failed; the message is the form error (already sanitized), if any.
    Error(Option<SharedString>),
}

impl AutosaveStatus {
    /// The status of `form`'s submit cycle: `Submitting` is saving, `Succeeded` saved (unless
    /// edits made during the save left the form dirty, which is idle), `Failed` an error with the
    /// form-level message.
    pub fn of<T: FormModel>(form: &Form<T>) -> Self {
        match form.submit_state() {
            SubmitState::Idle => Self::Idle,
            SubmitState::Submitting(_) => Self::Saving,
            SubmitState::Succeeded if !form.is_form_dirty() => Self::Saved,
            SubmitState::Succeeded => Self::Idle,
            SubmitState::Failed => Self::Error(
                form.form_error()
                    .map(|error| SharedString::from(error.message.clone())),
            ),
        }
    }

    /// The chip's text and tone, or `None` when it draws nothing.
    pub fn label(&self) -> Option<(SharedString, Tone)> {
        match self {
            Self::Idle => None,
            Self::Saving => Some(("Saving…".into(), Tone::Info)),
            Self::Saved => Some(("Saved".into(), Tone::Success)),
            Self::Error(_) => Some(("Not saved".into(), Tone::Danger)),
        }
    }
}

/// A status chip for an [`AutosaveStatus`]. It is a live status region for screen readers (it is
/// not focusable). The error message, when there is one, becomes its accessible description.
#[derive(IntoElement)]
pub struct AutosaveChip {
    id: SharedString,
    status: AutosaveStatus,
}

impl AutosaveChip {
    /// A chip with debug selector `autosave:<id>`.
    pub fn new(id: impl Into<SharedString>, status: AutosaveStatus) -> Self {
        Self {
            id: id.into(),
            status,
        }
    }
}

impl RenderOnce for AutosaveChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = super::theme(cx);
        let Some((label, tone)) = self.status.label() else {
            return div().into_any_element();
        };
        let id = self.id;
        let mut chip = styles::tone(&theme, tone)
            .apply(styles::text(&theme, TextRole::Caption).apply(div()))
            .id(gpui::ElementId::Name(format!("autosave:{id}").into()))
            .role(gpui::Role::Status)
            .aria_label(label.clone())
            .debug_selector(|| format!("autosave:{id}"))
            .border(theme.scaled(1.0))
            .rounded(theme.length(LengthToken::RadiusMd))
            .px(theme.spacing(8.0))
            .py(theme.spacing(2.0));
        if let AutosaveStatus::Error(Some(message)) = &self.status {
            chip = chip.aria_description(message.clone());
        }
        chip.child(label).into_any_element()
    }
}
