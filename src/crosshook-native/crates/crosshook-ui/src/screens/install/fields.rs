//! Run EXE/MSI form controls: typed paths, portal Browse buttons and the
//! detected-Proton select. Values stay in the pure view-model.

use crosshook_view_model::install::{RunField, RunIntent};
use crosshook_view_model::profile::editor::ProtonInstalls;
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, Select, SelectOption, TextInput};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Styled as _, Window,
};

use super::{InstallScreen, FOCUS_PREFIX};

fn field_id(field: RunField) -> String {
    format!("{FOCUS_PREFIX}{}", field.id())
}

fn button(
    screen: &Entity<InstallScreen>,
    id: String,
    label: impl Into<gpui::SharedString>,
    enabled: bool,
    intent: RunIntent,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let label = label.into();
    let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.clone());
    let weak = screen.downgrade();
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label.to_string()),
        face,
    )
    .disabled(!enabled)
    .on_activate(move |_, cx| {
        weak.update(cx, |screen, cx| screen.send(intent.clone(), cx))
            .ok();
    })
    .build(focus, window, cx)
}

pub(super) fn path_field(
    screen: &Entity<InstallScreen>,
    field: RunField,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let id = field_id(field);
    let (state, value, error, editable) = screen.read(cx).read_field(field);
    let weak = screen.downgrade();
    let input = TextInput::new(id.clone(), &state, value)
        .label(field.label())
        .placeholder(field.placeholder())
        .disabled(!editable)
        .invalid(error.is_some())
        .on_change(move |value, _, cx| {
            weak.update(cx, |screen, cx| {
                screen.send(RunIntent::SetField { field, value }, cx);
            })
            .ok();
        })
        .on_submit({
            let weak = screen.downgrade();
            move |_, cx| {
                weak.update(cx, |screen, cx| screen.send(RunIntent::RunPressed, cx))
                    .ok();
            }
        })
        .build(focus, window, cx);
    let browse = button(
        screen,
        format!("{id}.browse"),
        format!("Browse for {}", field.label()),
        editable && field.picker().is_some(),
        RunIntent::Browse(field),
        focus,
        window,
        cx,
    );
    let row = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(div().flex_1().child(input))
        .child(browse);
    Field::new(id, field.label())
        .help(field.help())
        .status(FieldStatus {
            error: error.map(Into::into),
            dirty: false,
        })
        .child(row)
        .into_any_element()
}

pub(super) fn proton_field(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (installs, labels, selected, loading, discovery_error, editable) = {
        let screen = screen.read(cx);
        let (installs, labels, selected) = screen.model.proton_options();
        (
            installs.to_vec(),
            labels.to_vec(),
            selected.map(|index| installs[index].path.clone()),
            matches!(screen.model.proton_installs(), ProtonInstalls::Loading(..)),
            screen.model.proton_error().map(str::to_owned),
            screen.model.form_editable(),
        )
    };
    let options: Vec<SelectOption<String>> = installs
        .iter()
        .zip(labels)
        .map(|(install, label)| SelectOption::new(install.path.clone(), label.clone()))
        .collect();
    let weak = screen.downgrade();
    let select = Select::new(
        format!("{}.installs", field_id(RunField::ProtonPath)),
        &screen.read(cx).proton_select,
        options,
        selected.as_ref(),
    )
    .label("Detected Proton install")
    .placeholder(if loading {
        "Detecting Proton installs…"
    } else {
        "Detected Proton install"
    })
    .disabled(!editable)
    .on_change(move |path: &String, _, cx| {
        weak.update(cx, |screen, cx| {
            screen.send(
                RunIntent::SetField {
                    field: RunField::ProtonPath,
                    value: path.clone(),
                },
                cx,
            );
        })
        .ok();
    })
    .build(focus, window, cx);
    let reload = button(
        screen,
        format!("{}.reload", field_id(RunField::ProtonPath)),
        "Detect again",
        editable && !loading,
        RunIntent::ReloadProtonInstalls,
        focus,
        window,
        cx,
    );
    let row = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(div().flex_1().child(select))
        .child(reload);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(row)
        .children(discovery_error.map(|message| {
            Region::Alert.named(
                styles::text(&theme, TextRole::Body)
                    .apply(div().id("install.proton-error"))
                    .text_color(theme.color(ColorToken::Danger))
                    .child(message.clone()),
                message,
                cx,
            )
        }))
        .into_any_element()
}

impl InstallScreen {
    fn read_field(
        &self,
        field: RunField,
    ) -> (
        Entity<crosshook_widgets::form::TextInputState>,
        String,
        Option<String>,
        bool,
    ) {
        (
            self.texts[&field].clone(),
            self.model.field_text(field).to_owned(),
            self.model.field_error(field).map(str::to_owned),
            self.model.form_editable(),
        )
    }
}
