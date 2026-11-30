//! The gpui side of the focus layer: actions, key bindings, the per-frame registry of
//! focusables, and [`FocusLayer`], which applies [`FocusZones`] moves to gpui focus handles.
//!
//! # Wiring
//!
//! A root view owns one [`FocusLayer`] and calls, in this order:
//!
//! 1. [`bind_keys`] once at startup.
//! 2. [`FocusLayer::begin_frame`] at the start of `render`. It clears the registry and follows
//!    focus that gpui moved on its own (a mouse click).
//! 3. [`FocusLayer::install`] on the root element. This adds the [`KEY_CONTEXT`] and the action
//!    handlers.
//! 4. [`super::Focusable`] for every control. Each one registers its bounds during prepaint.
//!
//! Moves run between frames, against the registry the last prepaint filled. They only change
//! which handle is focused and which focus ring is painted; ring borders are always laid out
//! (transparent when unfocused), so a focus change repaints without changing layout.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{actions, App, Context, Div, FocusHandle, InteractiveElement as _, KeyBinding, Window};

use super::geometry::Dir;
use super::item::{FocusId, FocusItem, RouteKey, Zone};
use super::zones::FocusZones;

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
    ]
);

/// Key context of the element [`FocusLayer::install`] wraps. Navigation keys are bound here, so a
/// focused widget with its own bindings for the same keys (a text field's arrows) wins.
pub const KEY_CONTEXT: &str = "CrosshookFocus";

/// Key context of a [`super::Focusable`] control that Enter and Space activate. Text fields use
/// [`TEXT_CONTEXT`] instead, so Space types a space and Enter reaches the field.
pub const ACTIVATE_CONTEXT: &str = "CrosshookFocusable";

/// Key context of a [`super::Focusable`] wrapping a text field: no activation keys.
pub const TEXT_CONTEXT: &str = "CrosshookFocusText";

/// Binds the focus keys: Tab/Shift+Tab, the arrows, Home/End, F6/Shift+F6, and Enter/Space for
/// activation. Call once per app.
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

/// Focusables registered during the current frame's prepaint, shared with the
/// [`super::Focusable`] probes.
#[derive(Clone, Default)]
pub(crate) struct Registry(Rc<RefCell<Vec<FocusItem>>>);

impl Registry {
    pub(crate) fn push(&self, item: FocusItem) {
        let mut items = self.0.borrow_mut();
        // A control drawn twice in one frame (a cached and a live copy) keeps its last bounds.
        items.retain(|existing| existing.id != item.id);
        items.push(item);
    }
}

/// The focus layer of one window: the [`FocusZones`] model, the frame registry and one gpui
/// [`FocusHandle`] per focusable id.
pub struct FocusLayer {
    zones: FocusZones,
    registry: Registry,
    handles: HashMap<FocusId, FocusHandle>,
}

impl FocusLayer {
    /// A layer on `route` with nothing focused.
    pub fn new(route: impl Into<RouteKey>) -> Self {
        Self {
            zones: FocusZones::new(route),
            registry: Registry::default(),
            handles: HashMap::new(),
        }
    }

    /// The focus model, for reading focus and zone state.
    pub fn zones(&self) -> &FocusZones {
        &self.zones
    }

    /// The focusables the last prepaint registered, in Tab order.
    pub fn items(&self) -> Vec<FocusItem> {
        self.registry.0.borrow().clone()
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

    pub(crate) fn registry(&self) -> Registry {
        self.registry.clone()
    }

    /// Call at the start of `render`: follows focus that gpui moved itself (a click on a control,
    /// a widget focusing its own handle), then clears the registry for this frame's prepaint.
    /// Handles of ids that were not drawn last frame are dropped.
    pub fn begin_frame(&mut self, window: &Window, cx: &App) {
        let items = self.items();
        self.follow_gpui_focus(&items, window, cx);
        if !items.is_empty() {
            self.handles
                .retain(|id, _| items.iter().any(|item| &item.id == id));
        }
        self.registry.0.borrow_mut().clear();
    }

    fn follow_gpui_focus(&mut self, items: &[FocusItem], window: &Window, cx: &App) {
        let Some(focused) = window.focused(cx) else {
            return;
        };
        let id = self
            .handles
            .iter()
            .find(|(_, handle)| **handle == focused)
            .map(|(id, _)| id.clone());
        if let Some(id) = id {
            if self.zones.focused() != Some(&id) {
                self.zones.focus(items, &id);
            }
        }
    }

    /// Applies `nav` to the model and focuses the resulting handle. Returns the new focus.
    pub fn navigate(&mut self, nav: Nav, window: &mut Window, cx: &mut App) -> Option<FocusId> {
        let items = self.items();
        self.follow_gpui_focus(&items, window, cx);
        let moved = match nav {
            Nav::Next => self.zones.next(&items, true),
            Nav::Prev => self.zones.next(&items, false),
            Nav::Arrow(dir) => self.zones.arrow(&items, dir),
            Nav::First => self.zones.edge(&items, false),
            Nav::Last => self.zones.edge(&items, true),
            Nav::NextZone => self.zones.cycle_zone(&items, true),
            Nav::PrevZone => self.zones.cycle_zone(&items, false),
        };
        self.apply(moved, window, cx)
    }

    /// Focuses `id` if it is reachable. Returns whether it did.
    pub fn focus(&mut self, id: &FocusId, window: &mut Window, cx: &mut App) -> bool {
        let items = self.items();
        let focused = self.zones.focus(&items, id);
        if focused {
            self.apply(Some(id.clone()), window, cx);
        }
        focused
    }

    /// Repairs focus against the last frame (see [`FocusZones::sync`]) and applies it.
    pub fn sync(&mut self, window: &mut Window, cx: &mut App) -> Option<FocusId> {
        let items = self.items();
        let moved = self.zones.sync(&items);
        self.apply(moved, window, cx)
    }

    /// Switches the route; focus follows on the next [`FocusLayer::sync`].
    pub fn set_route(&mut self, route: impl Into<RouteKey>) {
        self.zones.set_route(route);
    }

    /// Opens a modal scope ([`Zone::Overlay`] or [`Zone::Palette`]) at `layer`. Call
    /// [`FocusLayer::sync`] after the frame that draws the modal.
    pub fn open_modal(&mut self, zone: Zone, layer: u32) {
        self.zones.open_modal(zone, layer);
    }

    /// Closes the topmost modal scope and focuses what it saved.
    pub fn close_modal(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let closed = self.zones.close_modal();
        if closed {
            let restored = self.zones.focused().cloned();
            self.apply(restored, window, cx);
        }
        closed
    }

    fn apply(
        &mut self,
        moved: Option<FocusId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<FocusId> {
        let id = moved?;
        if let Some(handle) = self.handles.get(&id) {
            handle.focus(window, cx);
        }
        Some(id)
    }

    /// Adds [`KEY_CONTEXT`] and the navigation action handlers to `root`. `layer` picks the
    /// view's [`FocusLayer`]; every handled move notifies the view so the rings repaint.
    pub fn install<V: 'static>(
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
        let root = root.key_context(KEY_CONTEXT);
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
