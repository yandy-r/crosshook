//! The shell's nag board (YAN-904): creating it from the host, and the Library's banners.
//!
//! The board is the shell's one [`NagBoard`]; it probes when it is built and the shell
//! re-renders whenever its registry changes. Only the Library route draws from it here (the
//! banners above the page card, while the Library itself is shown); Hero Detail's Launch options
//! tab draws its own nags and platform banners from the board through the launch flow
//! (`LaunchFlow::with_nags`), Settings › General reaches it through [`super::SettingsScreen`],
//! and nothing else in the shell draws from it.

use crosshook_view_model::nags::Surface;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, AppContext as _, Context, Entity, Window};

use super::{Shell, ShellHost};
use crate::screens::nag_board::NagBoard;

/// Builds the shell's board from the host's link, or `None` without one (tests of the shell
/// alone). The shell observes the board, so a change to its registry redraws the banners in
/// the frame that shows it.
pub(super) fn create(
    host: &ShellHost,
    overlays: &Overlays,
    cx: &mut Context<Shell>,
) -> Option<Entity<NagBoard>> {
    let nags = host.nags.clone()?;
    let board = cx.new(|cx| NagBoard::new(nags, overlays.clone(), cx));
    cx.observe(&board, |_, _, cx| cx.notify()).detach();
    Some(board)
}

impl Shell {
    /// The shell's nag board (YAN-904), when its host was given. The Library draws its banners
    /// from it here; the launch area (Hero Detail's Launch options tab) renders its banners
    /// from it through the launch flow.
    pub fn nags(&self) -> Option<&Entity<NagBoard>> {
        self.nags.as_ref()
    }

    /// The Library's nag banners, in show order, with their controls registered in the shell's
    /// Tab order at the point of the call. Nothing on the other routes, while Hero Detail is
    /// open (its Launch options tab draws the launch nags itself; the same nag must not be on
    /// screen twice) or without a board, so an empty stack adds no element and nothing shifts.
    pub(super) fn library_nags(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(board) = self
            .nags
            .as_ref()
            .filter(|_| self.library_page().is_some() && self.hero_page(cx).is_none())
        else {
            return Vec::new();
        };
        crate::widgets::nags::stack(
            board,
            Surface::Library,
            None,
            theme,
            &mut self.focus,
            window,
            cx,
        )
    }
}
