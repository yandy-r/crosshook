//! Shared control builders for Settings sections: labelled text,
//! select and checkbox rows over the widgets form primitives. Each
//! builder reads the current draft value and turns the primitive's
//! change into a `PageIntent::Edit` dispatch.

use crosshook_view_model::settings::live_lists::ChoiceList;
use crosshook_view_model::settings::{PageIntent, SettingsEdit};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, Select, SelectOption, TextInput};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Context, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, Styled as _, Window,
};

use super::SettingsScreen;

impl SettingsScreen {
    /// Sends one edit through the view-model.
    pub(super) fn edit(&mut self, edit: SettingsEdit, cx: &mut Context<Self>) {
        self.dispatch(PageIntent::Edit(edit), cx);
    }

    /// A labelled text row. `value` is the draft text; changes dispatch
    /// `make_edit` with the typed text (the model debounces the save).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_row(
        &mut self,
        id: &'static str,
        label: &'static str,
        value: String,
        placeholder: &'static str,
        help: &'static str,
        error: Option<&'static str>,
        make_edit: fn(String) -> SettingsEdit,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.texts[id].clone();
        let view = cx.weak_entity();
        let input = TextInput::new(id, &state, value)
            .label(label)
            .placeholder(placeholder)
            .invalid(error.is_some())
            .on_change(move |text: String, _, cx| {
                view.update(cx, |view, cx| view.edit(make_edit(text), cx))
                    .ok();
            })
            .build(focus, window, cx);
        let mut frame = Field::new(id, label).status(FieldStatus {
            error: error.map(SharedString::from),
            dirty: false,
        });
        if !help.is_empty() {
            frame = frame.help(help);
        }
        frame.child(input).into_any_element()
    }

    /// A labelled select row over `options`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_row<V: Clone + PartialEq + 'static>(
        &mut self,
        id: &'static str,
        label: &'static str,
        options: Vec<SelectOption<V>>,
        selected: Option<&V>,
        help: &'static str,
        make_edit: fn(V) -> SettingsEdit,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.selects[id].clone();
        let view = cx.weak_entity();
        let select = Select::new(id, &state, options, selected)
            .label(label)
            .on_change(move |value: &V, _, cx| {
                let value = value.clone();
                view.update(cx, |view, cx| view.edit(make_edit(value), cx))
                    .ok();
            })
            .build(focus, window, cx);
        let mut frame = Field::new(id, label);
        if !help.is_empty() {
            frame = frame.help(help);
        }
        frame.child(select).into_any_element()
    }

    /// A select over a live [`ChoiceList`] (Proton Manager defaults):
    /// string values, per-option and whole-select disabling, and the
    /// list's "currently unavailable" note under the control.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn live_select_row(
        &mut self,
        id: &'static str,
        label: &'static str,
        list: ChoiceList,
        saved: &str,
        help: &'static str,
        make_edit: fn(String) -> SettingsEdit,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A saved value missing from a loaded list shows the Auto entry,
        // as Classic's HTML select falls back to its first option.
        let selected = list
            .selected(saved.trim())
            .or((!list.options.is_empty()).then_some(0));
        let options: Vec<SelectOption<String>> = list
            .options
            .iter()
            .map(|c| SelectOption::new(c.value.clone(), c.label.clone()).disabled(c.disabled))
            .collect();
        let selected = selected.map(|i| options[i].value.clone());
        let state = self.selects[id].clone();
        let view = cx.weak_entity();
        let select = Select::new(id, &state, options, selected.as_ref())
            .label(label)
            .disabled(list.disabled)
            .on_change(move |value: &String, _, cx| {
                let value = value.clone();
                view.update(cx, |view, cx| view.edit(make_edit(value), cx))
                    .ok();
            })
            .build(focus, window, cx);
        let mut frame = Field::new(id, label);
        if !help.is_empty() {
            frame = frame.help(help);
        }
        let mut frame = frame.child(select);
        if let Some(note) = list.note {
            let theme = Theme::global(cx);
            frame = frame.child(crosshook_widgets::parts::text_line(
                theme,
                TextRole::Caption,
                note,
            ));
        }
        frame.into_any_element()
    }

    /// A checkbox row with the label and help under the box (Classic's
    /// `crosshook-settings-checkbox-row`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn checkbox_row(
        &mut self,
        id: &'static str,
        label: &'static str,
        help: &'static str,
        checked: bool,
        make_edit: fn(bool) -> SettingsEdit,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mark = if checked { "☑" } else { "☐" };
        let face = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(
                div()
                    .text_color(theme.color(ColorToken::AccentStrong))
                    .child(mark),
            )
            .child(label);
        let view = cx.weak_entity();
        let control = Focusable::new(
            FocusId::from(id),
            Zone::Content,
            A11y::new(Role::Checkbox, label)
                .checked(checked)
                .description(help.to_owned()),
            face,
        )
        .on_activate(move |_, cx| {
            // `checked` is this frame's model value; activation rebuilds
            // before the next click, so toggling it is current.
            view.update(cx, |view, cx| view.edit(make_edit(!checked), cx))
                .ok();
        })
        .build(focus, window, cx);
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(control)
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .child(help),
            )
            .into_any_element()
    }

    /// A secondary button that dispatches `intent` when activated.
    pub(super) fn action_button(
        &mut self,
        id: String,
        label: &'static str,
        enabled: bool,
        intent: PageIntent,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.command_button(
            id,
            label,
            enabled,
            move |view, cx| {
                view.dispatch(intent.clone(), cx);
            },
            focus,
            window,
            cx,
        )
    }

    pub(super) fn command_button(
        &mut self,
        id: impl Into<FocusId>,
        label: &'static str,
        enabled: bool,
        activate: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::global(cx).clone();
        let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().id("button-face"), enabled)
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |face| face.opacity(0.5))
            .child(label);
        let view = cx.weak_entity();
        Focusable::new(
            id.into(),
            Zone::Content,
            A11y::new(Role::Button, label),
            face,
        )
        .disabled(!enabled)
        .on_activate(move |_, cx| {
            view.update(cx, |view, cx| activate(view, cx)).ok();
        })
        .build(focus, window, cx)
    }

    /// A button of `variant` that runs `on` against the screen when
    /// activated (the M3-09 sections, whose intents are not page intents).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn screen_button(
        &mut self,
        id: String,
        label: String,
        variant: ButtonVariant,
        enabled: bool,
        on: impl Fn(&mut SettingsScreen, &mut Context<SettingsScreen>) + 'static,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.screen_button_named(
            id,
            label.clone(),
            label,
            variant,
            enabled,
            on,
            focus,
            window,
            cx,
        )
    }

    /// Keeps a short visible label while giving a repeated action an accessible name in context.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn screen_button_named(
        &mut self,
        id: String,
        label: String,
        accessible_name: String,
        variant: ButtonVariant,
        enabled: bool,
        on: impl Fn(&mut SettingsScreen, &mut Context<SettingsScreen>) + 'static,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::global(cx).clone();
        let face = styles::button(&theme, variant, ButtonSize::Compact)
            .apply(div().id("button-face"), enabled)
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |face| face.opacity(0.5))
            .child(SharedString::from(label));
        let view = cx.weak_entity();
        Focusable::new(
            FocusId::from(id),
            Zone::Content,
            A11y::new(Role::Button, accessible_name),
            face,
        )
        .disabled(!enabled)
        // These buttons disable themselves when pressed (Scan, Remove,
        // Export): keep controller focus on them instead of jumping away.
        .keep_focus_while_disabled()
        .on_activate(move |_, cx| {
            view.update(cx, |view, cx| on(view, cx)).ok();
        })
        .build(focus, window, cx)
    }

    /// A read-only label/value row.
    pub(super) fn readonly_row(theme: &Theme, label: &'static str, value: String) -> AnyElement {
        div()
            .flex()
            .gap(theme.spacing(12.0))
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .min_w(theme.spacing(160.0))
                    .child(label),
            )
            .child(crosshook_widgets::parts::text_line(
                theme,
                TextRole::Body,
                &value,
            ))
            .into_any_element()
    }

    /// Section card frame: title, save chip and the section's rows.
    pub(super) fn section_card(
        &mut self,
        theme: &Theme,
        title: &'static str,
        section: crosshook_view_model::settings::SettingsSection,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
        rows: Vec<AnyElement>,
    ) -> AnyElement {
        let mut card = styles::surface(theme, styles::SurfaceKind::Card)
            .apply(div())
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(16.0))
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(title),
            );
        if let Some(chip) = super::layout::save_chip(self, theme, section, focus, window, cx) {
            card = card.child(chip);
        }
        for row in rows {
            card = card.child(row);
        }
        card.into_any_element()
    }
}
