use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Shell;
use crate::screens::community::{build_community, BrowseScreen};
use crate::shell::Route;

impl Shell {
    pub(super) fn community_page(&self) -> Option<&Entity<BrowseScreen>> {
        (self.route() == Route::Community)
            .then_some(self.community.as_ref())
            .flatten()
    }

    pub(super) fn ensure_community(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Community || self.community.is_some() {
            return;
        }
        if let Some(port) = self.host.community.clone() {
            let screen = cx.new(|cx| BrowseScreen::new(port, window, cx));
            cx.observe(&screen, |shell, _, cx| {
                if shell.route() == Route::Community {
                    cx.notify();
                }
            })
            .detach();
            self.community = Some(screen);
        }
    }

    pub(super) fn build_community(
        &mut self,
        theme: &Theme,
        classic: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screen = self.community_page()?.clone();
        self.focus.track_scroll(&self.page_scroll, |id| {
            id.as_str().starts_with("community.")
        });
        let browse = build_community(&screen, &mut self.focus, window, cx);
        Some(
            div()
                .id("community.page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.page_scroll)
                .p(theme.spacing(16.0))
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(browse)
                .child("Import shared profiles in Classic.")
                .children(std::mem::take(classic))
                .children(
                    self.handoff_error
                        .clone()
                        .map(|error| super::panels::handoff_error(theme, error)),
                )
                .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
