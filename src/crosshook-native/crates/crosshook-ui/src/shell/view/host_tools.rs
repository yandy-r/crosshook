//! The Host Tools route (M4-05, YAN-791): building its page on the first
//! visit, over the shell's nag board (the page shares the board's readiness
//! probe), and drawing it in the shell's scroll and focus.

use gpui::{AnyElement, AppContext as _, Context, Entity, Window};

use super::Shell;
use crate::screens::host_tools::{build, scrolls_with_page, HostToolsScreen};
use crate::shell::Route;

impl Shell {
    /// The Host Tools page while its route shows, once built.
    pub(super) fn host_tools_page(&self) -> Option<&Entity<HostToolsScreen>> {
        (self.route() == Route::HostTools)
            .then_some(self.host_tools.as_ref())
            .flatten()
    }

    /// The Host Tools page, built the first time its route is shown.
    fn host_tools_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<HostToolsScreen> {
        if let Some(screen) = &self.host_tools {
            return screen.clone();
        }
        let host = self.host.host_tools.clone();
        let board = self.nags.clone();
        let overlays = self.overlays.clone();
        let screen = cx.new(|cx| HostToolsScreen::new(host, board, overlays, window, cx));
        cx.observe(&screen, |shell, _, cx| {
            if shell.route() == Route::HostTools {
                cx.notify();
            }
        })
        .detach();
        self.host_tools = Some(screen.clone());
        screen
    }

    pub(super) fn build_host_tools(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let screen = self.host_tools_screen(window, cx);
        let scroll = screen.read(cx).scroll_handle().clone();
        self.focus
            .track_scroll(&scroll, |id| scrolls_with_page(id.as_str()));
        build(&screen, &mut self.focus, window, cx)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
