//! [`Focusable`]: wraps any control (button, checkbox, switch, select, slider, radio, card) as a
//! focus target with a focus-visible ring, activation, and an accessible role and label.

use std::rc::Rc;

use gpui::{
    canvas, div, prelude::FluentBuilder as _, AnyElement, App, Div, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::geometry::Rect;
use super::item::{A11y, FocusId, FocusItem, Role, Zone};
use super::layer::{Activate, FocusLayer, StepDown, StepUp, ACTIVATE_CONTEXT, STEP_CONTEXT};
use crate::theme::{ColorToken, Theme};

/// An invisible element filling its parent that reports the parent's window bounds, as a
/// [`Rect`], once per frame during prepaint. The shared way a control learns where it was drawn.
pub(crate) fn bounds_probe(
    on_bounds: impl FnOnce(Rect, &mut Window, &mut App) + 'static,
) -> gpui::Canvas<()> {
    canvas(
        move |bounds, window: &mut Window, cx: &mut App| {
            let rect = Rect::new(
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
            );
            on_bounds(rect, window, cx);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The focus-visible ring: the theme's accent-strong colour (orange under high contrast), 2px
/// wide (3px in controller mode), scaled with the UI.
///
/// The ring is a border that is always laid out and transparent when unfocused, so focusing a
/// control never changes layout. It shows for keyboard and D-pad focus, not after a mouse click.
/// Static borders only: no blur, no shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusRing {
    pub color: Hsla,
    pub width: Pixels,
    pub radius: Pixels,
}

/// Corner radius of the ring, in logical pixels.
const RING_RADIUS: f32 = 6.0;

impl FocusRing {
    /// The ring `theme` asks for.
    pub fn from_theme(theme: &Theme) -> Self {
        Self {
            color: theme.color(ColorToken::AccentStrong),
            width: theme.focus_ring_width(),
            radius: theme.scaled(RING_RADIUS),
        }
    }
}

impl Default for FocusRing {
    /// The default theme's ring; [`Focusable`] uses the application's [`Theme`] when one is set.
    fn default() -> Self {
        Self::from_theme(&Theme::default())
    }
}

type ActivateFn = Rc<dyn Fn(&mut Window, &mut App)>;
type StepFn = Rc<dyn Fn(i32, &mut Window, &mut App)>;
type AriaFn = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

/// A focusable control. Build it with [`Focusable::new`] and turn it into an element with
/// [`Focusable::build`] during `render`.
///
/// By default the wrapper owns its focus handle (from [`FocusLayer::handle`]), is a Tab stop, and
/// runs [`Focusable::on_activate`] on Enter, Space and click. A GPUI Kit widget that owns its own
/// handle (a text input, a select) passes it with [`Focusable::handle`]. The wrapper then only
/// registers bounds and draws the ring; the widget keeps its own keys and activation, and
/// [`Focusable::on_activate`] is ignored.
pub struct Focusable {
    id: FocusId,
    zone: Zone,
    layer: u32,
    a11y: A11y,
    disabled: bool,
    tab_stop: bool,
    external: Option<FocusHandle>,
    on_activate: Option<ActivateFn>,
    on_click: Option<ActivateFn>,
    on_step: Option<StepFn>,
    ring: Option<FocusRing>,
    fill: bool,
    aria: Option<AriaFn>,
    child: AnyElement,
}

impl Focusable {
    pub fn new(id: impl Into<FocusId>, zone: Zone, a11y: A11y, child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            zone,
            layer: 0,
            a11y,
            disabled: false,
            tab_stop: true,
            external: None,
            on_activate: None,
            on_click: None,
            on_step: None,
            ring: None,
            fill: false,
            aria: None,
            child: child.into_any_element(),
        }
    }

    /// A disabled control is drawn but never focused or activated.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether Tab and Shift+Tab stop here (default `true`). A roving group (a tab strip) passes
    /// `false` for all but its active member; arrows and direct focus still reach the others.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// The modal layer of an [`Zone::Overlay`] or [`Zone::Palette`] control (a stacked dialog
    /// uses a higher layer).
    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    /// Use the widget's own focus handle instead of one from the layer.
    pub fn handle(mut self, handle: FocusHandle) -> Self {
        self.external = Some(handle);
        self
    }

    /// Runs on Enter, Space (not for [`super::Role::TextInput`]) and click. Ignored with
    /// [`Focusable::handle`].
    pub fn on_activate(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }

    /// Runs on a pointer click instead of [`Focusable::on_activate`] (which then only handles
    /// Enter and Space). Ignored with [`Focusable::handle`] or without `on_activate`.
    pub fn on_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// Makes the control a stepper (a slider): while it is focused, Left and Right call `f` with
    /// -1 and +1 instead of moving focus. Up and Down still move focus. Ignored with
    /// [`Focusable::handle`].
    pub fn on_step(mut self, f: impl Fn(i32, &mut Window, &mut App) + 'static) -> Self {
        self.on_step = Some(Rc::new(f));
        self
    }

    /// Makes the wrapper fill its parent, for a control that sizes itself to the space it gets (a
    /// virtual list).
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Adds accessibility state to the control's element (expanded, selected, value, ...), on
    /// top of the role and label from [`A11y`].
    pub fn aria(mut self, f: impl FnOnce(Stateful<Div>) -> Stateful<Div> + 'static) -> Self {
        self.aria = Some(Box::new(f));
        self
    }

    /// Overrides the theme's ring for this control.
    pub fn ring(mut self, ring: FocusRing) -> Self {
        self.ring = Some(ring);
        self
    }

    /// Builds the element and registers the control with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &Window, cx: &mut App) -> AnyElement {
        let owned = self.external.is_none();
        let handle = match self.external {
            Some(handle) => layer.adopt(&self.id, handle),
            None => layer.handle(&self.id, cx),
        };
        let registry = layer.registry();
        let ring_on = !self.disabled && layer.ring_visible(&handle, window, cx);
        let item = FocusItem {
            id: self.id.clone(),
            zone: self.zone,
            rect: Rect::default(),
            disabled: self.disabled,
            layer: self.layer,
            tab_stop: self.tab_stop,
            a11y: self.a11y.clone(),
        };
        let probe = bounds_probe(move |rect, _, _| registry.push(FocusItem { rect, ..item }));

        let ring = self.ring.unwrap_or_else(|| {
            cx.try_global::<Theme>()
                .map(FocusRing::from_theme)
                .unwrap_or_default()
        });
        let enabled = !self.disabled;
        let activates = enabled && owned;
        let activate = self.on_activate;
        let click = self.on_click;
        let step = self.on_step.filter(|_| activates);
        let context = match (self.a11y.role.activates_on_space(), step.is_some()) {
            (true, true) => Some(format!("{ACTIVATE_CONTEXT} {STEP_CONTEXT}")),
            (true, false) => Some(ACTIVATE_CONTEXT.to_owned()),
            (false, true) => Some(STEP_CONTEXT.to_owned()),
            (false, false) => None,
        }
        .filter(|_| activates);
        let element = div()
            .id(gpui::ElementId::Name(self.id.as_str().to_owned().into()))
            .role(accessible_role(self.a11y.role))
            .aria_label(self.a11y.label.clone());
        let element = match self.aria {
            Some(aria) => aria(element),
            None => element,
        };
        // Observed before `track_focus`, so test-support can see the focus binding.
        #[cfg(feature = "test-support")]
        let element = gpui_base::TestSupportExt::test_support(element);
        element
            .relative()
            .when(self.fill, gpui::Styled::size_full)
            .rounded(ring.radius)
            .border(ring.width)
            .border_color(if ring_on {
                ring.color
            } else {
                gpui::transparent_black()
            })
            .when(owned && enabled, |el| el.track_focus(&handle))
            .when_some(context, |el, context| el.key_context(context.as_str()))
            .when_some(step, |el, step| {
                let up = step.clone();
                el.on_action(move |_: &StepDown, window, cx| step(-1, window, cx))
                    .on_action(move |_: &StepUp, window, cx| up(1, window, cx))
            })
            .when_some(activate.filter(|_| activates), |el, activate| {
                let on_pointer = click.unwrap_or_else(|| activate.clone());
                el.on_action(move |_: &Activate, window, cx| activate(window, cx))
                    // Keyboard activation comes only from the `Activate` action. gpui also
                    // synthesizes a click on the key-up of Enter or Space, which would activate
                    // a text field.
                    .on_click(move |event, window, cx| {
                        if !event.is_keyboard() {
                            on_pointer(window, cx);
                        }
                    })
            })
            .child(self.child)
            .child(probe)
            .into_any_element()
    }
}

/// The AccessKit role gpui reports for `role`.
fn accessible_role(role: Role) -> gpui::Role {
    match role {
        Role::Button => gpui::Role::Button,
        Role::Checkbox => gpui::Role::CheckBox,
        Role::Switch => gpui::Role::Switch,
        Role::ComboBox => gpui::Role::ComboBox,
        Role::Slider => gpui::Role::Slider,
        Role::Radio => gpui::Role::RadioButton,
        Role::TextInput => gpui::Role::TextInput,
        Role::Link => gpui::Role::Link,
        Role::Tab => gpui::Role::Tab,
        Role::ListItem => gpui::Role::ListItem,
        Role::Menu => gpui::Role::Menu,
        Role::MenuItem => gpui::Role::MenuItem,
    }
}

#[cfg(test)]
mod tests {
    use super::{accessible_role, Role};

    #[test]
    fn every_role_maps_to_its_accesskit_role() {
        let expected = [
            (Role::Button, gpui::Role::Button),
            (Role::Checkbox, gpui::Role::CheckBox),
            (Role::Switch, gpui::Role::Switch),
            (Role::ComboBox, gpui::Role::ComboBox),
            (Role::Slider, gpui::Role::Slider),
            (Role::Radio, gpui::Role::RadioButton),
            (Role::TextInput, gpui::Role::TextInput),
            (Role::Link, gpui::Role::Link),
            (Role::Tab, gpui::Role::Tab),
            (Role::ListItem, gpui::Role::ListItem),
            (Role::Menu, gpui::Role::Menu),
            (Role::MenuItem, gpui::Role::MenuItem),
        ];
        for (role, accesskit) in expected {
            assert_eq!(accessible_role(role), accesskit, "{role:?}");
        }
    }
}
