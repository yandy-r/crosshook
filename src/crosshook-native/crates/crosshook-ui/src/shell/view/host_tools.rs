//! The Host Tools route (M4-05, YAN-791): building its page on the first
//! visit, over the shell's nag board (the page shares the board's readiness
//! probe), and drawing it in the shell's scroll and focus.

use gpui::{AnyElement, AppContext as _, Context, Entity, Window};

use super::Shell;
use crate::screens::host_tools::{build, HostToolsScreen, FOCUS_PREFIX};
use crate::shell::Route;

impl Shell {
    /// The Host Tools page while its route shows; `None` without its host or
    /// the nag board (the unported placeholder stays).
    pub(super) fn host_tools_page(&self) -> Option<&Entity<HostToolsScreen>> {
        (self.route() == Route::HostTools)
            .then_some(self.host_tools.as_ref())
            .flatten()
    }

    pub(super) fn ensure_host_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::HostTools || self.host_tools.is_some() {
            return;
        }
        let (Some(host), Some(board)) = (self.host.host_tools.clone(), self.nags.clone()) else {
            return;
        };
        let overlays = self.overlays.clone();
        let screen = cx.new(|cx| HostToolsScreen::new(host, board, overlays, window, cx));
        cx.observe(&screen, |shell, _, cx| {
            if shell.route() == Route::HostTools {
                cx.notify();
            }
        })
        .detach();
        self.host_tools = Some(screen);
    }

    pub(super) fn build_host_tools(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screen = self.host_tools_page()?.clone();
        let scroll = screen.read(cx).scroll_handle().clone();
        self.focus
            .track_scroll(&scroll, |id| id.as_str().starts_with(FOCUS_PREFIX));
        Some(build(&screen, &mut self.focus, window, cx))
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
