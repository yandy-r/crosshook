//! The wizard's link to the shell's nag board (YAN-2814, YAN-2863): the Review stage's umu and
//! Steam Deck guidance hide when the board has them dismissed (this session, or persisted in
//! settings or SQLite), a dismissed host tool keeps its row but drops its install help (Classic
//! strips the guidance), and every "Dismiss reminder" button goes through the board, so the
//! wizard and the Library share one optimistic dismissal and one set of error toasts ("Tip not
//! dismissed").
//!
//! The wizard keeps drawing the guidance from its own probe (with Copy command, Open docs and
//! the capped caveat list); the board only decides whether it is dismissed. Without a board
//! (tests of the wizard alone) the guidance shows with no Dismiss button, as before.

use std::collections::BTreeSet;

use crosshook_view_model::nags::NagId;
use gpui::{App, Context, Entity};

use super::OnboardingWizardView;
use crate::screens::nag_board::NagBoard;

/// The reminders the Review stage draws, and whether each is dismissed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Dismissals {
    /// The board exists, so the reminders offer Dismiss reminder.
    pub dismissible: bool,
    pub umu: bool,
    pub deck: bool,
    /// The host tools the board has dismissed, by tool id.
    pub tools: BTreeSet<String>,
}

impl Dismissals {
    /// Whether the host tool `id` is dismissed.
    pub(super) fn tool(&self, id: &str) -> bool {
        self.tools.contains(id)
    }
}

impl OnboardingWizardView {
    /// Shares the shell's nag board: the Review stage follows its dismissals and dismisses
    /// through it. The wizard repaints whenever the board changes.
    #[must_use]
    pub fn with_nags(mut self, board: Entity<NagBoard>, cx: &mut Context<Self>) -> Self {
        self._nags = Some(cx.observe(&board, |wizard, _, cx| wizard.repaint(cx)));
        self.nags = Some(board);
        self
    }

    /// What the board says about the Review stage's reminders.
    pub(super) fn dismissals(&self, cx: &App) -> Dismissals {
        let Some(board) = &self.nags else {
            return Dismissals::default();
        };
        let registry = board.read(cx).registry();
        Dismissals {
            dismissible: true,
            umu: registry.is_dismissed(&NagId::UmuInstall),
            deck: registry.is_dismissed(&NagId::SteamDeckCaveats),
            tools: self
                .display
                .groups
                .iter()
                .flat_map(|group| &group.tools)
                .map(|tool| tool.id.clone())
                .filter(|id| registry.is_dismissed(&NagId::Tool(id.clone())))
                .collect(),
        }
    }

    /// Dismisses `id` through the board (no-op without one).
    pub(super) fn dismiss_reminder(&mut self, id: NagId, cx: &mut Context<Self>) {
        if let Some(board) = &self.nags {
            board.update(cx, |board, cx| board.dismiss(id, cx));
        }
    }
}
