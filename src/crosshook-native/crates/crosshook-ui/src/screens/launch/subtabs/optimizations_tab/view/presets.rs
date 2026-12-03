//! The preset select, its help and "Save current toggles as preset" of the
//! Optimizations body.

use crosshook_view_model::launch::options::command_args::is_method_supported;
use crosshook_view_model::launch::options::optimizations::presets::{
    MANUAL_BUTTON, MANUAL_LABEL, MANUAL_PLACEHOLDER, PRESET_HELP, PRESET_PLACEHOLDER,
    PRESET_SELECT_LABEL,
};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::form::{Select, SelectOption, TextInput};
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, App, Entity, IntoElement, ParentElement as _, Styled as _, Window};

use super::{Frame, OptimizationsTab, PREFIX};
use crate::screens::launch::subtabs::section::{button, text_line};

/// The preset select, its help, and "Save current toggles as preset".
pub(super) fn presets(
    tab: &Entity<OptimizationsTab>,
    frame: &Frame,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let weak = tab.downgrade();
    let enabled = !frame.busy && is_method_supported(frame.method);
    let mut block = div().flex().flex_col().gap(theme.spacing(8.0));
    if !frame.menu.is_empty() {
        let options: Vec<SelectOption<String>> = frame
            .menu
            .groups
            .iter()
            .flat_map(|group| {
                group.options.iter().map(move |option| {
                    let label = match option.badge {
                        Some(badge) => format!("{} · {badge}", option.label),
                        None => format!("{} · {}", option.label, group.label),
                    };
                    SelectOption::new(option.value.clone(), label)
                })
            })
            .collect();
        let state = tab.update(cx, OptimizationsTab::preset_select);
        let choose = weak.clone();
        let select = Select::new(
            format!("{PREFIX}.preset"),
            &state,
            options,
            frame.menu.value.as_ref(),
        )
        .label(PRESET_SELECT_LABEL)
        .placeholder(PRESET_PLACEHOLDER)
        .disabled(!enabled)
        .on_change(move |value: &String, _, cx| {
            choose
                .update(cx, |tab, cx| tab.choose_preset(value, cx))
                .ok();
        })
        .build(focus, window, cx);
        block = block
            .child(text_line(theme, TextRole::Eyebrow, PRESET_SELECT_LABEL))
            .child(select)
            .child(text_line(theme, TextRole::Muted, PRESET_HELP));
    }
    let input = tab.update(cx, |tab, cx| tab.manual_input(window, cx));
    let typed = weak.clone();
    let field = TextInput::new(
        format!("{PREFIX}.manual"),
        &input,
        frame.manual_name.clone(),
    )
    .label(MANUAL_LABEL)
    .placeholder(MANUAL_PLACEHOLDER)
    .disabled(!enabled)
    .on_change(move |value: String, _: &mut Window, cx: &mut App| {
        typed
            .update(cx, |tab, cx| tab.set_manual_name(value, cx))
            .ok();
    })
    .build(focus, window, cx);
    let save = weak.clone();
    let name = frame.manual_name.clone();
    let save_button = button(
        theme,
        FocusId::new(format!("{PREFIX}.manual_save")),
        MANUAL_BUTTON,
        ButtonVariant::Secondary,
        enabled,
        move |_, cx| {
            save.update(cx, |tab, cx| tab.save_manual_preset(&name, cx))
                .ok();
        },
        focus,
        window,
        cx,
    );
    block
        .child(text_line(theme, TextRole::Eyebrow, MANUAL_LABEL))
        .child(
            div()
                .flex()
                .items_end()
                .gap(theme.spacing(8.0))
                .child(div().flex_1().child(field))
                .child(save_button),
        )
        .into_any_element()
}
