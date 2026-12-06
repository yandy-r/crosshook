//! [`Focusable`]: wraps any control (button, checkbox, switch, select, slider, radio, card) as a
//! focus target with a focus-visible ring, activation, and an accessible role and label.

use std::rc::Rc;

use gpui::{
    canvas, div, prelude::FluentBuilder as _, AnyElement, App, ClickEvent, Div, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::geometry::Rect;
use super::item::{A11y, FocusId, FocusItem, ModalSection, Role, Zone};
use super::layer::{Activate, FocusLayer, StepDown, StepUp, ACTIVATE_CONTEXT, STEP_CONTEXT};
use crate::a11y::state::{describe, with_flags, NodeFlags};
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

impl FocusRing {
    /// The ring `theme` asks for.
    pub fn from_theme(theme: &Theme) -> Self {
        Self {
            color: theme.color(ColorToken::AccentStrong),
            width: theme.focus_ring_width(),
            radius: theme.focus_ring_radius(),
        }
    }
}

impl Default for FocusRing {
    /// The default theme's ring; [`Focusable`] uses the application's [`Theme`] when one is set.
    fn default() -> Self {
        Self::from_theme(&Theme::default())
    }
}

/// The ring a control draws: its own [`Focusable::ring`] override when it has one, else the
/// ring of the application's [`Theme`] when one is installed, else [`FocusRing::default`].
pub(crate) fn resolve_ring(override_: Option<FocusRing>, theme: Option<&Theme>) -> FocusRing {
    override_
        .or_else(|| theme.map(FocusRing::from_theme))
        .unwrap_or_default()
}

type ActivateFn = Rc<dyn Fn(&mut Window, &mut App)>;
type PressFn = Box<dyn Fn(&Window, &App)>;
type ClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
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
    section: Option<ModalSection>,
    a11y: A11y,
    disabled: bool,
    keep_focus_while_disabled: bool,
    tab_stop: bool,
    tab_only: bool,
    external: Option<FocusHandle>,
    on_activate: Option<ActivateFn>,
    on_step: Option<StepFn>,
    on_press: Option<PressFn>,
    on_click: Option<ClickFn>,
    ring: Option<FocusRing>,
    fill: bool,
    aria: Option<AriaFn>,
    /// The element is only a focus/ring adapter; its child owns the accessible node.
    presentational: bool,
    child: AnyElement,
}

impl Focusable {
    pub fn new(id: impl Into<FocusId>, zone: Zone, a11y: A11y, child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            zone,
            layer: 0,
            section: None,
            a11y,
            disabled: false,
            keep_focus_while_disabled: false,
            tab_stop: true,
            tab_only: false,
            external: None,
            on_activate: None,
            on_step: None,
            on_press: None,
            on_click: None,
            ring: None,
            fill: false,
            aria: None,
            presentational: false,
            child: child.into_any_element(),
        }
    }

    /// A disabled control is drawn but never focused or activated.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A control that becomes disabled while it holds focus keeps it (the WAI-ARIA
    /// `aria-disabled` pattern): a screen reader stays on it and reads it as unavailable, and
    /// Tab moves on from it as usual. It still never activates, and focus never moves onto it
    /// while disabled. "Holds" includes being what an open modal restores, so cancelling a
    /// dialog the control opened returns to it even if the dialog's work disabled it meanwhile.
    /// Use it for a button whose own press disables it (Launch Game, Delete).
    pub fn keep_focus_while_disabled(mut self) -> Self {
        self.keep_focus_while_disabled = true;
        self
    }

    /// Whether Tab and Shift+Tab stop here (default `true`). A roving group (a tab strip) passes
    /// `false` for all but its active member; arrows and direct focus still reach the others.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// Makes the control reachable only by Tab, Shift+Tab and direct focus: arrows, Home/End,
    /// zone landing and focus repair skip it, and it is never remembered (see
    /// [`super::FocusItem::tab_only`]). For a one-shot control such as a skip link.
    pub fn tab_only(mut self) -> Self {
        self.tab_only = true;
        self
    }

    /// The modal layer of an [`Zone::Overlay`] or [`Zone::Palette`] control (a stacked dialog
    /// uses a higher layer).
    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    /// The modal section this control belongs to, for LB/RB cycling inside a sectioned modal.
    /// A section set on the layer with [`super::FocusLayer::with_modal_section`] wins when
    /// this is unset.
    pub fn section(mut self, section: impl Into<ModalSection>) -> Self {
        self.section = Some(section.into());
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
        self.on_click = Some(Box::new(move |_, window, cx| f(window, cx)));
        self
    }

    /// Custom pointer handling for the whole focusable, including its ring.
    /// Keyboard activation still goes through [Self::on_activate].
    pub(crate) fn pointer_activation(
        mut self,
        press: impl Fn(&Window, &App) + 'static,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_press = Some(Box::new(press));
        self.on_click = Some(Box::new(click));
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

    /// Adds an accessible description to the control itself.
    pub fn description(mut self, description: gpui::SharedString) -> Self {
        self.a11y.state.description = Some(description);
        self
    }

    /// Overrides the theme's ring for this control.
    pub fn ring(mut self, ring: FocusRing) -> Self {
        self.ring = Some(ring);
        self
    }

    /// Keeps this adapter out of the accessibility tree. Use it when an external-handle child
    /// already exposes the same role and name (a Kit text input or a virtual list's body).
    pub fn presentational(mut self) -> Self {
        self.presentational = true;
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
        let holds = self.disabled
            && self.keep_focus_while_disabled
            && owned
            && layer.zones().holds(&self.id);
        // Reachable for focus: enabled, or disabled while it holds focus.
        let focusable = !self.disabled || holds;
        let ring_on = focusable && layer.ring_visible(&handle, window, cx);
        let (zone, modal_layer) = layer.scoped(self.zone, self.layer);
        let section = layer.scoped_section(self.section.clone());
        let item = FocusItem {
            id: self.id.clone(),
            zone,
            rect: Rect::default(),
            disabled: !focusable,
            layer: modal_layer,
            tab_stop: self.tab_stop,
            tab_only: self.tab_only,
            section,
            a11y: self.a11y.clone(),
        };
        let probe = bounds_probe(move |rect, _, _| registry.push(FocusItem { rect, ..item }));

        let ring = resolve_ring(self.ring, cx.try_global::<Theme>());
        let enabled = !self.disabled;
        let activates = enabled && owned;
        let activate = announcing_toggles(self.on_activate, &self.a11y);
        let pointer_click = self.on_click;
        let step = self.on_step.filter(|_| activates);
        let context = match (self.a11y.role.activates_on_space(), step.is_some()) {
            (true, true) => Some("CrosshookFocusable CrosshookFocusStepper"),
            (true, false) => Some(ACTIVATE_CONTEXT),
            (false, true) => Some(STEP_CONTEXT),
            (false, false) => None,
        }
        .filter(|_| activates);
        let flags = NodeFlags {
            disabled: self.disabled && !self.presentational,
            modal: false,
        };
        let element = div().id(gpui::ElementId::Name(self.id.shared()));
        let element = if self.presentational {
            element
        } else {
            describe(element, &self.a11y)
        };
        let element = match self.aria.filter(|_| !self.presentational) {
            Some(aria) => aria(element),
            None => element,
        };
        // Observed before `track_focus`, so test-support can see the focus binding.
        #[cfg(feature = "test-support")]
        let element = gpui_base::TestSupportExt::test_support(element);
        let element = element
            .relative()
            .when(self.fill, gpui::Styled::size_full)
            .rounded(ring.radius)
            .border(ring.width)
            .border_color(if ring_on {
                ring.color
            } else {
                gpui::transparent_black()
            })
            .when(owned && focusable, |el| el.track_focus(&handle))
            .when_some(context, gpui::InteractiveElement::key_context)
            .when_some(step, |el, step| {
                let up = step.clone();
                let a11y_down = step.clone();
                let a11y_up = step.clone();
                el.on_action(move |_: &StepDown, window, cx| step(-1, window, cx))
                    .on_action(move |_: &StepUp, window, cx| up(1, window, cx))
                    // A screen reader steps a slider with its own increment and decrement.
                    .on_a11y_action(gpui::AccessibleAction::Decrement, move |_, window, cx| {
                        a11y_down(-1, window, cx);
                    })
                    .on_a11y_action(gpui::AccessibleAction::Increment, move |_, window, cx| {
                        a11y_up(1, window, cx);
                    })
            })
            .when_some(self.on_press.filter(|_| activates), |el, press| {
                el.on_mouse_down(MouseButton::Left, move |_, window, cx| press(window, cx))
            })
            .when_some(activate.filter(|_| activates), |el, activate| {
                let on_pointer = activate.clone();
                el.on_action(move |_: &Activate, window, cx| activate(window, cx))
                    // Keyboard activation comes only from the `Activate` action. gpui also
                    // synthesizes a click on the key-up of Enter or Space, which would activate
                    // a text field.
                    .on_click(move |event, window, cx| {
                        if event.is_keyboard() {
                            return;
                        }
                        if let Some(click) = &pointer_click {
                            click(event, window, cx);
                        } else {
                            on_pointer(window, cx);
                        }
                    })
            })
            .child(self.child)
            .child(probe);
        let element = with_flags(element, flags);
        #[cfg(any(test, feature = "test-support"))]
        crate::a11y::snapshot::record(
            &self.id,
            &element,
            flags,
            handle.contains_focused(window, cx),
            cx,
        );
        element.into_any_element()
    }
}

/// Wraps `activate` so a control that reports an expanded state speaks its new
/// state once activated ([`crate::a11y::expanded`]). A combo box, and a control whose name
/// says its state, are left as they are.
fn announcing_toggles(activate: Option<ActivateFn>, a11y: &A11y) -> Option<ActivateFn> {
    let (Some(activate), Some(expanded)) = (activate.clone(), a11y.state.expanded) else {
        return activate;
    };
    if a11y.role == Role::ComboBox || a11y.state.name_says_state {
        return Some(activate);
    }
    let label = a11y.label.clone();
    Some(Rc::new(move |window: &mut Window, cx: &mut App| {
        activate(window, cx);
        crate::a11y::expanded::announce_toggle(&label, !expanded, cx);
    }))
}

#[cfg(test)]
mod ring_tests {
    use gpui::{px, Hsla, TestAppContext};

    use super::{resolve_ring, FocusRing};
    use crate::theme::{ColorToken, Contrast, Theme, ThemeOptions};

    /// `color` as `#rrggbbaa`, like the theme snapshot.
    fn hex(color: Hsla) -> String {
        let c = color.to_rgb();
        let b = |v: f32| (v * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b), b(c.a))
    }

    #[test]
    fn high_contrast_turns_the_ring_orange() {
        let high = Theme::new(ThemeOptions {
            contrast: Contrast::High,
            ..ThemeOptions::default()
        });
        let ring = resolve_ring(None, Some(&high));
        assert_eq!(ring.color, high.color(ColorToken::AccentStrong));
        assert_eq!(hex(ring.color), "#f97316ff", "Classic's orange");
        assert_ne!(
            ring.color,
            resolve_ring(None, Some(&Theme::default())).color
        );
    }

    #[test]
    fn controller_mode_widens_the_ring_to_three_pixels() {
        let controller = Theme::new(ThemeOptions {
            controller_mode: true,
            ..ThemeOptions::default()
        });
        assert_eq!(resolve_ring(None, Some(&controller)).width, px(3.));
        assert_eq!(resolve_ring(None, Some(&Theme::default())).width, px(2.));
    }

    #[test]
    fn an_explicit_ring_wins_over_the_theme() {
        let ring = FocusRing {
            color: gpui::rgb(0x123456).into(),
            width: px(9.),
            radius: px(1.),
        };
        assert_eq!(resolve_ring(Some(ring), Some(&Theme::default())), ring);
        assert_eq!(resolve_ring(Some(ring), None), ring);
    }

    #[test]
    fn without_a_theme_the_ring_is_the_default_theme_s() {
        let ring = resolve_ring(None, None);
        assert_eq!(ring, FocusRing::default());
        assert_eq!(ring.color, Theme::default().color(ColorToken::AccentStrong));
        assert_eq!(ring.width, px(2.));
        assert_eq!(ring.radius, px(6.));
        assert_eq!(
            FocusRing::default().radius,
            Theme::default().focus_ring_radius()
        );
    }

    /// Through a real app: the ring comes from the installed [`Theme`] (orange under high
    /// contrast) and falls back to the default theme's ring while none is installed.
    #[gpui::test]
    fn the_ring_follows_the_installed_theme_and_falls_back_without_one(cx: &mut TestAppContext) {
        let fallback = cx.update(|cx| resolve_ring(None, cx.try_global::<Theme>()));
        assert_eq!(fallback, FocusRing::default());
        let high = Theme::new(ThemeOptions {
            contrast: Contrast::High,
            ..ThemeOptions::default()
        });
        cx.update(|cx| Theme::set_global(high.clone(), cx));
        let ring = cx.update(|cx| resolve_ring(None, cx.try_global::<Theme>()));
        assert_eq!(ring.color, high.color(ColorToken::AccentStrong));
        assert_ne!(ring.color, fallback.color);
    }
}

#[cfg(test)]
mod toggle_announcement_tests {
    use std::rc::Rc;

    use super::{announcing_toggles, ActivateFn};
    use crate::focus::{A11y, Role};

    fn wrapped(a11y: &A11y) -> bool {
        let activate: ActivateFn = Rc::new(|_, _| {});
        let result = announcing_toggles(Some(activate.clone()), a11y).expect("kept");
        !Rc::ptr_eq(&result, &activate)
    }

    #[test]
    fn only_disclosures_whose_name_keeps_still_announce_their_toggle() {
        assert!(wrapped(
            &A11y::new(Role::Button, "Pipeline details").expanded(false)
        ));
        assert!(!wrapped(&A11y::new(Role::Button, "Save")));
        assert!(!wrapped(
            &A11y::new(Role::ComboBox, "Proton").expanded(false)
        ));
        assert!(!wrapped(
            &A11y::new(Role::Button, "Hide install help")
                .expanded(true)
                .names_its_state()
        ));
        assert!(announcing_toggles(None, &A11y::new(Role::Button, "x").expanded(true)).is_none());
    }
}
