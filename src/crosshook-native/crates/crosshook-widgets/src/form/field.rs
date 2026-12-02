//! [`Field`]: a label, required marker, help text and error around one control.

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window,
};

use super::status::FieldStatus;
use crate::theme::styles::{self, TextRole};
use crate::theme::ColorToken;

/// Wraps a control with its label (and a `*` when required), help text and error.
///
/// The error comes from [`FieldStatus`] and replaces the help text while it shows, so the
/// layout below the control keeps one line; a [`Field::hint`] is a second line that stays. The
/// label, help, hint and error carry debug selectors `field-label:<id>`, `field-help:<id>`,
/// `field-hint:<id>`, `field-error:<id>` and `field-required:<id>` for tests.
#[derive(IntoElement)]
pub struct Field {
    id: SharedString,
    label: SharedString,
    required: bool,
    help: Option<SharedString>,
    hint: Option<SharedString>,
    status: FieldStatus,
    control: Option<AnyElement>,
}

impl Field {
    /// A field with a stable `id` (the control's focus id is a good choice) and a visible label.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            required: false,
            help: None,
            hint: None,
            status: FieldStatus::default(),
            control: None,
        }
    }

    /// Shows the required marker.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Help text under the control, hidden while an error shows.
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// A second line under the help text (or the error) for a remark that outlives both, such as
    /// what a lookup found for the value. It shows alongside the help and stays while an error
    /// shows.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The field's validation state, usually [`FieldStatus::of`].
    pub fn status(mut self, status: FieldStatus) -> Self {
        self.status = status;
        self
    }

    /// The control.
    pub fn child(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = super::theme(cx);
        let id = self.id;
        let label = styles::text(&theme, TextRole::Caption)
            .apply(div().flex().gap(theme.spacing(4.0)))
            .debug_selector(|| format!("field-label:{id}"))
            .child(self.label.clone())
            .when(self.required, |row| {
                row.child(
                    div()
                        .id(gpui::ElementId::Name(format!("field-required:{id}").into()))
                        .text_color(theme.color(ColorToken::Danger))
                        .aria_label("required")
                        .debug_selector(|| format!("field-required:{id}"))
                        .child("*"),
                )
            });
        // A line of secondary text under the control (the help, or the hint).
        let line = |text: SharedString, selector: String| {
            styles::text(&theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(ColorToken::TextSubtle))
                .debug_selector(move || selector.clone())
                .child(text)
                .into_any_element()
        };
        let help_or_error = match (self.status.error, self.help) {
            (Some(error), _) => {
                let element = styles::text(&theme, TextRole::Caption)
                    .apply(div())
                    .id(gpui::ElementId::Name(format!("field-error:{id}").into()))
                    .text_color(theme.color(ColorToken::Danger))
                    .role(gpui::Role::Alert)
                    .aria_label(error.clone())
                    .debug_selector(|| format!("field-error:{id}"));
                // Observable by UI tests (`find("field-error:<id>")`).
                #[cfg(feature = "test-support")]
                let element = gpui_base::TestSupportExt::test_support(element);
                Some(element.child(error).into_any_element())
            }
            (None, Some(help)) => Some(line(help, format!("field-help:{id}"))),
            (None, None) => None,
        };
        let hint = self.hint.map(|hint| line(hint, format!("field-hint:{id}")));
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(6.0))
            .child(label)
            .children(self.control)
            .children(help_or_error)
            .children(hint)
    }
}
