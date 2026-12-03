//! What the focus model knows about each focusable: identity, zone, role, label and bounds.

use std::borrow::Cow;
use std::fmt;

use gpui::SharedString;

use super::geometry::Rect;

/// A stable, app-chosen identity for one focusable, for example `"nav.library"` or
/// `"library.card.42"`. It must stay the same across frames for focus memory to work.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FocusId(SharedString);

impl FocusId {
    pub const fn new_static(id: &'static str) -> Self {
        Self(SharedString::new_static(id))
    }

    pub fn new(id: impl Into<SharedString>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn shared(&self) -> SharedString {
        self.0.clone()
    }
}

impl From<&'static str> for FocusId {
    fn from(id: &'static str) -> Self {
        Self::new_static(id)
    }
}

impl From<String> for FocusId {
    fn from(id: String) -> Self {
        Self(id.into())
    }
}

impl fmt::Display for FocusId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The route a focus memory belongs to, for example `"library"` or `"profiles"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct RouteKey(Cow<'static, str>);

impl RouteKey {
    pub fn new(route: impl Into<Cow<'static, str>>) -> Self {
        Self(route.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&'static str> for RouteKey {
    fn from(route: &'static str) -> Self {
        Self(Cow::Borrowed(route))
    }
}

/// A focus zone. F6 cycles the three base zones; `Overlay` and `Palette` are modal scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Sidebar,
    Content,
    Inspector,
    /// A dialog or other modal root. While one is open, focus cannot leave it.
    Overlay,
    /// The command palette, modal like `Overlay`.
    Palette,
}

impl Zone {
    /// The zones F6 cycles through, in order.
    pub const CYCLE: [Zone; 3] = [Zone::Sidebar, Zone::Content, Zone::Inspector];

    /// Whether this zone is a modal scope rather than a base zone.
    pub fn is_modal(self) -> bool {
        matches!(self, Zone::Overlay | Zone::Palette)
    }
}

/// A named section inside a modal scope, declared in cycling order by the modal (the wizard's
/// `header`, `body`, `footer`). LB/RB (F6 / Shift+F6) cycles the sections of the topmost modal
/// that declared them; a modal that declares none keeps the trap's old behaviour. Sections are
/// runtime-only and never persisted.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModalSection(SharedString);

impl ModalSection {
    pub const fn new_static(id: &'static str) -> Self {
        Self(SharedString::new_static(id))
    }

    pub fn new(id: impl Into<SharedString>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&'static str> for ModalSection {
    fn from(id: &'static str) -> Self {
        Self::new_static(id)
    }
}

impl From<String> for ModalSection {
    fn from(id: String) -> Self {
        Self(id.into())
    }
}

impl fmt::Display for ModalSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A modal zone, for [`super::FocusZones::open_modal`]: only these can trap focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModalZone {
    Overlay,
    Palette,
}

impl ModalZone {
    pub fn zone(self) -> Zone {
        match self {
            ModalZone::Overlay => Zone::Overlay,
            ModalZone::Palette => Zone::Palette,
        }
    }
}

/// The accessibility role of a focusable, consumed by the accessibility tree (M1-51).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Button,
    Checkbox,
    /// An on/off switch ("toggler").
    Switch,
    /// A select or combo box ("pick list").
    ComboBox,
    Slider,
    Radio,
    /// A text field. Arrow keys inside it stay with the field.
    TextInput,
    Link,
    Tab,
    /// A selectable item in a list or grid (a library card, a table row).
    ListItem,
    /// A menu surface (a context menu or dropdown) holding [`Role::MenuItem`]s.
    Menu,
    /// An entry in a [`Role::Menu`].
    MenuItem,
    /// An option in a list box (an open [`Role::ComboBox`]'s list).
    ListBoxOption,
    /// Read-only text that can be focused to select and copy it ([`crate::selectable`]).
    Text,
}

impl Role {
    /// Whether Space activates the control. Space types a space in a text input instead.
    pub fn activates_on_space(self) -> bool {
        !matches!(self, Role::TextInput)
    }
}

/// The accessible name, role and state of a focusable. The state setters (`checked`,
/// `expanded`, …) live in [`crate::a11y`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A11y {
    pub role: Role,
    pub label: SharedString,
    pub state: crate::a11y::A11yState,
}

impl A11y {
    pub fn new(role: Role, label: impl Into<SharedString>) -> Self {
        Self {
            role,
            label: label.into(),
            state: crate::a11y::A11yState::default(),
        }
    }
}

/// One focusable as the model sees it during a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusItem {
    pub id: FocusId,
    pub zone: Zone,
    /// Bounds in window coordinates.
    pub rect: Rect,
    /// Disabled items stay visible but are never focused.
    pub disabled: bool,
    /// Which modal scope a modal-zone item belongs to (a stacked dialog has a higher layer).
    /// Base-zone items use 0.
    pub layer: u32,
    /// Whether Tab and Shift+Tab stop here. A roving group (a tab strip) makes only its active
    /// member a Tab stop; arrows and direct focus still reach the others.
    pub tab_stop: bool,
    /// Reached only by Tab, Shift+Tab and direct focus (default `false`). Arrows and the D-pad,
    /// Home/End, zone landing (F6, the bumpers) and focus repair never pick it, and it never
    /// becomes its zone's remembered item: a one-shot control such as the shell's skip link.
    pub tab_only: bool,
    /// The modal section this control belongs to, when its modal declared sections. `None`
    /// outside a sectioned modal: Tab, arrows and direct focus still reach the control, but
    /// section cycling never lands on it.
    pub section: Option<ModalSection>,
    pub a11y: A11y,
}

impl FocusItem {
    pub fn new(id: impl Into<FocusId>, zone: Zone, rect: Rect, a11y: A11y) -> Self {
        Self {
            id: id.into(),
            zone,
            rect,
            disabled: false,
            layer: 0,
            tab_stop: true,
            tab_only: false,
            section: None,
            a11y,
        }
    }

    pub fn section(mut self, section: impl Into<ModalSection>) -> Self {
        self.section = Some(section.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn tab_only(mut self) -> Self {
        self.tab_only = true;
        self
    }

    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }
}
