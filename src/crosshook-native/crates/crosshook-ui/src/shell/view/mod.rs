//! [`Shell`]: the main window's root view. It owns the route, the navigation history, the
//! focus layer, the persisted layout and the cached [`ShellLayout`].
//!
//! The shell never calls the app: persistence and the Classic handoff come in through
//! [`ShellHost`], which `crate::app` fills from the bridge and tests fill with fakes.

mod chrome;
mod panels;
mod render;
mod reveal;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::{FocusId, FocusLayer, Nav, Zone};
use crosshook_widgets::overlay::Overlays;
use gpui::{App, Bounds, Context, Pixels, ScrollHandle, SharedString, WeakEntity, Window};

use super::history::NavHistory;
use super::layout::{LayoutKey, LayoutLimits, LayoutPrefs, Regions, ShellLayout};
use super::route::Route;

/// Persists a layout change (the bridge coalesces and writes it off the UI thread).
pub type PersistLayout = Rc<dyn Fn(LayoutPrefs)>;
/// Starts the Classic handoff; the callback gets a message to show if it fails.
pub type OpenClassic = Rc<dyn Fn(&mut App, Box<dyn FnOnce(String, &mut App)>)>;

/// What the shell needs from outside the view.
#[derive(Clone)]
pub struct ShellHost {
    /// The layout `settings.toml` held at startup.
    pub prefs: LayoutPrefs,
    pub limits: LayoutLimits,
    pub persist: PersistLayout,
    pub open_classic: OpenClassic,
    /// One line about the running preview (renderer and adapter), shown by the console.
    pub detail: SharedString,
}

/// Focus id of the main control of an unported page ("Open in Classic UI").
pub const OPEN_CLASSIC_ID: &str = "page.open-classic";

/// Which edge is being dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DragKind {
    Inspector,
    Drawer,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    kind: DragKind,
    /// Pointer position along the drag axis when it started, in window pixels.
    origin: f32,
    /// The preference value when it started, in logical pixels.
    start: u32,
}

/// Regions measured during prepaint, by name (tests compare them with the pure layout).
pub(crate) type RegionProbe = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

/// The navigation shell.
pub struct Shell {
    focus: FocusLayer,
    /// The window's modals, menus, popovers, toasts and tooltip; its stack drives the focus
    /// layer's modal scopes.
    overlays: Overlays,
    /// The window's live regions; screens announce through it.
    announcer: Announcer,
    history: NavHistory<Route>,
    host: ShellHost,
    prefs: LayoutPrefs,
    /// The structure for the last [`LayoutKey`]; rebuilt only when it, the route's inspector or
    /// the collapse preference changes.
    layout: Option<ShellLayout>,
    /// How many times the structure was rebuilt.
    relayouts: u64,
    drag: Option<Drag>,
    /// The last frame's regions and UI scale: drags and keyboard steps start from the drawn
    /// size, which may be smaller than the stored one.
    drawn: Option<(Regions, f32)>,
    sidebar_scroll: ScrollHandle,
    page_scroll: ScrollHandle,
    /// The focus last scrolled into view; a focus that has not moved is never scrolled again.
    revealed: Option<FocusId>,
    handoff_error: Option<SharedString>,
    handoff_pending: bool,
    me: WeakEntity<Shell>,
    /// When the current route switch started, logged once the frame that draws it is done.
    switch_started: Option<Instant>,
    probe: Option<RegionProbe>,
}

impl Shell {
    /// The shell on the home route with `host`'s layout (clamped to its limits).
    pub fn new(host: ShellHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = host.limits.clamp(host.prefs);
        // Toasts and alerts are spoken through the window's live regions (M1-51).
        let announcer = Announcer::new(cx);
        let overlays = Overlays::new(cx).with_announcer(announcer.clone(), cx);
        overlays.attach(window, cx, |shell: &mut Shell| &mut shell.focus);
        Self {
            focus: FocusLayer::new(Route::HOME.key(), cx),
            overlays,
            announcer,
            history: NavHistory::new(Route::HOME),
            host,
            prefs,
            layout: None,
            relayouts: 0,
            drag: None,
            drawn: None,
            sidebar_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            revealed: None,
            handoff_error: None,
            handoff_pending: false,
            me: cx.entity().downgrade(),
            switch_started: None,
            probe: None,
        }
    }

    pub fn route(&self) -> Route {
        *self.history.current()
    }

    pub fn history(&self) -> &NavHistory<Route> {
        &self.history
    }

    pub fn prefs(&self) -> LayoutPrefs {
        self.prefs
    }

    pub fn focus(&self) -> &FocusLayer {
        &self.focus
    }

    /// The window's overlay host: pages open modals, menus and toasts through it.
    pub fn overlays(&self) -> &Overlays {
        &self.overlays
    }

    /// How many times the layout structure was rebuilt (a resize inside a bucket adds none).
    pub fn relayouts(&self) -> u64 {
        self.relayouts
    }

    /// The current layout structure (after the first frame).
    pub fn layout(&self) -> Option<ShellLayout> {
        self.layout
    }

    /// Records every region's bounds during prepaint.
    #[cfg(test)]
    pub(crate) fn set_probe(&mut self, probe: RegionProbe) {
        self.probe = Some(probe);
    }

    /// Rebuilds the layout structure if the window size crossed a threshold or the route or
    /// collapse preference changed. Returns the structure for this frame.
    fn ensure_layout(&mut self, viewport: (f32, f32)) -> ShellLayout {
        let key = LayoutKey::from_viewport(viewport.0, viewport.1);
        let route = self.route().info();
        let next = ShellLayout::compute(key, route, self.prefs.sidebar_collapsed);
        match self.layout {
            Some(current) if current == next => current,
            _ => {
                self.relayouts += 1;
                tracing::debug!(bucket = key.bucket.as_str(), ?next, "shell layout");
                self.layout = Some(next);
                next
            }
        }
    }

    /// A user navigation to `route` (sidebar, palette, link).
    pub fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.navigate(route) {
            self.enter_route(window, cx);
        }
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.back().is_some() {
            self.enter_route(window, cx);
        }
    }

    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.forward().is_some() {
            self.enter_route(window, cx);
        }
    }

    fn enter_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_started = Some(Instant::now());
        self.handoff_error = None;
        self.focus.set_route(self.route().key(), window, cx);
        cx.notify();
    }

    /// Gamepad B at the shell: returns focus to the content zone, or goes back from it.
    ///
    /// Bound to the overlay layer's `DismissOverlayBack`: with an overlay open the overlay host
    /// closes the top one and stops the action, so it reaches the shell only once every overlay
    /// is closed. The modal check guards a scope opened outside the host.
    pub fn gamepad_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.zones().modal().is_some() {
            return;
        }
        let in_content =
            self.focus.zones().focused().is_none() || self.focus.zones().zone() == Zone::Content;
        if in_content {
            self.go_back(window, cx);
        } else {
            self.skip_to_content(window, cx);
        }
    }

    /// Focuses the page's main control, or the first control of the content zone.
    pub fn skip_to_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = FocusId::from(OPEN_CLASSIC_ID);
        if !self.focus.focus(&entry, window, cx) {
            // Bounded: with no reachable control in the content, cycling never lands there.
            for _ in 0..Zone::CYCLE.len() {
                if self.focus.zones().zone() == Zone::Content
                    || self.focus.navigate(Nav::NextZone, window, cx).is_none()
                {
                    break;
                }
            }
        }
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
        self.persist();
        cx.notify();
    }

    /// Sets the inspector width (logical pixels, clamped). Persists when `commit`.
    fn set_inspector_width(&mut self, width: i64, commit: bool, cx: &mut Context<Self>) {
        let (min, max) = self.host.limits.inspector_width;
        self.prefs.inspector_width = width.clamp(min.into(), max.into()) as u32;
        if commit {
            self.persist();
        }
        cx.notify();
    }

    /// Sets the console drawer height (logical pixels, clamped). Persists when `commit`.
    fn set_drawer_height(&mut self, height: i64, commit: bool, cx: &mut Context<Self>) {
        let (min, max) = self.host.limits.console_drawer_height;
        self.prefs.console_drawer_height = height.clamp(min.into(), max.into()) as u32;
        if commit {
            self.persist();
        }
        cx.notify();
    }

    /// The inspector width or drawer height as drawn in the last frame, in logical pixels
    /// (the stored preference before the first frame).
    fn drawn_size(&self, kind: DragKind) -> u32 {
        let stored = match kind {
            DragKind::Inspector => self.prefs.inspector_width,
            DragKind::Drawer => self.prefs.console_drawer_height,
        };
        let Some((regions, scale)) = self.drawn else {
            return stored;
        };
        let drawn = match kind {
            DragKind::Inspector => regions.inspector.map(|r| r.w),
            DragKind::Drawer => Some(regions.console.h),
        };
        drawn.map_or(stored, |px| (px / scale).round() as u32)
    }

    /// Scrolls a newly focused control inside the sidebar or the page into view.
    fn reveal_focus(&mut self, window: &mut Window) {
        let focused = self.focus.zones().focused().cloned();
        if focused == self.revealed {
            return;
        }
        let rect = self.focus.focused_rect();
        if let (Some(id), Some(rect)) = (&focused, rect) {
            let handle = match reveal::scroller_for(id) {
                Some(reveal::Scroller::Sidebar) => Some(&self.sidebar_scroll),
                Some(reveal::Scroller::Page) => Some(&self.page_scroll),
                None => None,
            };
            if handle.is_some_and(|handle| reveal::reveal(handle, rect)) {
                window.refresh();
            }
        }
        self.revealed = focused;
    }

    fn persist(&self) {
        (self.host.persist)(self.prefs);
    }

    /// Hands the instance to Classic; shows the reason if that fails.
    fn open_classic(&mut self, cx: &mut Context<Self>) {
        if self.handoff_pending {
            return;
        }
        self.handoff_pending = true;
        self.handoff_error = None;
        let me = self.me.clone();
        (self.host.open_classic)(
            cx,
            // Deferred, so a host that fails synchronously cannot re-enter this update.
            Box::new(move |message, cx| {
                cx.defer(move |cx| {
                    me.update(cx, |shell, cx| {
                        shell.handoff_pending = false;
                        shell.handoff_error = Some(message.into());
                        cx.notify();
                    })
                    .ok();
                });
            }),
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
