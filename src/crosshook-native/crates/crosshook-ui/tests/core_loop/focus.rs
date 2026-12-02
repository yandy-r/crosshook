//! Where keyboard focus goes after Hero Detail's Launch Game (M2-14 Orca follow-up): the press
//! disables the button while the game runs, and focus stays on it instead of falling back to the
//! page's first control ("Go back"). The cancelled-Delete case is in the Hero unit tests, which
//! can hold the launcher check open.

use crate::support::*;
use crosshook_view_model::launch::LaunchStatus;
use gpui::TestAppContext;

const LAUNCH_GAME: &str = "launch.game";

/// YAN-2806: Launch Game disables itself while the game runs and keeps focus.
#[gpui::test]
fn launch_game_keeps_focus_while_the_game_runs(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.2");
    h.sim.click(cx, LAUNCH_GAME);
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE}"))
    });
    assert!(matches!(h.status(cx), LaunchStatus::Running { .. }));
    assert_eq!(h.layer_focus(cx).as_deref(), Some(LAUNCH_GAME));
}
