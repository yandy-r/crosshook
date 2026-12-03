//! Navigation-history restores of the selected sub-tab (M3-08): Back and
//! Forward show a sub-tab of a profile that may not be shown yet.

use crosshook_view_model::launch::options::{LaunchSubTab, LaunchSubTabIntent};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::FocusId;
use gpui::Context;

use super::{LaunchSubTabs, TABS_PREFIX};

impl LaunchSubTabs {
    /// Shows `tab` of `profile`, as a history location asks: now when that
    /// profile is shown, else once [`LaunchSubTabs::sync_profile`] shows it
    /// (a newer restore replaces a waiting one). A tab the method hides
    /// leaves the selection unchanged. `None` (a location without a sub-tab)
    /// only drops a waiting restore.
    pub fn restore_tab(
        &mut self,
        profile: &str,
        tab: Option<LaunchSubTab>,
        cx: &mut Context<Self>,
    ) {
        let profile = profile.trim();
        self.pending_restore = tab.map(|tab| (profile.to_owned(), tab));
        if self
            .profile
            .as_ref()
            .is_some_and(|shown| shown.name == profile)
        {
            self.apply_pending_restore(profile);
            cx.notify();
        }
    }

    /// The focus id of the selected tab in the strip; `None` while no
    /// profile is shown.
    pub fn selected_focus_id(&self) -> Option<FocusId> {
        let strip = self.strip.as_ref()?;
        let selected = strip.selected();
        let index = strip.tabs().iter().position(|&tab| tab == selected)?;
        Some(FocusId::from(format!("{TABS_PREFIX}.{index}")))
    }

    /// Applies a waiting restore for `profile` to the strip and drops it.
    pub(super) fn apply_pending_restore(&mut self, profile: &str) {
        let Some((name, tab)) = self.pending_restore.take() else {
            return;
        };
        if name != profile {
            // Still waiting for its profile.
            self.pending_restore = Some((name, tab));
            return;
        }
        if let Some(strip) = self.strip.as_mut() {
            if strip.selected() != tab {
                strip.reduce(LaunchSubTabIntent::Select(tab));
            }
        }
    }
}
