//! The gpui side of the focus layer: actions, key bindings, and [`FocusLayer`], which applies
//! [`FocusZones`] moves to gpui focus handles.
//!
//! # Wiring
//!
//! A root view owns one [`FocusLayer`] and calls, in this order:
//!
//! 1. [`bind_keys`] once at startup.
//! 2. [`FocusLayer::begin_frame`] at the start of `render`. It follows focus that gpui moved on
//!    its own (a mouse click), keeps that focus inside an open modal, gives a fresh window focus
//!    so keys reach the layer, and clears the registry for this frame.
//! 3. [`super::Focusable::build`] for every control. Each one registers its bounds during
//!    prepaint.
//! 4. [`FocusLayer::track_scroll`] for each base scroll container whose controls the layer owns,
//!    or [`FocusLayer::track_scroll_on_layer`] for a modal one. A layer move then reveals its
//!    target; mouse focus does not.
//! 5. [`FocusLayer::install`] on the root element. This adds the [`KEY_CONTEXT`], the layer's
//!    root focus handle and the action handlers.
//!
//! Moves run between frames, against the items the last prepaint registered. A move changes
//! which handle is focused and which ring is coloured. Ring borders are always laid out
//! (transparent when unfocused), so a focus change never changes layout.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    actions, App, Context, Div, FocusHandle, InteractiveElement as _, KeyBinding, ScrollHandle,
    Window,
};

use super::geometry::{Dir, Rect};
use super::item::{FocusId, ModalSection, ModalZone, Role, RouteKey, Zone};
use super::registry::Registry;
use super::scroll::Scrolls;
use super::zones::{in_scope, FocusZones};

mod request;
mod scope;

actions!(
    crosshook_focus,
    [
        /// Tab: the next focusable in Tab order.
        FocusNext,
        /// Shift+Tab: the previous focusable in Tab order.
        FocusPrev,
        FocusUp,
        FocusDown,
        FocusLeft,
        FocusRight,
        /// Home: the first focusable of the current zone.
        FocusFirst,
        /// End: the last focusable of the current zone.
        FocusLast,
        /// F6: the next base zone.
        NextZone,
        /// Shift+F6: the previous base zone.
        PrevZone,
        /// Enter or Space on a focused control.
        Activate,
        /// Left on a focused stepper (a slider): one step down.
        StepDown,
        /// Right on a focused stepper (a slider): one step up.
        StepUp,
    ]
);

/// Key context of the element [`FocusLayer::install`] wraps. Navigation keys are bound here, so a
/// focused widget with its own bindings for the same keys (a text field's arrows) wins.
pub const KEY_CONTEXT: &str = "CrosshookFocus";

/// Key context of a [`super::Focusable`] control that Enter and Space activate. A text field does
/// not get it, so Space types a space and Enter reaches the field.
pub const ACTIVATE_CONTEXT: &str = "CrosshookFocusable";

/// Key context of a [`super::Focusable`] with [`super::Focusable::on_step`] (a slider). Left and
/// Right step its value instead of moving focus; Up and Down still move focus.
pub const STEP_CONTEXT: &str = "CrosshookFocusStepper";

/// Binds the focus keys: Tab/Shift+Tab, the arrows, Home/End, F6/Shift+F6, Enter/Space for
/// activation, and Left/Right for steppers. Call once per app.
pub fn bind_keys(cx: &mut App) {
    let nav = Some(KEY_CONTEXT);
    let activate = Some(ACTIVATE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, nav),
        KeyBinding::new("shift-tab", FocusPrev, nav),
        KeyBinding::new("up", FocusUp, nav),
        KeyBinding::new("down", FocusDown, nav),
        KeyBinding::new("left", FocusLeft, nav),
        KeyBinding::new("right", FocusRight, nav),
        KeyBinding::new("home", FocusFirst, nav),
        KeyBinding::new("end", FocusLast, nav),
        KeyBinding::new("f6", NextZone, nav),
        KeyBinding::new("shift-f6", PrevZone, nav),
        KeyBinding::new("enter", Activate, activate),
        KeyBinding::new("space", Activate, activate),
        KeyBinding::new("left", StepDown, Some(STEP_CONTEXT)),
        KeyBinding::new("right", StepUp, Some(STEP_CONTEXT)),
    ]);
}

/// A navigation request, the toolkit-free form of the actions above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Next,
    Prev,
    Arrow(Dir),
    First,
    Last,
    NextZone,
    PrevZone,
}

/// The focus layer of one window: the [`FocusZones`] model, the frame registry, one gpui
/// [`FocusHandle`] per focusable id, and a root handle that holds focus when no control does.
pub struct FocusLayer {
    zones: FocusZones,
    registry: Registry,
    scrolls: Scrolls,
    handles: HashMap<FocusId, FocusHandle>,
    root: FocusHandle,
    /// Whether the last focus change came from a layer move (a key or the D-pad) rather than gpui
    /// (a click). Rings show for layer moves even when the last raw input was not a keyboard.
    nav_moved: bool,
    /// Set by a route switch or a modal opening: the last frame predates it, so the next
    /// [`FocusLayer::begin_frame`] skips repair and asks for one more frame instead.
    stale: bool,
    /// Set by a route switch or a modal opening, which park gpui focus on the root until the
    /// layer can land it. A click that parks focus on the root (empty background) does not set
    /// it, so repair leaves such a blur alone.
    parked: bool,
    /// Set when the post-frame check asked for one more frame, so a focus the layer cannot
    /// repair (a foreign widget holds gpui focus) costs one frame, not a loop.
    rechecking: Rc<Cell<bool>>,
    /// While set ([`FocusLayer::with_modal_scope`]), the modal scope content-zone controls
    /// register in.
    modal_scope: Option<(Zone, u32)>,
    /// While set ([`FocusLayer::with_modal_section`]), the modal section controls built
    /// through this layer register in, for LB/RB cycling.
    modal_section: Option<ModalSection>,
    /// A control to focus and reveal once it is drawn ([`FocusLayer::request_focus_and_reveal`]).
    requested: Option<request::Request>,
}

impl FocusLayer {
    /// A layer on `route` with nothing focused.
    pub fn new(route: impl Into<RouteKey>, cx: &mut App) -> Self {
        Self {
            zones: FocusZones::new(route),
            registry: Registry::default(),
            scrolls: Scrolls::default(),
            handles: HashMap::new(),
            root: cx.focus_handle(),
            nav_moved: false,
            stale: false,
            parked: false,
            rechecking: Rc::default(),
            modal_scope: None,
            modal_section: None,
            requested: None,
        }
    }

    /// The focus model, for reading focus and zone state.
    pub fn zones(&self) -> &FocusZones {
        &self.zones
    }

    /// Whether GPUI focus is in a registered text field, including its descendants.
    pub fn text_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.registry.frame().items.iter().any(|item| {
            item.a11y.role == Role::TextInput
                && self
                    .handles
                    .get(&item.id)
                    .is_some_and(|handle| handle.contains_focused(window, cx))
        })
    }

    /// The bounds of the focused control in the last frame, for scrolling it into view.
    pub fn focused_rect(&self) -> Option<Rect> {
        let id = self.zones.focused()?;
        self.registry.frame().get(id).map(|item| item.rect)
    }

    /// Registers a base-layer scroll container for keyboard and D-pad focus reveals. Call this
    /// once per render after [`FocusLayer::begin_frame`], and pass the same persistent handle to
    /// gpui's `.track_scroll(..)` on the scrollable element. `contains` explicitly identifies the
    /// controls inside the container; bounds alone cannot distinguish them from fixed siblings.
    pub fn track_scroll(
        &mut self,
        handle: &ScrollHandle,
        contains: impl Fn(&FocusId) -> bool + 'static,
    ) {
        self.track_scroll_on_layer(handle, 0, contains);
    }

    /// Registers a scroll container on a modal focus layer. Only containers whose layer and
    /// membership predicate match the focused control are eligible, so a move in a dialog never
    /// scrolls the base view.
    pub fn track_scroll_on_layer(
        &mut self,
        handle: &ScrollHandle,
        layer: u32,
        contains: impl Fn(&FocusId) -> bool + 'static,
    ) {
        self.scrolls.track(handle, layer, contains);
    }

    /// The stable gpui handle for `id` (created on first use).
    pub fn handle(&mut self, id: &FocusId, cx: &mut App) -> FocusHandle {
        self.handles
            .entry(id.clone())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// Registers a widget-owned handle (a GPUI Kit input or select) under `id`, so moves can
    /// focus it. Returns the handle.
    pub fn adopt(&mut self, id: &FocusId, handle: FocusHandle) -> FocusHandle {
        self.handles.insert(id.clone(), handle.clone());
        handle
    }

    /// Declares `id` as where `zone` on `route` lands when the zone has no valid remembered
    /// item (see [`FocusZones::register_default`]). The shell registers each route's gamepad
    /// contract this way, before the route is first drawn.
    pub fn register_default(
        &mut self,
        route: impl Into<RouteKey>,
        zone: Zone,
        id: impl Into<FocusId>,
    ) {
        self.zones.register_default(route, zone, id.into());
    }

    pub(crate) fn registry(&self) -> Registry {
        self.registry.clone()
    }

    /// Whether the ring of the control owning `handle` shows: it (or a child) has gpui focus, and
    /// focus came from the keyboard or a layer move rather than a click.
    pub(crate) fn ring_visible(&self, handle: &FocusHandle, window: &Window, cx: &App) -> bool {
        handle.contains_focused(window, cx) && (self.nav_moved || window.last_input_was_keyboard())
    }

    /// Call at the start of `render`. See the [module docs](self).
    ///
    /// Handles of controls the last frame did not draw are released, except the focused one, so
    /// a control hidden for one frame keeps its focus.
    pub fn begin_frame(&mut self, window: &mut Window, cx: &mut App) {
        self.follow_gpui_focus(window, cx);
        let rechecked = self.rechecking.replace(false);
        if self.stale {
            // This frame is the first to draw the new route or modal; repair once it is registered.
            self.stale = false;
            window.defer(cx, |window, _| window.refresh());
        } else {
            self.repair(window, cx);
            if !rechecked {
                self.recheck_after_frame(window, cx);
            }
        }
        if window.focused(cx).is_none() {
            self.root.focus(window, cx);
        }
        self.apply_requested_focus(window, cx);
        let frame = self.registry.frame();
        let focused = self.zones.focused();
        self.handles
            .retain(|id, _| frame.contains(id) || focused == Some(id));
        drop(frame);
        self.registry.clear();
        self.scrolls.clear();
    }

    /// Repairs focus against the last frame: lands a just-opened modal on its first control, gives
    /// a restored route memory gpui focus, and moves off a control that disappeared. A window
    /// where nothing was focused yet stays unfocused until the first key.
    fn repair(&mut self, window: &mut Window, cx: &mut App) {
        if self.zones.focused().is_none() && self.zones.modal().is_none() {
            return;
        }
        let moved = self.zones.sync(&self.registry.frame().items);
        // Never pull focus out of a widget the layer does not manage.
        let foreign = window.focused(cx).is_some_and(|handle| {
            handle != self.root && !self.handles.values().any(|own| *own == handle)
        });
        if foreign {
            return;
        }
        if moved.is_some() || self.parked {
            self.parked = false;
            let focused = self.zones.focused().cloned();
            self.apply(focused, window, cx);
        }
    }

    /// After this frame registers, checks that the focused control is still drawn and reachable.
    /// If an update hid or disabled it, asks for one more frame, whose `begin_frame` repairs focus.
    fn recheck_after_frame(&self, window: &mut Window, cx: &mut App) {
        let Some(id) = self.zones.focused().cloned() else {
            return;
        };
        let registry = self.registry.clone();
        let scope = self.zones.modal();
        let rechecking = self.rechecking.clone();
        window.defer(cx, move |window, _| {
            let frame = registry.frame();
            let reachable = frame.get(&id).is_some_and(|item| in_scope(scope, item));
            if !reachable {
                rechecking.set(true);
                window.refresh();
            }
        });
    }

    /// Takes focus that gpui moved itself (a click, a widget focusing its own handle) into the
    /// model. While a modal is open, focus that landed outside it is moved back.
    fn follow_gpui_focus(&mut self, window: &mut Window, cx: &mut App) {
        let Some(focused) = window.focused(cx) else {
            return;
        };
        let Some(id) = self
            .handles
            .iter()
            .find(|(_, handle)| **handle == focused)
            .map(|(id, _)| id.clone())
        else {
            return;
        };
        if self.zones.focused() == Some(&id) {
            return;
        }
        let taken = self.zones.focus(&self.registry.frame().items, &id);
        if taken {
            self.nav_moved = false;
            self.scrolls.cancel();
        } else if self.zones.modal().is_some() {
            let current = self.zones.focused().cloned();
            self.apply(current, window, cx);
        }
    }

    /// Applies `nav` to the model and focuses the resulting handle. Returns the new focus, or
    /// `None` when nothing moved (F6 in a modal, Left in a single column); gpui focus then stays.
    pub fn navigate(&mut self, nav: Nav, window: &mut Window, cx: &mut App) -> Option<FocusId> {
        self.follow_gpui_focus(window, cx);
        let moved = {
            let frame = self.registry.frame();
            let items = &frame.items;
            match nav {
                Nav::Next => self.zones.next(items, true),
                Nav::Prev => self.zones.next(items, false),
                Nav::Arrow(dir) => self.zones.arrow(items, dir),
                Nav::First => self.zones.edge(items, false),
                Nav::Last => self.zones.edge(items, true),
                Nav::NextZone => self.zones.cycle_zone(items, true),
                Nav::PrevZone => self.zones.cycle_zone(items, false),
            }
        };
        moved.as_ref()?;
        self.nav_moved = true;
        let focused = self.apply(moved, window, cx);
        if let Some(id) = focused.as_ref() {
            self.reveal(id, window, cx);
        }
        focused
    }

    /// Focuses `id` if it is reachable. Returns whether it did. This ordinary programmatic focus
    /// never scrolls; use [`FocusLayer::focus_and_reveal`] for a keyboard action that targets a
    /// specific control.
    pub fn focus(&mut self, id: &FocusId, window: &mut Window, cx: &mut App) -> bool {
        let focused = self.zones.focus(&self.registry.frame().items, id);
        if focused {
            self.apply(Some(id.clone()), window, cx);
        }
        focused
    }

    /// Focuses a specific reachable `id` and reveals it in its registered scroll container. This
    /// is for explicit keyboard/controller actions such as Skip to Content, not mouse focus.
    pub fn focus_and_reveal(&mut self, id: &FocusId, window: &mut Window, cx: &mut App) -> bool {
        let focused = self.focus(id, window, cx);
        if focused {
            self.reveal(id, window, cx);
        }
        focused
    }

    fn reveal(&mut self, id: &FocusId, window: &mut Window, cx: &mut App) {
        let target = self
            .registry
            .frame()
            .get(id)
            .map(|item| (item.rect, item.layer));
        if let Some((rect, layer)) = target {
            self.scrolls.reveal(id, rect, layer, window, cx);
        }
    }

    /// Repairs focus against the last frame at once (see [`FocusZones::sync`]) and gives the
    /// result gpui focus, also when the model kept its focus. Returns the focused id.
    ///
    /// [`FocusLayer::begin_frame`] already repairs on every frame, so this is only for repairing
    /// between frames. Do not call it right after [`FocusLayer::set_route`] or
    /// [`FocusLayer::open_modal`]: the last frame predates them, and the layer lands focus itself
    /// once they have drawn.
    pub fn sync(&mut self, window: &mut Window, cx: &mut App) -> Option<FocusId> {
        self.parked = false;
        self.zones.sync(&self.registry.frame().items);
        let focused = self.zones.focused().cloned();
        self.apply(focused, window, cx)
    }

    /// Switches the route and parks gpui focus on the root, so the old route's focused handle
    /// cannot overwrite the new route's restored memory. Focus lands on the route's remembered
    /// control (or the zone's first) once the new route has drawn.
    /// Switching to the current route does nothing.
    pub fn set_route(&mut self, route: impl Into<RouteKey>, window: &mut Window, cx: &mut App) {
        let route = route.into();
        if &route == self.zones.route() {
            return;
        }
        self.zones.set_route(route);
        self.park(window, cx);
    }

    /// Opens a modal scope at `layer` and parks gpui focus on the root, off the base controls.
    /// Focus lands on the modal's first control once it has drawn.
    pub fn open_modal(&mut self, zone: ModalZone, layer: u32, window: &mut Window, cx: &mut App) {
        self.open_modal_with(zone, layer, None, window, cx);
    }

    /// Opens a modal scope like [`FocusLayer::open_modal`], landing on `initial` instead of the
    /// first control once the modal has drawn. An `initial` that is absent or disabled falls back
    /// to the first control.
    pub fn open_modal_with(
        &mut self,
        zone: ModalZone,
        layer: u32,
        initial: Option<FocusId>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.open_modal_with_sections(zone, layer, initial, &[], window, cx);
    }

    /// Opens a modal scope like [`FocusLayer::open_modal_with`], declaring `sections` in
    /// cycling order for LB/RB (F6 / Shift+F6). An empty list keeps the old behaviour.
    pub fn open_modal_with_sections(
        &mut self,
        zone: ModalZone,
        layer: u32,
        initial: Option<FocusId>,
        sections: &[ModalSection],
        window: &mut Window,
        cx: &mut App,
    ) {
        // Save the focus gpui holds now: a handler may focus its control and open a modal in
        // the same event (a right click on a card), before any frame has synced the model.
        self.follow_gpui_focus(window, cx);
        self.zones
            .open_modal_with_sections(zone, layer, initial, sections);
        self.park(window, cx);
    }

    /// Whether the last focus change came from a layer move (a key or the D-pad) rather than a
    /// click. The tooltip trigger shows on keyboard focus only.
    pub(crate) fn nav_moved(&self) -> bool {
        self.nav_moved
    }

    /// Marks the next focus landing as a navigation input: gamepad B returning to the content,
    /// or a trigger switching routes, neither of which goes through [`FocusLayer::navigate`].
    /// The landed control then shows its ring like after a key move; a click still clears it.
    pub fn mark_navigation_input(&mut self) {
        self.nav_moved = true;
    }

    /// Parks gpui focus on the root until the next frame has drawn the new route or modal.
    fn park(&mut self, window: &mut Window, cx: &mut App) {
        self.root.focus(window, cx);
        self.stale = true;
        self.parked = true;
    }

    /// Closes the topmost modal scope and focuses what it saved.
    pub fn close_modal(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let closed = self.zones.close_modal();
        if closed {
            self.sync(window, cx);
        }
        closed
    }

    /// Closes the topmost modal scope after a press outside it.
    ///
    /// The press has already moved gpui focus by the time the scope closes. When it focused a
    /// control that is reachable once the scope is gone, focus stays on that control; otherwise
    /// the saved focus is restored as in [`FocusLayer::close_modal`].
    pub fn close_modal_after_press(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let closed = self.zones.close_modal();
        if closed {
            self.follow_gpui_focus(window, cx);
            self.sync(window, cx);
        }
        closed
    }

    /// Gives `id` gpui focus, or the root handle when there is no id or no handle for it.
    fn apply(&mut self, id: Option<FocusId>, window: &mut Window, cx: &mut App) -> Option<FocusId> {
        match id.as_ref().and_then(|id| self.handles.get(id)) {
            Some(handle) => handle.focus(window, cx),
            None => self.root.focus(window, cx),
        }
        id
    }

    /// Adds [`KEY_CONTEXT`], the root focus handle and the navigation action handlers to `root`.
    /// `layer` picks the view's [`FocusLayer`]; every handled move notifies the view so the rings
    /// repaint.
    pub fn install<V: 'static>(
        &self,
        root: Div,
        layer: fn(&mut V) -> &mut FocusLayer,
        cx: &mut Context<V>,
    ) -> Div {
        fn on<V: 'static, A: gpui::Action>(
            root: Div,
            nav: Nav,
            layer: fn(&mut V) -> &mut FocusLayer,
            cx: &mut Context<V>,
        ) -> Div {
            root.on_action(cx.listener(move |view: &mut V, _: &A, window, cx| {
                if layer(view).navigate(nav, window, cx).is_some() {
                    cx.notify();
                }
            }))
        }
        let root = root.key_context(KEY_CONTEXT).track_focus(&self.root);
        let root = on::<V, FocusNext>(root, Nav::Next, layer, cx);
        let root = on::<V, FocusPrev>(root, Nav::Prev, layer, cx);
        let root = on::<V, FocusUp>(root, Nav::Arrow(Dir::Up), layer, cx);
        let root = on::<V, FocusDown>(root, Nav::Arrow(Dir::Down), layer, cx);
        let root = on::<V, FocusLeft>(root, Nav::Arrow(Dir::Left), layer, cx);
        let root = on::<V, FocusRight>(root, Nav::Arrow(Dir::Right), layer, cx);
        let root = on::<V, FocusFirst>(root, Nav::First, layer, cx);
        let root = on::<V, FocusLast>(root, Nav::Last, layer, cx);
        let root = on::<V, NextZone>(root, Nav::NextZone, layer, cx);
        on::<V, PrevZone>(root, Nav::PrevZone, layer, cx)
    }
}
