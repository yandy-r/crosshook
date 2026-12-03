//! [`CollapsibleSection`]: a titled section whose body folds away behind a disclosure header
//! (Classic's `CollapsibleSection`, a `<details>` with a chevron and an uppercase title).
//!
//! - **Stateless.** The owner passes `expanded` every frame and turns `on_toggle` into its own
//!   state change; [`Disclosure`] holds Classic's open rules for it.
//! - **Header.** One focus-layer control with the button role, the section title as its name and
//!   the expanded state, so a screen reader reads "Advanced, button, collapsed" and AT-SPI reports
//!   the state change on toggle. A click, Enter, Space and the controller's A (the shell sends it
//!   as Enter) all toggle it. The header keeps focus across the toggle.
//! - **Body.** Built only while expanded, through a closure, so collapsed controls are neither
//!   focus stops nor in the accessibility tree. If an owner collapses a section whose body holds
//!   focus, focus goes back to the header when the owner said which ids the body holds
//!   ([`CollapsibleSection::body_holds`]); otherwise the focus layer repairs it onto a drawn
//!   control.
//! - **Motion.** None: the body appears and disappears in one frame and the chevron swaps, so
//!   the reduced-motion preference has nothing to reduce and nothing ticks while idle.
//!
//! Unlike Classic's uncontrolled `<details>`, a header without [`CollapsibleSection::on_toggle`]
//! does nothing when activated, and Classic's `meta` slot is not ported (no native caller uses it).

mod state;

#[cfg(test)]
mod tests;

pub use state::Disclosure;

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Window,
};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::icons::Icon;
use crate::theme::styles::{self, IconSize, TextRole};
use crate::theme::{ColorToken, Theme};

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Body<'a> = Box<dyn FnOnce(&mut FocusLayer, &mut Window, &mut App) -> AnyElement + 'a>;
type Holds<'a> = Box<dyn Fn(&FocusId) -> bool + 'a>;

/// A collapsible section. Its header's focus id is the id it is built with. Debug selectors:
/// `collapsible:<id>` on the header, `collapsible-open:<id>` on its chevron while expanded, and
/// `collapsible-body:<id>` on the drawn body.
///
/// `'a` lets the body closure borrow the frame's data; it runs inside [`Self::build`].
pub struct CollapsibleSection<'a> {
    id: SharedString,
    title: SharedString,
    expanded: bool,
    zone: Zone,
    layer: u32,
    description: Option<SharedString>,
    on_toggle: Option<OnToggle>,
    body: Option<Body<'a>>,
    holds: Option<Holds<'a>>,
}

impl<'a> CollapsibleSection<'a> {
    /// A collapsed section with header focus id `id` and title `title` (drawn uppercase, read
    /// as given).
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            expanded: false,
            zone: Zone::Content,
            layer: 0,
            description: None,
            on_toggle: None,
            body: None,
            holds: None,
        }
    }

    /// Whether the body is shown.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    /// The header's focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// The header's modal layer, inside a dialog (see [`Focusable::layer`]).
    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    /// The header's accessible description, read after its name and state.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Called with the next state when the user toggles the header.
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }

    /// Builds the body; called only while expanded, so its controls register only then.
    pub fn body(
        mut self,
        f: impl FnOnce(&mut FocusLayer, &mut Window, &mut App) -> AnyElement + 'a,
    ) -> Self {
        self.body = Some(Box::new(f));
        self
    }

    /// Which focus ids the body's controls use (usually a prefix match). When the owner collapses
    /// the section while one of them holds focus, focus goes back to the header instead of
    /// wherever the focus layer would repair it.
    pub fn body_holds(mut self, f: impl Fn(&FocusId) -> bool + 'a) -> Self {
        self.holds = Some(Box::new(f));
        self
    }

    /// The header's face: the chevron and the title, over a hairline (Classic's summary).
    fn face(&self, theme: &Theme) -> gpui::Div {
        let chevron = if self.expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let id = self.id.clone();
        let open_id = self.id.clone();
        div()
            .debug_selector(move || format!("collapsible:{id}"))
            .w_full()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .py(theme.spacing(10.0))
            .border_b(theme.scaled(1.0))
            .border_color(theme.color(ColorToken::BorderMuted))
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .when(self.expanded, |mark| {
                        mark.debug_selector(move || format!("collapsible-open:{open_id}"))
                    })
                    .child(styles::icon(
                        theme,
                        chevron,
                        IconSize::Sm,
                        ColorToken::AccentStrong,
                    )),
            )
            .child(
                styles::text(theme, TextRole::Eyebrow)
                    .apply(div())
                    .flex_1()
                    .min_w_0()
                    .child(SharedString::from(self.title.to_uppercase())),
            )
    }

    /// Builds the section and registers its header (and, while expanded, its body's controls)
    /// with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = crate::form::theme(cx);
        let header_id = FocusId::new(self.id.clone());
        let a11y = A11y::new(Role::Button, self.title.to_string()).expanded(self.expanded);
        let mut header =
            Focusable::new(header_id.clone(), self.zone, a11y, self.face(&theme)).layer(self.layer);
        if let Some(description) = self.description.clone() {
            header = header.description(description);
        }
        if let Some(on_toggle) = &self.on_toggle {
            let on_toggle = on_toggle.clone();
            let next = !self.expanded;
            header = header.on_activate(move |window, cx| on_toggle(next, window, cx));
        }
        let header = header.build(layer, window, cx);
        // The model still holds a body control that this frame no longer draws: hand focus to
        // the header once it is registered, before the layer's own repair would land elsewhere.
        let lost = !self.expanded
            && self
                .holds
                .as_ref()
                .zip(layer.zones().focused())
                .is_some_and(|(holds, focused)| holds(focused));
        if lost {
            layer.request_focus_and_reveal(header_id);
        }
        let body = self
            .body
            .filter(|_| self.expanded)
            .map(|body| body(layer, window, cx));
        let id = self.id.clone();
        div()
            .flex()
            .flex_col()
            .child(header)
            .when_some(body, |section, body| {
                section.child(
                    div()
                        .debug_selector(move || format!("collapsible-body:{id}"))
                        .pt(theme.spacing(16.0))
                        .child(body),
                )
            })
            .into_any_element()
    }
}
