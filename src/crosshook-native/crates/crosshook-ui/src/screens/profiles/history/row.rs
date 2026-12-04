//! Accessibility semantics shared by the history panel's virtual rows.

use crosshook_widgets::r#virtual::ItemContext;
use gpui::{
    div, prelude::FluentBuilder as _, Div, ElementId, InteractiveElement as _, Stateful,
    StatefulInteractiveElement as _,
};

pub(super) fn list_item(
    id: ElementId,
    item: ItemContext,
    count: usize,
    label: String,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(gpui::Role::ListItem)
        .aria_label(label)
        .aria_position_in_set(item.index + 1)
        .aria_size_of_set(count)
        .when(
            item.focused,
            gpui::StatefulInteractiveElement::aria_active_descendant,
        )
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn record(
    list: &'static str,
    item: ItemContext,
    element: &Stateful<Div>,
    cx: &gpui::App,
) {
    use crosshook_widgets::a11y::snapshot;
    if cx.try_global::<snapshot::Recorder>().is_some() {
        snapshot::record_element(
            format!("{list}.row.{}", item.index),
            Some(list.to_owned()),
            element,
            item.focused,
            cx,
        );
    }
}
