//! Small drawing helpers shared by the page's sections: buttons, chips, pills, banners and
//! section headings, in the theme's tokens.

use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Div, ElementId, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Toggled,
};

use crate::format::FormatLocale;

/// A text button.
pub(super) fn button(
    theme: &Theme,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    disabled: bool,
) -> Focusable {
    let id = id.into();
    let label = label.into();
    let face = styles::button(theme, variant, ButtonSize::Compact)
        .apply(div().id("button-face"), !disabled)
        .flex()
        .items_center()
        .justify_center()
        .min_h(theme.length(LengthToken::TouchTargetMin))
        .when(disabled, |el| el.opacity(0.5))
        .child(label.clone());
    Focusable::new(
        id.to_string(),
        Zone::Content,
        A11y::new(Role::Button, label),
        face,
    )
    .disabled(disabled)
}

/// A pressable chip (`aria-pressed`), accent-tinted while pressed.
pub(super) fn chip(
    theme: &Theme,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    pressed: bool,
    disabled: bool,
    content: Vec<AnyElement>,
) -> Focusable {
    let base = div()
        .flex()
        .items_center()
        .gap(theme.spacing(6.0))
        .min_h(theme.length(LengthToken::TouchTargetMin))
        .px(theme.spacing(12.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .text_size(styles::text(theme, TextRole::Body).size)
        .when(disabled, |el| el.opacity(0.5));
    let face = if pressed {
        base.bg(theme.color(ColorToken::AccentSoft))
            .border_color(theme.color(ColorToken::Accent))
            .text_color(theme.color(ColorToken::Text))
    } else {
        base.bg(theme.color(ColorToken::Surface1))
            .border_color(theme.color(ColorToken::BorderMuted))
            .text_color(theme.color(ColorToken::TextMuted))
    }
    .children(content);
    let id: SharedString = id.into();
    Focusable::new(
        id.to_string(),
        Zone::Content,
        A11y::new(Role::Button, name),
        face,
    )
    .disabled(disabled)
    .aria(move |el| {
        el.aria_toggled(if pressed {
            Toggled::True
        } else {
            Toggled::False
        })
    })
}

/// A small status pill.
pub(super) fn pill(theme: &Theme, tone: Tone, label: impl Into<SharedString>) -> Div {
    styles::tone(theme, tone)
        .apply(div())
        .flex_none()
        .px(theme.spacing(8.0))
        .rounded_full()
        .border(theme.scaled(1.0))
        .text_size(theme.scaled(11.0))
        .child(label.into())
}

/// A banner strip: tone-tinted text with optional trailing controls.
pub(super) fn banner(
    theme: &Theme,
    id: impl Into<ElementId>,
    tone: Tone,
    text: impl Into<SharedString>,
    actions: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let text = text.into();
    let kind = match tone {
        Tone::Danger => Region::Alert,
        _ => Region::Status,
    };
    let message = kind
        .named(div().id(id), text.clone(), cx)
        .flex_1()
        .min_w_0()
        .child(text);
    styles::tone(theme, tone)
        .apply(div())
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .child(message)
        .children(actions)
        .into_any_element()
}

/// A section: a heading row (title, count, trailing controls) above `body`.
pub(super) fn section(
    theme: &Theme,
    title: &str,
    count: Option<usize>,
    trailing: Vec<AnyElement>,
    body: AnyElement,
) -> AnyElement {
    let heading = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title.to_owned()),
        )
        .when_some(count, |el, count| {
            el.child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child(format!("({count})")),
            )
        })
        .child(div().flex_1())
        .children(trailing);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(heading)
        .child(body)
        .into_any_element()
}

/// A muted line, for empty and loading states.
pub(super) fn muted(theme: &Theme, text: impl Into<SharedString>) -> AnyElement {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .py(theme.spacing(8.0))
        .child(text.into())
        .into_any_element()
}

/// The release caption Classic's `VersionRow` shows: `Released <date> · <size>`.
pub(super) fn release_caption(
    locale: &FormatLocale,
    published_at: Option<&str>,
    asset_size: Option<u64>,
) -> Option<String> {
    let date = crate::format::format_release_date(published_at, locale);
    #[allow(clippy::cast_precision_loss)] // display only
    let size = crate::format::format_optional_bytes(asset_size.map(|bytes| bytes as f64));
    match (date, size) {
        (Some(date), Some(size)) => Some(format!("Released {date} · {size}")),
        (Some(date), None) => Some(format!("Released {date}")),
        (None, Some(size)) => Some(size),
        (None, None) => None,
    }
}
