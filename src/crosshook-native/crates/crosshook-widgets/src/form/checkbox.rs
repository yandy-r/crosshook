//! [`Checkbox`]: a labelled check box on the focus layer, with an optional
//! code hint after the label (Classic's `CheckboxFlag`, "Fullscreen `-f`").
//!
//! Stateless: the screen passes `checked` every frame and turns `on_change`
//! into its own state change. Enter, Space, a click and the controller's A
//! all toggle it, as on every focus-layer control.

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, ParentElement as _,
    SharedString, Styled as _, Window,
};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::icons::Icon;
use crate::theme::styles::{self, IconSize, TextRole};
use crate::theme::{ColorToken, Theme};

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A check box. Its focus id is the id it is built with; its mark carries the
/// debug selector `checkbox:<id>` and, while checked, `checkbox-checked:<id>`.
pub struct Checkbox {
    id: SharedString,
    label: SharedString,
    hint: Option<SharedString>,
    checked: bool,
    disabled: bool,
    zone: Zone,
    description: Option<SharedString>,
    on_change: Option<OnChange>,
}

impl Checkbox {
    /// A check box with focus id `id` and visible label `label`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            checked: false,
            disabled: false,
            zone: Zone::Content,
            description: None,
            on_change: None,
        }
    }

    /// Whether it is checked.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// A disabled check box is dimmed and ignores activation.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A short code hint after the label (a CLI flag such as `-f`).
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// The accessible description (what the box does, read after the name).
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Called with the next state when the user toggles it.
    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The face without its focus wrapper: the mark, the label and the hint.
    fn face(&self, theme: &Theme) -> gpui::Div {
        let id = self.id.clone();
        let checked_id = self.id.clone();
        let mark = mark_box(theme, self.checked, move |check| {
            check.debug_selector(move || format!("checkbox-checked:{checked_id}"))
        })
        .debug_selector(move || format!("checkbox:{id}"));
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .when(self.disabled, |face| face.opacity(0.5))
            .child(mark)
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(self.label.clone()),
            )
            .when_some(self.hint.clone(), |face, hint| {
                face.child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .px(theme.spacing(6.0))
                        .rounded(theme.scaled(4.0))
                        .bg(theme.color(ColorToken::SurfaceStrong))
                        .child(hint),
                )
            })
    }

    /// The unbuilt focusable, for a caller that wraps it (a tooltip).
    pub fn focusable(self, theme: &Theme) -> Focusable {
        let face = self.face(theme);
        let mut focusable = Focusable::new(
            FocusId::new(self.id.clone()),
            self.zone,
            A11y::new(Role::Checkbox, self.label.to_string()).checked(self.checked),
            face,
        )
        .disabled(self.disabled);
        if let Some(description) = self.description {
            focusable = focusable.description(description);
        }
        if let Some(on_change) = self.on_change {
            let next = !self.checked;
            focusable = focusable.on_activate(move |window, cx| on_change(next, window, cx));
        }
        focusable
    }

    /// Builds the element and registers it with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        self.focusable(&theme).build(layer, window, cx)
    }
}

/// The check box mark alone (a bordered box, with the check icon while
/// `checked`), for a screen that draws its own labelled checkbox row. Drawn
/// from the embedded icon set: the embedded fonts lack the ballot-box
/// characters, which would fall back to a system font (YAN-3038).
pub fn check_mark(theme: &Theme, checked: bool) -> gpui::Div {
    mark_box(theme, checked, |check| check)
}

/// The mark; `decorate_check` styles the check icon's wrapper (the
/// `Checkbox`'s debug selector).
fn mark_box(
    theme: &Theme,
    checked: bool,
    decorate_check: impl FnOnce(gpui::Div) -> gpui::Div,
) -> gpui::Div {
    div()
        .size(theme.scaled(18.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.scaled(4.0))
        .border(theme.scaled(1.0))
        .border_color(theme.color(ColorToken::Accent))
        .when(checked, |mark| {
            mark.child(decorate_check(div()).child(styles::icon(
                theme,
                Icon::Check,
                IconSize::Sm,
                ColorToken::Accent,
            )))
        })
}
