use std::collections::BTreeMap;
use std::fmt;

mod enums;
mod lenient;
mod palette;
mod panes;

pub use enums::*;
pub use palette::is_valid_palette_id;
pub use panes::{
    clamp_pane_size, is_valid_pane_id, PanePrefs, UI_PANES_MAX, UI_PANE_ID_MAX_BYTES,
    UI_PANE_SIZE_MAX, UI_PANE_SIZE_MIN,
};

#[cfg(test)]
mod lenient_tests;
#[cfg(test)]
mod tests;

/// Minimum saved window width, in logical pixels.
pub const UI_WINDOW_WIDTH_MIN: u32 = 800;
/// Maximum saved window width, in logical pixels.
pub const UI_WINDOW_WIDTH_MAX: u32 = 16384;
/// Minimum saved window height, in logical pixels.
pub const UI_WINDOW_HEIGHT_MIN: u32 = 600;
/// Maximum saved window height, in logical pixels.
pub const UI_WINDOW_HEIGHT_MAX: u32 = 16384;
/// Minimum UI scale factor.
pub const UI_SCALE_MIN: f64 = 0.75;
/// Maximum UI scale factor.
pub const UI_SCALE_MAX: f64 = 2.0;
/// Default UI scale factor.
pub const UI_SCALE_DEFAULT: f64 = 1.0;
/// Minimum inspector width, in logical pixels.
pub const UI_INSPECTOR_WIDTH_MIN: u32 = 240;
/// Maximum inspector width, in logical pixels.
pub const UI_INSPECTOR_WIDTH_MAX: u32 = 640;
/// Default inspector width, in logical pixels.
pub const UI_INSPECTOR_WIDTH_DEFAULT: u32 = 320;
/// Minimum console drawer height, in logical pixels.
pub const UI_CONSOLE_DRAWER_HEIGHT_MIN: u32 = 120;
/// Maximum console drawer height, in logical pixels.
pub const UI_CONSOLE_DRAWER_HEIGHT_MAX: u32 = 800;
/// Default console drawer height, in logical pixels.
pub const UI_CONSOLE_DRAWER_HEIGHT_DEFAULT: u32 = 280;
/// Maximum number of recent command palette entries.
pub const PALETTE_RECENT_MAX: usize = 10;
/// Maximum byte length of a command palette identifier.
pub const PALETTE_ID_MAX_BYTES: usize = 98;

/// Clamp a saved window width to its supported range.
pub fn clamp_window_width(n: u32) -> u32 {
    n.clamp(UI_WINDOW_WIDTH_MIN, UI_WINDOW_WIDTH_MAX)
}

/// Clamp a saved window height to its supported range.
pub fn clamp_window_height(n: u32) -> u32 {
    n.clamp(UI_WINDOW_HEIGHT_MIN, UI_WINDOW_HEIGHT_MAX)
}

/// Clamp a finite scale to its supported range; reset non-finite input to the default.
pub fn clamp_ui_scale(n: f64) -> f64 {
    if n.is_finite() {
        n.clamp(UI_SCALE_MIN, UI_SCALE_MAX)
    } else {
        UI_SCALE_DEFAULT
    }
}

/// Clamp an inspector width to its supported range.
pub fn clamp_inspector_width(n: u32) -> u32 {
    n.clamp(UI_INSPECTOR_WIDTH_MIN, UI_INSPECTOR_WIDTH_MAX)
}

/// Clamp a console drawer height to its supported range.
pub fn clamp_console_drawer_height(n: u32) -> u32 {
    n.clamp(UI_CONSOLE_DRAWER_HEIGHT_MIN, UI_CONSOLE_DRAWER_HEIGHT_MAX)
}

/// Layout and display preferences persisted in the `[ui]` settings table.
#[derive(Clone, PartialEq, serde::Serialize)]
pub struct UiSettings {
    /// Preferred library layout; absent until explicitly selected or imported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_view_mode: Option<LibraryViewMode>,
    /// Saved window width, in logical pixels; absent uses the centred default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_width: Option<u32>,
    /// Saved window height, in logical pixels; absent uses the centred default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_height: Option<u32>,
    /// UI scale factor.
    pub ui_scale: f64,
    /// Spacing density.
    pub density: UiDensity,
    /// Preferred native UI renderer.
    pub renderer: UiRenderer,
    /// GPU PCI device id preferred by the native UI (`0x` plus four hex
    /// digits); absent lets gpui choose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_device: Option<String>,
    /// Controller navigation preference.
    pub controller_mode: ControllerMode,
    /// Whether the sidebar is collapsed.
    pub sidebar_collapsed: bool,
    /// Inspector width, in logical pixels.
    pub inspector_width: u32,
    /// Console drawer height, in logical pixels.
    pub console_drawer_height: u32,
    /// Saved resizable panes by pane id (`[ui.panes.<id>]`); absent when none
    /// was saved. See [`PanePrefs`] for persistence and usability.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub panes: BTreeMap<String, PanePrefs>,
    /// Recent command palette identifiers, most recent first.
    pub palette_recent: Vec<String>,
    /// Unknown `[ui]` keys, preserved verbatim.
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            library_view_mode: None,
            window_width: None,
            window_height: None,
            ui_scale: UI_SCALE_DEFAULT,
            density: UiDensity::default(),
            renderer: UiRenderer::default(),
            gpu_device: None,
            controller_mode: ControllerMode::default(),
            sidebar_collapsed: false,
            inspector_width: UI_INSPECTOR_WIDTH_DEFAULT,
            console_drawer_height: UI_CONSOLE_DRAWER_HEIGHT_DEFAULT,
            panes: BTreeMap::new(),
            palette_recent: Vec::new(),
            extra: toml::Table::new(),
        }
    }
}

impl fmt::Debug for UiSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UiSettings")
            .field("library_view_mode", &self.library_view_mode)
            .field("window_width", &self.window_width)
            .field("window_height", &self.window_height)
            .field("ui_scale", &self.ui_scale)
            .field("density", &self.density)
            .field("renderer", &self.renderer)
            .field("gpu_device", &self.gpu_device)
            .field("controller_mode", &self.controller_mode)
            .field("sidebar_collapsed", &self.sidebar_collapsed)
            .field("inspector_width", &self.inspector_width)
            .field("console_drawer_height", &self.console_drawer_height)
            .field("panes", &self.panes.len())
            .field("palette_recent", &self.palette_recent.len())
            .field("extra", &self.extra.len())
            .finish()
    }
}

impl UiSettings {
    /// Removes unknown `[ui]` keys, including those of saved panes, so an IPC
    /// response never carries them.
    pub fn clear_extra(&mut self) {
        self.extra.clear();
        for pane in self.panes.values_mut() {
            pane.extra.clear();
        }
    }

    /// Replaces unknown `[ui]` keys with `current`'s; saved panes match by id.
    pub fn preserve_extra_from(&mut self, current: &Self) {
        self.clear_extra();
        self.extra.clone_from(&current.extra);
        for (id, pane) in &mut self.panes {
            if let Some(old) = current.panes.get(id) {
                pane.extra.clone_from(&old.extra);
            }
        }
    }

    /// Silently clamp numbers, sanitize recent commands and saved panes,
    /// returning whether anything changed.
    pub fn normalize(&mut self) -> bool {
        let window_width = self.window_width.map(clamp_window_width);
        let window_height = self.window_height.map(clamp_window_height);
        let ui_scale = clamp_ui_scale(self.ui_scale);
        let inspector_width = clamp_inspector_width(self.inspector_width);
        let console_drawer_height = clamp_console_drawer_height(self.console_drawer_height);
        let gpu_device = self.gpu_device.as_deref().and_then(normalize_gpu_device_id);
        let changed = self.gpu_device != gpu_device
            || self.window_width != window_width
            || self.window_height != window_height
            || self.ui_scale != ui_scale
            || self.inspector_width != inspector_width
            || self.console_drawer_height != console_drawer_height;
        self.window_width = window_width;
        self.window_height = window_height;
        self.ui_scale = ui_scale;
        self.inspector_width = inspector_width;
        self.console_drawer_height = console_drawer_height;
        self.gpu_device = gpu_device;
        let panes_changed = panes::normalize_panes(&mut self.panes);
        let recent_len = self.palette_recent.len();
        palette::sanitize_palette_recent(&mut self.palette_recent);
        changed || panes_changed || self.palette_recent.len() != recent_len
    }
}
