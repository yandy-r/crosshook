//! Read-only launcher facts and file previews, with authored AccessKit text.

use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _,
};

pub(super) fn fact_row(theme: &Theme, label: &str, value: &str, cx: &App) -> AnyElement {
    let value = one_line(value, 240);
    let row = div()
        .flex()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .min_w(theme.spacing(160.0))
                .child(label.to_owned()),
        )
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(SharedString::from(value.clone())),
        );
    label_text(
        row,
        format!("launcher.fact.{label}"),
        None,
        format!("{label}: {value}").into(),
        cx,
    )
}

/// A titled, scrollable block. Each non-blank line is available individually for review.
pub(super) fn file_block(
    theme: &Theme,
    title: &'static str,
    id: &'static str,
    text: &str,
    cx: &App,
) -> AnyElement {
    let lines = text.lines().enumerate().map(|(index, line)| {
        let text = SharedString::from(line.to_owned());
        let row = styles::text(theme, TextRole::Mono)
            .apply(div())
            .min_h(theme.spacing(16.0))
            .child(text.clone());
        if line.trim().is_empty() {
            row.into_any_element()
        } else {
            label_text(row, format!("{id}.{index}"), Some(id), text, cx)
        }
    });
    let block = styles::surface(theme, styles::SurfaceKind::Inset)
        .apply(div())
        .id(id)
        .role(Role::Group)
        .aria_label(title)
        .max_h(theme.spacing(160.0))
        .overflow_y_scroll()
        .p(theme.spacing(8.0))
        .children(lines);
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(id.to_owned(), None, &block, false, cx);

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(title),
        )
        .child(block)
        .into_any_element()
}

/// gpui does not expose plain text. AccessKit maps a Label's value to its readable text.
fn label_text(
    row: Div,
    id: String,
    parent: Option<&str>,
    text: SharedString,
    cx: &App,
) -> AnyElement {
    let row = row
        .id(SharedString::from(id.clone()))
        .role(Role::Label)
        .aria_value(text);
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        id,
        parent.map(str::to_owned),
        &row,
        false,
        cx,
    );
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = (parent, cx);
    row.into_any_element()
}
