//! The shell's persisted layout (`[ui].sidebar_collapsed`, `inspector_width`,
//! `console_drawer_height`) and the main window's size (`[ui].window_width`, `window_height`):
//! read with the other `[ui]` preferences in Phase A, written back by [`super::PrefsWriter`].

use crosshook_core::settings::{
    AppSettingsData, UI_CONSOLE_DRAWER_HEIGHT_MAX, UI_CONSOLE_DRAWER_HEIGHT_MIN,
    UI_INSPECTOR_WIDTH_MAX, UI_INSPECTOR_WIDTH_MIN,
};

use crate::shell::{LayoutLimits, LayoutPrefs};

/// The layout preferences in `settings` (already clamped when settings load).
pub(super) fn layout_prefs(settings: &AppSettingsData) -> LayoutPrefs {
    LayoutPrefs {
        sidebar_collapsed: settings.ui.sidebar_collapsed,
        inspector_width: settings.ui.inspector_width,
        console_drawer_height: settings.ui.console_drawer_height,
    }
}

/// The main window's size, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

/// The saved window size in `settings` (already clamped when settings load); `None` unless
/// both dimensions were saved, so the window opens at its centred default.
pub(super) fn window_size(settings: &AppSettingsData) -> Option<WindowSize> {
    Some(WindowSize {
        width: settings.ui.window_width?,
        height: settings.ui.window_height?,
    })
}

/// The ranges the settings store keeps these values in.
pub fn layout_limits() -> LayoutLimits {
    LayoutLimits {
        inspector_width: (UI_INSPECTOR_WIDTH_MIN, UI_INSPECTOR_WIDTH_MAX),
        console_drawer_height: (UI_CONSOLE_DRAWER_HEIGHT_MIN, UI_CONSOLE_DRAWER_HEIGHT_MAX),
    }
}
