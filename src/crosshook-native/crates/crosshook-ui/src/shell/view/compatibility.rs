use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Shell;
use crate::screens::compatibility::{build, CompatibilityScreen, FOCUS_PREFIX};
use crate::shell::Route;

impl Shell {
    /// The Compatibility page, when it is the current route and its host was given.
    pub(super) fn compatibility_page(&self) -> Option<&Entity<CompatibilityScreen>> {
        (self.route() == Route::Compatibility && self.route().info().ported)
            .then_some(self.compatibility.as_ref())
            .flatten()
    }

    /// Builds the Compatibility page the first time its route is shown (its mount reads the
    /// reports).
    pub(super) fn ensure_compatibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Compatibility || self.compatibility.is_some() {
            return;
        }
        if let Some(host) = self.host.compatibility.clone() {
            let screen = cx.new(|cx| CompatibilityScreen::new(host, window, cx));
            cx.observe(&screen, |shell, _, cx| {
                if shell.route() == Route::Compatibility {
                    cx.notify();
                }
            })
            .detach();
            self.compatibility = Some(screen);
        }
    }

    /// Tells a built page whether its route shows: entering reads the reports again, and a page
    /// off its route ignores a lagged app bus.
    pub(super) fn sync_compatibility(&self, cx: &mut Context<Self>) {
        let active = self.route() == Route::Compatibility && self.route().info().ported;
        if let Some(page) = &self.compatibility {
            page.update(cx, |page, cx| page.set_active(active, cx));
        }
    }

    pub(super) fn build_compatibility(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screen = self.compatibility_page()?.clone();
        self.focus.track_scroll(&self.page_scroll, |id| {
            id.as_str().starts_with(FOCUS_PREFIX)
        });
        let page = build(&screen, &mut self.focus, window, cx);
        Some(
            div()
                .id("compatibility.page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.page_scroll)
                .p(theme.spacing(16.0))
                .child(page)
                .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
