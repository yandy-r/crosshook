//! The editor's control builders: text and path inputs, selects, the
//! checkbox and buttons, each wrapped in a `Field` with Classic's label,
//! help and error.

use crosshook_view_model::profile::editor::ProfileField;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, Select, SelectOption, TextInput};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Window,
};

use super::{field_focus_id, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent;

/// A labelled select option list for [`ProfileEditorView::select_field`].
pub(super) type Options<V> = Vec<SelectOption<V>>;

impl ProfileEditorView {
    /// What `field` shows under its control.
    pub(super) fn status(&self, field: ProfileField) -> FieldStatus {
        FieldStatus {
            error: self.editor.field_error(field).map(SharedString::from),
            dirty: self.editor.form().is_dirty(field),
        }
    }

    /// `field`'s `Field` wrapper with its label, help and status.
    pub(super) fn field_frame(&self, field: ProfileField) -> Field {
        let mut frame = Field::new(field_focus_id(field).as_str().to_owned(), field.label())
            .status(self.status(field));
        if let Some(help) = field.help() {
            frame = frame.help(help);
        }
        frame
    }

    /// Replaces the Profile Name rows with the context's existing profile
    /// names. They arrive once with the editor context, so this is never a
    /// service call; `Suggestions::set` changes nothing while they are the
    /// same.
    pub(super) fn sync_suggestions(&self, cx: &mut gpui::App) {
        self.name_suggestions
            .set(self.editor.profile_name_suggestions().iter().cloned(), cx);
    }

    /// The bare text input of a text field.
    pub(super) fn text_input(
        &mut self,
        field: ProfileField,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = self
            .editor
            .draft()
            .text(field)
            .unwrap_or_default()
            .to_owned();
        let state = self.texts[&field].clone();
        let on_change = self.sender(cx, move |value: String| ProfileEditorIntent::SetText {
            field,
            value,
        });
        let view = cx.weak_entity();
        let mut input = TextInput::new(field_focus_id(field).as_str().to_owned(), &state, value)
            .label(field.label())
            .disabled(!self.editor.is_editable(field))
            .invalid(self.editor.field_error(field).is_some())
            .on_change(on_change)
            .on_blur(move |_, cx| {
                view.update(cx, |view, cx| {
                    view.send(ProfileEditorIntent::Blur(field), cx);
                })
                .ok();
            });
        // Classic's Profile Name `datalist`: the existing names. A saved
        // profile's name is read-only, and a disabled field offers none.
        if field == ProfileField::ProfileName {
            input = input.suggestions(&self.name_suggestions);
        }
        if let Some(placeholder) = field.placeholder() {
            input = input.placeholder(placeholder);
        }
        input.build(focus, window, cx)
    }

    /// A text field.
    pub(super) fn text_field(
        &mut self,
        field: ProfileField,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.text_input(field, focus, window, cx);
        self.field_frame(field).child(input).into_any_element()
    }

    /// The text input with a Browse button after it.
    pub(super) fn path_row(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.text_input(field, focus, window, cx);
        let browse = self.button(
            format!("{}.browse", field_focus_id(field).as_str()),
            "Browse",
            ButtonVariant::Secondary,
            self.editor.is_editable(field),
            ProfileEditorIntent::Browse(field),
            focus,
            window,
            cx,
        );
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(div().flex_1().child(input))
            .child(browse)
            .into_any_element()
    }

    /// A path field (text input and Browse).
    pub(super) fn path_field(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = self.path_row(field, theme, focus, window, cx);
        self.field_frame(field).child(row).into_any_element()
    }

    /// A select field over `options`; `on_change` maps the chosen value to an intent.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_field<V: Clone + PartialEq + 'static>(
        &mut self,
        field: ProfileField,
        options: Options<V>,
        selected: Option<&V>,
        on_change: impl Fn(V) -> ProfileEditorIntent + 'static,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.selects[&field].clone();
        let send = self.sender(cx, on_change);
        let select = Select::new(field_focus_id(field), &state, options, selected)
            .label(field.label())
            .disabled(!self.editor.is_editable(field))
            .invalid(self.editor.field_error(field).is_some())
            .on_change(move |value: &V, window, cx| send(value.clone(), window, cx))
            .build(focus, window, cx);
        self.field_frame(field).child(select).into_any_element()
    }

    /// A checkbox with `label` and `help` under it. `current` reads the shown state when the
    /// box is activated.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn checkbox(
        &mut self,
        field: ProfileField,
        checked: bool,
        disabled: bool,
        help: String,
        current: fn(&ProfileEditorView) -> bool,
        on_change: fn(bool) -> ProfileEditorIntent,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mark = if checked { "☑" } else { "☐" };
        let face = div()
            .flex()
            .items_center()
            .when(disabled, |face| face.opacity(0.5))
            .gap(theme.spacing(8.0))
            .child(
                div()
                    .text_color(theme.color(ColorToken::AccentStrong))
                    .child(mark),
            )
            .child(field.label());
        let view = cx.weak_entity();
        let control = Focusable::new(
            field_focus_id(field),
            Zone::Content,
            A11y::new(Role::Checkbox, field.label())
                .checked(checked)
                .description(help.clone()),
            face,
        )
        .disabled(disabled)
        // Toggle what the model holds now, not what this frame drew.
        .on_activate(move |_, cx| {
            view.update(cx, |view, cx| {
                let next = !current(view);
                view.send(on_change(next), cx);
            })
            .ok();
        })
        .build(focus, window, cx);
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(control)
            .child(
                styles::text(theme, styles::TextRole::Caption)
                    .apply(div())
                    .text_color(theme.color(ColorToken::TextSubtle))
                    .child(help),
            )
            .into_any_element()
    }

    /// A button sending `intent` when activated.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn button(
        &mut self,
        id: String,
        label: impl Into<SharedString>,
        variant: ButtonVariant,
        enabled: bool,
        intent: ProfileEditorIntent,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.button_described(id, label, None, variant, enabled, intent, focus, window, cx)
    }

    /// A button with an optional accessible description.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn button_described(
        &mut self,
        id: String,
        label: impl Into<SharedString>,
        description: Option<&str>,
        variant: ButtonVariant,
        enabled: bool,
        intent: ProfileEditorIntent,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = label.into();
        let theme = crosshook_widgets::theme::Theme::global(cx).clone();
        let face = styles::button(&theme, variant, ButtonSize::Compact)
            .apply(div().id("button-face"), enabled)
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |face| face.opacity(0.5))
            .child(label.clone());
        let view = cx.weak_entity();
        let mut a11y = A11y::new(Role::Button, label.to_string());
        if let Some(description) = description {
            a11y = a11y.description(description.to_owned());
        }
        Focusable::new(id, Zone::Content, a11y, face)
            .disabled(!enabled)
            .on_activate(move |_, cx| {
                let intent = intent.clone();
                view.update(cx, |view, cx| view.send(intent, cx)).ok();
            })
            .build(focus, window, cx)
    }

    /// A read-only label/value row.
    pub(super) fn readonly_row(
        theme: &Theme,
        id: &str,
        label: &'static str,
        value: String,
    ) -> AnyElement {
        div()
            .flex()
            .gap(theme.spacing(12.0))
            .child(
                styles::text(theme, styles::TextRole::Caption)
                    .apply(div())
                    .min_w(theme.spacing(140.0))
                    .child(label),
            )
            .child(
                styles::text(theme, styles::TextRole::Body)
                    .apply(div())
                    .debug_selector({
                        let id = format!("{ID_PREFIX}.{id}");
                        move || id
                    })
                    .child(value),
            )
            .into_any_element()
    }
}
