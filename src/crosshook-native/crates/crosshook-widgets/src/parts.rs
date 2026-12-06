//! Small drawing parts the cards and sections of the native screens share: a text line, status and
//! alert lines, pills, banners, a compact button and a code line.
//!
//! Every part carries what a headless test or a screen reader needs: a `Status`, `Alert` or `Note`
//! node named by its text, and a debug selector made of the text (`pill:<text>`, `banner:<text>`,
//! `status:<text>`, `alert:<text>`, `code:<text>`, or the bare text for [`text_line`]), which only
//! test builds read. They take plain strings: text from outside the app (ProtonDB, community taps)
//! goes through [`crate::text::one_line`] before it gets here, except for [`code_line`], which
//! bounds and sanitizes its own text.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::a11y::Region;
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::text::one_line;
use crate::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crate::theme::{ColorToken, Theme};

/// Longest untrusted line [`code_line`] draws.
pub const CODE_LINE_MAX: usize = 240;

/// Makes an identified element observable by headless tests, so its role and accessible name can
/// be queried. Without the `test-support` feature it is drawn as is.
pub fn observed(element: gpui::Stateful<gpui::Div>) -> AnyElement {
    #[cfg(feature = "test-support")]
    let element = gpui_base::TestSupportExt::test_support(element);
    element.into_any_element()
}

/// A text whose debug selector is the text itself, so a headless test can assert that this exact
/// text was painted (the selector is only read in test builds).
pub fn text_line(theme: &Theme, role: TextRole, text: &str) -> gpui::Div {
    let selector = text.to_owned();
    styles::text(theme, role)
        .apply(div())
        .debug_selector(move || selector.clone())
        .child(text.to_owned())
}

/// A `Status` line (`role="status"` in Classic): announced politely, named by its text.
pub fn status_line(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    text: &str,
    cx: &App,
) -> AnyElement {
    let line = Region::Status
        .named(div().id(id), text.to_owned(), cx)
        .debug_selector(|| format!("status:{text}"))
        .child(text_line(theme, TextRole::Muted, text));
    observed(line)
}

/// A `role="alert"` message, drawn in the danger colour.
pub fn alert_line(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    text: &str,
    cx: &App,
) -> AnyElement {
    let line = Region::Alert
        .named(div().id(id), text.to_owned(), cx)
        .debug_selector(|| format!("alert:{text}"))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(theme.color(ColorToken::Danger))
                .child(text.to_owned()),
        );
    observed(line)
}

/// A `<code>` line of untrusted text (bounded to [`CODE_LINE_MAX`]), its debug selector
/// `code:<text>`.
pub fn code_line(theme: &Theme, id: impl Into<gpui::ElementId>, text: &str) -> AnyElement {
    let text = one_line(text, CODE_LINE_MAX);
    let selector = format!("code:{text}");
    observed(
        styles::text(theme, TextRole::Mono)
            .apply(div())
            .id(id)
            .role(gpui::Role::Code)
            .aria_label(text.clone())
            .debug_selector(move || selector.clone())
            .child(text),
    )
}

/// A compact button registered with the focus layer in [`Zone::Content`], dimmed and inert while
/// `enabled` is false; its accessible name is its text.
#[allow(clippy::too_many_arguments)] // Every argument is a distinct input; a builder would only rename them.
pub fn button(
    theme: &Theme,
    id: FocusId,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    labelled_button(
        theme,
        id,
        label,
        label,
        variant,
        enabled,
        on_activate,
        focus,
        window,
        cx,
    )
}

/// [`button`] whose accessible name differs from its text (Classic's `aria-label`).
#[allow(clippy::too_many_arguments)] // Every argument is a distinct input; a builder would only rename them.
pub fn labelled_button(
    theme: &Theme,
    id: FocusId,
    text: &str,
    name: &str,
    variant: ButtonVariant,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = button_face(theme, variant, ButtonSize::Compact, enabled, text);
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, name.to_owned()),
        face,
    )
    .disabled(!enabled)
    .on_activate(on_activate)
    .build(focus, window, cx)
}

/// The face of a button: the styled, centred `label`, dimmed while not `enabled`. The focus
/// wrapper around it (a content-zone control here, a modal's control in dialogs) is the caller's.
pub fn button_face(
    theme: &Theme,
    variant: ButtonVariant,
    size: ButtonSize,
    enabled: bool,
    label: &str,
) -> gpui::Stateful<gpui::Div> {
    styles::button(theme, variant, size)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.to_owned())
}

/// A pill (Classic's status and option pills): `label` on `tone`, a `Status` node named by its
/// text.
pub fn pill(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    label: &str,
    tone: Tone,
    cx: &App,
) -> AnyElement {
    let selector = format!("pill:{label}");
    let face = styles::tone(theme, tone)
        .apply(div())
        .debug_selector(move || selector.clone())
        .min_h(theme.scaled(24.0))
        .px(theme.spacing(10.0))
        .flex()
        .items_center()
        .rounded(theme.scaled(999.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .font_weight(gpui::FontWeight::BOLD)
                .child(label.to_owned()),
        );
    observed(
        Region::Status
            .named(div().id(id), label.to_owned(), cx)
            .child(face),
    )
}

/// A banner (Classic's warning and error banners, `role="note"`).
pub fn banner(theme: &Theme, id: impl Into<gpui::ElementId>, text: &str, tone: Tone) -> AnyElement {
    role_banner(
        theme,
        div()
            .id(id)
            .role(gpui::Role::Note)
            .aria_label(text.to_owned()),
        text,
        tone,
    )
}

/// A banner Classic marks `role="alert"`.
pub fn alert_banner(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    text: &str,
    tone: Tone,
    cx: &App,
) -> AnyElement {
    role_banner(
        theme,
        Region::Alert.named(div().id(id), text.to_owned(), cx),
        text,
        tone,
    )
}

fn role_banner(
    theme: &Theme,
    banner: gpui::Stateful<gpui::Div>,
    text: &str,
    tone: Tone,
) -> AnyElement {
    let selector = format!("banner:{text}");
    observed(
        styles::tone(theme, tone)
            .apply(banner)
            .debug_selector(move || selector.clone())
            .rounded(theme.scaled(8.0))
            .px(theme.spacing(12.0))
            .py(theme.spacing(8.0))
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(text.to_owned()),
            ),
    )
}
