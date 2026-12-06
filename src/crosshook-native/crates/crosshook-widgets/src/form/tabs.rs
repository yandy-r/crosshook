//! [`TabStrip`]: a row (or column) of tabs following the WAI-ARIA tabs pattern with automatic
//! activation: the arrows along the strip move to the previous/next enabled tab, wrapping, and
//! select it; Home and End go to the first and last enabled tab; Enter, Space and click select.
//! The arrows across the strip keep normal focus-layer navigation. The strip is one Tab stop, its
//! selected tab (roving tab stop), so Tab enters on the selected tab and the next Tab leaves.
//! A horizontal strip given a [`TabScroll`] scrolls sideways when its column is narrower than
//! its tabs, and keeps the tab the user moves to in view.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    actions, div, prelude::FluentBuilder as _, AnyElement, App, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Pixels, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::theme::styles::{self, TextRole};
use crate::theme::{ColorToken, LengthToken};

actions!(
    crosshook_tabs,
    [
        /// The previous enabled tab (wrapping).
        PrevTab,
        /// The next enabled tab (wrapping).
        NextTab,
        /// The first enabled tab.
        FirstTab,
        /// The last enabled tab.
        LastTab,
    ]
);

/// Key context of a tab strip's wrapper. It sits between the focus layer's root and the tabs, so
/// its arrows win over the layer's while a tab is focused.
const CONTEXT: &str = "CrosshookTabStrip";
const HORIZONTAL: &str = "horizontal";
const VERTICAL: &str = "vertical";

/// Binds the strip keys: Left/Right in a horizontal strip, Up/Down in a vertical one, Home/End
/// in both.
pub(super) fn bind_keys(cx: &mut App) {
    let horizontal = format!("{CONTEXT} && {HORIZONTAL}");
    let vertical = format!("{CONTEXT} && {VERTICAL}");
    cx.bind_keys([
        KeyBinding::new("left", PrevTab, Some(horizontal.as_str())),
        KeyBinding::new("right", NextTab, Some(horizontal.as_str())),
        KeyBinding::new("up", PrevTab, Some(vertical.as_str())),
        KeyBinding::new("down", NextTab, Some(vertical.as_str())),
        KeyBinding::new("home", FirstTab, Some(CONTEXT)),
        KeyBinding::new("end", LastTab, Some(CONTEXT)),
    ]);
}

/// The axis tabs are laid out along; its arrows switch tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

/// One tab: the screen's key for it, its label, and whether it can be selected.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab<K> {
    pub key: K,
    pub label: SharedString,
    pub disabled: bool,
}

impl<K> Tab<K> {
    pub fn new(key: K, label: impl Into<SharedString>) -> Self {
        Self {
            key,
            label: label.into(),
            disabled: false,
        }
    }

    /// A disabled tab is drawn dimmed and skipped by the arrows, Home and End.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

type OnSelect<K> = Rc<dyn Fn(&K, &mut Window, &mut App)>;

/// Sideways scrolling for a horizontal [`TabStrip`] in a column narrower than its tabs. The
/// screen keeps one per strip and passes it every frame with [`TabStrip::scroll`].
///
/// The strip becomes its own scroll container. Horizontal scrolling (shift+wheel, which gpui
/// turns into a horizontal delta on X11 and Wayland, or a touchpad) scrolls it; a plain
/// vertical wheel is left to the page around it, as a browser does, and a horizontal scroll over
/// it never reaches the page (which would turn it into a vertical scroll), not even at either
/// end of the strip.
///
/// Whenever the focused tab, the selection, the tab count, the window width or the UI scale
/// changes, the focused tab (else the selected one) is scrolled into view. A frame where none
/// changed leaves the offset alone, so a scroll the user made sticks. Where the tabs fit there
/// is nothing to scroll and nothing moves.
#[derive(Clone, Default)]
pub struct TabScroll {
    handle: ScrollHandle,
    /// What the last frame revealed for.
    revealed: Rc<Cell<Option<RevealKey>>>,
    /// The strip's offset as last seen by a build or a wheel event; `None` while a reveal is
    /// pending, whose result is not known yet.
    seen_x: Rc<Cell<Option<Pixels>>>,
}

/// The inputs of a reveal: a change in any of them reveals the focused or selected tab again.
#[derive(Clone, Copy, PartialEq)]
struct RevealKey {
    focused: Option<usize>,
    selected: Option<usize>,
    tabs: usize,
    window_width: Pixels,
    ui_scale: Pixels,
}

impl TabScroll {
    /// The strip's scroll handle (its offset and extent).
    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// Scrolls the focused tab, else the selected one, into view when `key` changed.
    fn follow(&self, key: RevealKey) {
        let target = key.focused.or(key.selected);
        if self.revealed.replace(Some(key)) == Some(key) || target.is_none() {
            self.seen_x.set(Some(self.handle.offset().x));
            return;
        }
        if let Some(index) = target {
            self.handle.scroll_to_item(index);
        }
        self.seen_x.set(None);
    }

    /// Whether a wheel event over a strip that can scroll is the strip's: it moved the strip, or
    /// it is a sideways scroll. A sideways scroll at either end of the strip moves nothing but
    /// is still kept from the page, which would turn it into a vertical scroll. Runs after the
    /// strip's own scroll listener; the delta gpui applied went through its axis lock, so this
    /// also compares offsets.
    fn took_scroll(&self, delta: gpui::Point<Pixels>) -> bool {
        let now = self.handle.offset().x;
        let previous = self.seen_x.replace(Some(now));
        if delta.x == Pixels::ZERO || self.handle.max_offset().x <= Pixels::ZERO {
            return false;
        }
        previous.is_some_and(|previous| previous != now) || delta.x.abs() > delta.y.abs()
    }
}

/// A stateless tab strip: the selection lives in the screen's view-model, which passes it in
/// every frame and updates it from `on_select`.
///
/// Tab `i` has focus id `<prefix>.<i>` and debug selector `tab:<prefix>.<i>`.
pub struct TabStrip<K> {
    prefix: SharedString,
    label: SharedString,
    tabs: Vec<Tab<K>>,
    selected: K,
    orientation: Orientation,
    zone: Zone,
    on_select: Option<OnSelect<K>>,
    tint: Option<(gpui::Hsla, gpui::Hsla)>,
    scroll: Option<TabScroll>,
}

impl<K: Clone + PartialEq + 'static> TabStrip<K> {
    pub fn new(prefix: impl Into<SharedString>, tabs: Vec<Tab<K>>, selected: K) -> Self {
        Self {
            prefix: prefix.into(),
            label: SharedString::default(),
            tabs,
            selected,
            orientation: Orientation::Horizontal,
            zone: Zone::Content,
            on_select: None,
            tint: None,
            scroll: None,
        }
    }

    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// The tab list's accessible name (for example "Profile sections").
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Art-derived accent and contrast-safe selected background. Defaults to
    /// the theme's accent and AccentSoft when absent.
    pub fn tint(mut self, accent: gpui::Hsla, selected_background: gpui::Hsla) -> Self {
        self.tint = Some((accent, selected_background));
        self
    }

    /// Scrolls a horizontal strip sideways in a column narrower than its tabs (see
    /// [`TabScroll`]). Ignored by a vertical strip.
    pub fn scroll(mut self, scroll: &TabScroll) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// Called with a tab's key when the user selects it (arrows, Home/End, Enter, Space, click).
    pub fn on_select(mut self, f: impl Fn(&K, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }

    /// Builds the element and registers the tabs with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let prefix = self.prefix;
        let ids: Vec<FocusId> = (0..self.tabs.len())
            .map(|index| FocusId::from(format!("{prefix}.{index}")))
            .collect();
        let mover = Mover {
            handles: ids.iter().map(|id| layer.handle(id, cx)).collect(),
            keys: self.tabs.iter().map(|tab| tab.key.clone()).collect(),
            enabled: self.tabs.iter().map(|tab| !tab.disabled).collect(),
            on_select: self.on_select.clone(),
        };
        // The roving Tab stop: the selected tab, or the first enabled one when the selected tab
        // is disabled or missing.
        let tab_stop = self
            .tabs
            .iter()
            .position(|tab| tab.key == self.selected && !tab.disabled)
            .or_else(|| target(&mover.enabled, None, Move::First));
        let vertical = self.orientation == Orientation::Vertical;
        let scroll = self.scroll.filter(|_| !vertical);
        if let Some(scroll) = &scroll {
            let focused = mover
                .handles
                .iter()
                .position(|handle| handle.is_focused(window));
            scroll.follow(RevealKey {
                focused,
                selected: self.tabs.iter().position(|tab| tab.key == self.selected),
                tabs: self.tabs.len(),
                window_width: window.viewport_size().width,
                ui_scale: theme.scaled(1.0),
            });
        }
        let mut strip = div()
            .id(gpui::ElementId::Name(format!("tabs:{prefix}").into()))
            .debug_selector(|| format!("tabs:{prefix}"))
            .role(gpui::Role::TabList)
            .aria_label(self.label.clone())
            .aria_orientation(if vertical {
                gpui::Orientation::Vertical
            } else {
                gpui::Orientation::Horizontal
            })
            .key_context(
                format!("{CONTEXT} {}", if vertical { VERTICAL } else { HORIZONTAL }).as_str(),
            )
            .flex()
            .when(vertical, gpui::Styled::flex_col)
            .gap(theme.spacing(4.0))
            .when_some(scroll, |strip, scroll| {
                let handle = scroll.handle.clone();
                strip
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&handle)
                    // Runs after the strip's own scroll listener (bubble order is reverse
                    // registration), so the strip has already moved.
                    .on_scroll(move |event, window, cx| {
                        if scroll.took_scroll(event.delta.pixel_delta(window.line_height())) {
                            cx.stop_propagation();
                        }
                    })
            });
        let (prev, next, first, last) = (mover.clone(), mover.clone(), mover.clone(), mover);
        strip = strip
            .on_action(move |_: &PrevTab, window, cx| prev.go(Move::By(-1), window, cx))
            .on_action(move |_: &NextTab, window, cx| next.go(Move::By(1), window, cx))
            .on_action(move |_: &FirstTab, window, cx| first.go(Move::First, window, cx))
            .on_action(move |_: &LastTab, window, cx| last.go(Move::Last, window, cx));

        let tint = self.tint;
        for (index, (tab, id)) in self.tabs.into_iter().zip(ids).enumerate() {
            let selected = tab.key == self.selected;
            let (accent, selected_background) = tint.unwrap_or_else(|| {
                (
                    theme.color(ColorToken::Accent),
                    theme.color(ColorToken::AccentSoft),
                )
            });
            let indicator = theme.scaled(2.0);
            let role = if selected {
                TextRole::Body
            } else {
                TextRole::Muted
            };
            let label = styles::text(&theme, role)
                .apply(div())
                .debug_selector(|| format!("tab:{prefix}.{index}"))
                .px(theme.spacing(12.0))
                .py(theme.spacing(6.0))
                .when(theme.options().controller_mode, |el| {
                    el.flex()
                        .items_center()
                        .min_h(theme.length(LengthToken::TouchTargetMin))
                })
                .when(vertical, |el| el.border_l(indicator))
                .when(!vertical, |el| el.border_b(indicator))
                .border_color(if selected {
                    accent
                } else {
                    gpui::transparent_black()
                })
                .when(selected, |el| el.bg(selected_background))
                .when(tab.disabled, |el| el.opacity(0.5))
                .child(tab.label.clone());
            let on_select = self.on_select.clone();
            let key = tab.key;
            let mut focusable = Focusable::new(
                id,
                self.zone,
                A11y::new(Role::Tab, tab.label.to_string()),
                label,
            )
            .disabled(tab.disabled)
            .tab_stop(tab_stop == Some(index))
            .aria(move |el| el.aria_selected(selected));
            if let Some(on_select) = on_select {
                focusable = focusable.on_activate(move |window, cx| on_select(&key, window, cx));
            }
            strip = strip.child(focusable.build(layer, window, cx));
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::a11y::snapshot::record_element(format!("tabs:{prefix}"), None, &strip, false, cx);
        strip.into_any_element()
    }
}

/// A move along the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Move {
    By(i32),
    First,
    Last,
}

/// Moves focus along the strip. The focus layer follows gpui focus on the next
/// frame.
struct Mover<K> {
    handles: Rc<[FocusHandle]>,
    keys: Rc<[K]>,
    enabled: Rc<[bool]>,
    on_select: Option<OnSelect<K>>,
}

impl<K> Clone for Mover<K> {
    fn clone(&self) -> Self {
        Self {
            handles: self.handles.clone(),
            keys: self.keys.clone(),
            enabled: self.enabled.clone(),
            on_select: self.on_select.clone(),
        }
    }
}

impl<K> Mover<K> {
    /// Runs `motion` from the focused tab: selects the target tab and focuses it.
    fn go(&self, motion: Move, window: &mut Window, cx: &mut App) {
        let from = self
            .handles
            .iter()
            .position(|handle| handle.is_focused(window));
        let Some(target) = target(&self.enabled, from, motion) else {
            return;
        };
        if let Some(on_select) = &self.on_select {
            on_select(&self.keys[target], window, cx);
        }
        self.handles[target].focus(window, cx);
    }
}

/// The index `motion` lands on among the `enabled` tabs, from the focused tab `from` (or the
/// first tab when none is focused). `None` when no tab is enabled.
pub(super) fn target(enabled: &[bool], from: Option<usize>, motion: Move) -> Option<usize> {
    let len = enabled.len();
    let first = enabled.iter().position(|e| *e)?;
    match motion {
        Move::First => Some(first),
        Move::Last => enabled.iter().rposition(|e| *e),
        Move::By(dir) => {
            let from = from.unwrap_or(first);
            (1..=len)
                .map(|offset| {
                    let shift = offset as i64 * i64::from(dir.signum());
                    (from as i64 + shift).rem_euclid(len as i64) as usize
                })
                .find(|&index| enabled[index])
        }
    }
}
