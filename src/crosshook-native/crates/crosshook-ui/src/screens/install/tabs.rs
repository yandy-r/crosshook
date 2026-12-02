//! The page's tab strip: [`InstallTab`] in display order through the shared
//! [`TabStrip`], so the arrows, Home/End, Enter, Space and click all select,
//! and the strip is one Tab stop on its selected tab.

use crosshook_view_model::install::InstallTab;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Tab, TabStrip};
use gpui::{AnyElement, App, Entity, Window};

use super::{InstallScreen, TABS_PREFIX};

/// The tabs, in display order.
pub(super) fn tabs() -> Vec<Tab<InstallTab>> {
    InstallTab::ALL
        .into_iter()
        .map(|tab| Tab::new(tab, tab.label()))
        .collect()
}

pub(super) fn strip(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let selected = screen.read(cx).tab();
    let weak = screen.downgrade();
    TabStrip::new(TABS_PREFIX, tabs(), selected)
        .label("Install page sections")
        .on_select(move |tab: &InstallTab, window, cx| {
            weak.update(cx, |screen, cx| screen.select_tab(*tab, window, cx))
                .ok();
        })
        .build(focus, window, cx)
}
